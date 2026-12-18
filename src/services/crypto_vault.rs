use std::fmt;

use aes_gcm::aead::AeadInPlace;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce, Tag};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use hkdf::Hkdf;
use hmac::Hmac;
use pbkdf2::pbkdf2_hmac;
use rand::RngCore;
use rand::rngs::OsRng;
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

use crate::config::services::Vault as VaultConfig;

pub const ENCRYPTION_VERSION_V2: i16 = 2;
pub const DEFAULT_PBKDF2_ITERATIONS: u32 = 600_000;
const SALT_LEN: usize = 32;
const IV_LEN: usize = 12;
const AUTH_TAG_LEN: usize = 16;
const DERIVED_KEY_LEN: usize = 32;
const TEST_FALLBACK_MASTER_KEY: &[u8] = b"crypto-rust-test-vault-master-key-v2-32bytes";
const SYSTEM_JSON_AAD: &[u8] = b"system:telegram_job";
const SYSTEM_JSON_INFO: &[u8] = b"system_json";
const SYSTEM_JSON_VERSION: &str = "v1";

#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(Zeroizing<String>);

impl SecretString {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(Zeroizing::new(value.into()))
    }

    #[must_use]
    pub fn expose_secret(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl From<String> for SecretString {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<&str> for SecretString {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl AsRef<str> for SecretString {
    fn as_ref(&self) -> &str {
        self.expose_secret()
    }
}

impl Zeroize for SecretString {
    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct EncryptedCredentials {
    pub api_key_masked: String,
    pub encrypted_api_key: String,
    pub encrypted_api_secret: String,
    pub encrypted_passphrase: Option<String>,
    pub api_key_iv: String,
    pub api_secret_iv: String,
    pub passphrase_iv: Option<String>,
    pub api_key_auth_tag: String,
    pub api_secret_auth_tag: String,
    pub passphrase_auth_tag: Option<String>,
    pub key_salt: String,
    pub encryption_version: i16,
}

impl fmt::Debug for EncryptedCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptedCredentials")
            .field("api_key_masked", &self.api_key_masked)
            .field("encryption_version", &self.encryption_version)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DecryptedCredentials {
    pub api_key: SecretString,
    pub api_secret: SecretString,
    pub passphrase: Option<SecretString>,
}

impl fmt::Debug for DecryptedCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecryptedCredentials")
            .field("api_key", &self.api_key)
            .field("api_secret", &self.api_secret)
            .field("passphrase", &self.passphrase)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("Vault master key is not configured")]
    MissingMasterKey,

    #[error("Vault master key is invalid: {0}")]
    InvalidMasterKey(String),

    #[error("Invalid vault key derivation iteration count")]
    InvalidIterations,

    #[error("Unsupported credential encryption version: {0}")]
    UnsupportedVersion(i16),

    #[error("Malformed encrypted credential payload: {0}")]
    MalformedPayload(String),

    #[error("AES-256-GCM encryption failed")]
    EncryptionFailed,

    #[error("AES-256-GCM decryption failed")]
    DecryptionFailed,
}

pub struct CryptoVault {
    master_key: Zeroizing<Vec<u8>>,
    previous_master_key: Option<Zeroizing<Vec<u8>>>,
    pbkdf2_iterations: u32,
}

impl fmt::Debug for CryptoVault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CryptoVault")
            .field("master_key", &"[REDACTED]")
            .field(
                "previous_master_key",
                &self.previous_master_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field("pbkdf2_iterations", &self.pbkdf2_iterations)
            .finish()
    }
}

impl CryptoVault {
    pub fn from_env() -> Result<Self, VaultError> {
        let master_key = resolve_master_key()?;
        let previous_master_key = resolve_previous_master_key()?;
        let pbkdf2_iterations = resolve_pbkdf2_iterations()?;
        Self::with_previous_master_key(master_key, previous_master_key, pbkdf2_iterations)
    }

    pub fn new(master_key: Vec<u8>, pbkdf2_iterations: u32) -> Result<Self, VaultError> {
        Self::with_previous_master_key(master_key, None, pbkdf2_iterations)
    }

    pub fn with_previous_master_key(
        master_key: Vec<u8>,
        previous_master_key: Option<Vec<u8>>,
        pbkdf2_iterations: u32,
    ) -> Result<Self, VaultError> {
        validate_key_bytes(&master_key, "Master key")?;
        let previous_master_key = match previous_master_key {
            Some(prev) => {
                validate_key_bytes(&prev, "Previous master key")?;
                Some(Zeroizing::new(prev))
            }
            None => None,
        };

        #[cfg(not(test))]
        if pbkdf2_iterations < DEFAULT_PBKDF2_ITERATIONS {
            return Err(VaultError::InvalidIterations);
        }
        #[cfg(test)]
        if pbkdf2_iterations == 0 {
            return Err(VaultError::InvalidIterations);
        }

        Ok(Self {
            master_key: Zeroizing::new(master_key),
            previous_master_key,
            pbkdf2_iterations,
        })
    }

    pub fn validate_raw_key(raw: &str) -> Result<(), VaultError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(VaultError::MissingMasterKey);
        }
        let decoded = decode_master_key(trimmed)?;
        validate_key_bytes(&decoded, "Master key")
    }

    #[must_use]
    pub fn has_previous_master_key(&self) -> bool {
        self.previous_master_key.is_some()
    }

    pub fn encrypt_credentials(
        user_id: u64,
        api_key: &SecretString,
        api_secret: &SecretString,
        passphrase: Option<&SecretString>,
    ) -> Result<EncryptedCredentials, VaultError> {
        Self::from_env()?.encrypt_for_user(user_id, api_key, api_secret, passphrase)
    }

    pub fn decrypt_credentials(
        user_id: u64,
        encrypted: &EncryptedCredentials,
    ) -> Result<DecryptedCredentials, VaultError> {
        Self::from_env()?.decrypt_for_user(user_id, encrypted)
    }

    pub async fn encrypt_credentials_async(
        user_id: u64,
        api_key: SecretString,
        api_secret: SecretString,
        passphrase: Option<SecretString>,
    ) -> Result<EncryptedCredentials, VaultError> {
        let vault = Self::from_env()?;
        laravel::task::spawn_blocking(move || {
            vault.encrypt_for_user(user_id, &api_key, &api_secret, passphrase.as_ref())
        })
        .await
        .map_err(|_| VaultError::EncryptionFailed)?
    }

    pub async fn decrypt_credentials_async(
        user_id: u64,
        encrypted: EncryptedCredentials,
    ) -> Result<DecryptedCredentials, VaultError> {
        let vault = Self::from_env()?;
        laravel::task::spawn_blocking(move || vault.decrypt_for_user(user_id, &encrypted))
            .await
            .map_err(|_| VaultError::DecryptionFailed)?
    }

    pub fn encrypt_system_json(&self, value: &serde_json::Value) -> Result<String, VaultError> {
        let plaintext = Zeroizing::new(serde_json::to_vec(value).map_err(|_| VaultError::EncryptionFailed)?);
        let mut salt = [0u8; SALT_LEN];
        OsRng.fill_bytes(&mut salt);
        let iv = generate_distinct_iv(&[])?;

        let key = derive_system_key(&self.master_key, &salt)?;
        let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|_| VaultError::EncryptionFailed)?;
        let nonce = Nonce::from(iv);

        let mut buffer = plaintext;
        let tag = cipher
            .encrypt_in_place_detached(&nonce, SYSTEM_JSON_AAD, &mut buffer)
            .map_err(|_| VaultError::EncryptionFailed)?;
        let tag_bytes: [u8; AUTH_TAG_LEN] = tag.into();

        Ok(format!(
            "{SYSTEM_JSON_VERSION}:{}:{}:{}:{}",
            BASE64.encode(salt),
            BASE64.encode(iv),
            BASE64.encode(&*buffer),
            BASE64.encode(tag_bytes)
        ))
    }

    pub fn decrypt_system_json(&self, sealed: &str) -> Result<serde_json::Value, VaultError> {
        let mut parts = sealed.split(':');
        let version = parts
            .next()
            .ok_or_else(|| VaultError::MalformedPayload("missing version".into()))?;
        if version != SYSTEM_JSON_VERSION {
            return Err(VaultError::MalformedPayload(format!(
                "unsupported system envelope version: {version}"
            )));
        }
        let salt_b64 = parts
            .next()
            .ok_or_else(|| VaultError::MalformedPayload("missing salt".into()))?;
        let iv_b64 = parts
            .next()
            .ok_or_else(|| VaultError::MalformedPayload("missing iv".into()))?;
        let ct_b64 = parts
            .next()
            .ok_or_else(|| VaultError::MalformedPayload("missing ciphertext".into()))?;
        let tag_b64 = parts
            .next()
            .ok_or_else(|| VaultError::MalformedPayload("missing auth_tag".into()))?;
        if parts.next().is_some() {
            return Err(VaultError::MalformedPayload("unexpected trailing segments".into()));
        }

        let salt = decode_fixed::<SALT_LEN>(salt_b64, "salt")?;
        let iv = decode_fixed::<IV_LEN>(iv_b64, "iv")?;
        let tag_bytes = decode_fixed::<AUTH_TAG_LEN>(tag_b64, "auth_tag")?;
        let ciphertext = BASE64
            .decode(ct_b64)
            .map_err(|err| VaultError::MalformedPayload(format!("ciphertext base64: {err}")))?;

        match decrypt_system_json_with_key(&self.master_key, &salt, iv, tag_bytes, &ciphertext) {
            Ok(value) => Ok(value),
            Err(VaultError::DecryptionFailed) => {
                let Some(prev_key) = self.previous_master_key.as_deref() else {
                    return Err(VaultError::DecryptionFailed);
                };
                decrypt_system_json_with_key(prev_key, &salt, iv, tag_bytes, &ciphertext)
            }
            Err(err) => Err(err),
        }
    }

    pub fn encrypt_for_user(
        &self,
        user_id: u64,
        api_key: &SecretString,
        api_secret: &SecretString,
        passphrase: Option<&SecretString>,
    ) -> Result<EncryptedCredentials, VaultError> {
        let mut salt = [0u8; SALT_LEN];
        OsRng.fill_bytes(&mut salt);

        let derived_master = self.derive_master_key(&salt);
        let aad = format!("user:{user_id}");

        let api_key_iv = generate_distinct_iv(&[])?;
        let api_secret_iv = generate_distinct_iv(&[api_key_iv])?;

        let (encrypted_api_key, api_key_tag) = encrypt_field(
            &derived_master,
            &salt,
            b"api_key",
            &api_key_iv,
            aad.as_bytes(),
            api_key.expose_secret().as_bytes(),
        )?;
        let (encrypted_api_secret, api_secret_tag) = encrypt_field(
            &derived_master,
            &salt,
            b"api_secret",
            &api_secret_iv,
            aad.as_bytes(),
            api_secret.expose_secret().as_bytes(),
        )?;

        let (encrypted_passphrase, passphrase_iv, passphrase_auth_tag) = match passphrase {
            Some(pass) => {
                let iv = generate_distinct_iv(&[api_key_iv, api_secret_iv])?;
                let (ct, tag) = encrypt_field(
                    &derived_master,
                    &salt,
                    b"passphrase",
                    &iv,
                    aad.as_bytes(),
                    pass.expose_secret().as_bytes(),
                )?;
                (Some(ct), Some(BASE64.encode(iv)), Some(tag))
            }
            None => (None, None, None),
        };

        Ok(EncryptedCredentials {
            api_key_masked: mask_api_key(api_key.expose_secret()),
            encrypted_api_key,
            encrypted_api_secret,
            encrypted_passphrase,
            api_key_iv: BASE64.encode(api_key_iv),
            api_secret_iv: BASE64.encode(api_secret_iv),
            passphrase_iv,
            api_key_auth_tag: api_key_tag,
            api_secret_auth_tag: api_secret_tag,
            passphrase_auth_tag,
            key_salt: BASE64.encode(salt),
            encryption_version: ENCRYPTION_VERSION_V2,
        })
    }

    pub fn decrypt_for_user(
        &self,
        user_id: u64,
        encrypted: &EncryptedCredentials,
    ) -> Result<DecryptedCredentials, VaultError> {
        let (decrypted, _) = self.decrypt_for_user_with_key_source(user_id, encrypted)?;
        Ok(decrypted)
    }

    /// Decrypts user credentials using the primary key, falling back to `VAULT_PREVIOUS_MASTER_KEY`
    /// if configured. Returns `(credentials, used_previous_key)`.
    pub fn decrypt_for_user_with_key_source(
        &self,
        user_id: u64,
        encrypted: &EncryptedCredentials,
    ) -> Result<(DecryptedCredentials, bool), VaultError> {
        match self.decrypt_for_user_with_key(&self.master_key, user_id, encrypted) {
            Ok(creds) => Ok((creds, false)),
            Err(VaultError::DecryptionFailed) => {
                let Some(prev_key) = self.previous_master_key.as_deref() else {
                    return Err(VaultError::DecryptionFailed);
                };
                let creds = self.decrypt_for_user_with_key(prev_key, user_id, encrypted)?;
                Ok((creds, true))
            }
            Err(err) => Err(err),
        }
    }

    fn decrypt_for_user_with_key(
        &self,
        key_material: &[u8],
        user_id: u64,
        encrypted: &EncryptedCredentials,
    ) -> Result<DecryptedCredentials, VaultError> {
        if encrypted.encryption_version != ENCRYPTION_VERSION_V2 {
            return Err(VaultError::UnsupportedVersion(encrypted.encryption_version));
        }

        let salt = decode_fixed::<SALT_LEN>(&encrypted.key_salt, "key_salt")?;
        let derived_master = self.derive_key_from(key_material, &salt);
        let aad = format!("user:{user_id}");

        let api_key = decrypt_field(
            &derived_master,
            &salt,
            b"api_key",
            &encrypted.encrypted_api_key,
            &encrypted.api_key_iv,
            &encrypted.api_key_auth_tag,
            aad.as_bytes(),
        )?;

        let api_secret = decrypt_field(
            &derived_master,
            &salt,
            b"api_secret",
            &encrypted.encrypted_api_secret,
            &encrypted.api_secret_iv,
            &encrypted.api_secret_auth_tag,
            aad.as_bytes(),
        )?;

        let passphrase = match (
            &encrypted.encrypted_passphrase,
            &encrypted.passphrase_iv,
            &encrypted.passphrase_auth_tag,
        ) {
            (Some(ct), Some(iv), Some(tag)) => Some(decrypt_field(
                &derived_master,
                &salt,
                b"passphrase",
                ct,
                iv,
                tag,
                aad.as_bytes(),
            )?),
            (None, None, None) => None,
            _ => {
                return Err(VaultError::MalformedPayload(
                    "passphrase ciphertext, iv, and auth_tag must all be present or absent".into(),
                ));
            }
        };

        Ok(DecryptedCredentials {
            api_key,
            api_secret,
            passphrase,
        })
    }

    fn derive_master_key(&self, salt: &[u8; SALT_LEN]) -> Zeroizing<[u8; DERIVED_KEY_LEN]> {
        self.derive_key_from(&self.master_key, salt)
    }

    fn derive_key_from(&self, key_material: &[u8], salt: &[u8; SALT_LEN]) -> Zeroizing<[u8; DERIVED_KEY_LEN]> {
        let mut derived = Zeroizing::new([0u8; DERIVED_KEY_LEN]);
        pbkdf2_hmac::<Sha256>(key_material, salt, self.pbkdf2_iterations, &mut *derived);
        derived
    }
}

#[must_use]
pub fn mask_secret(value: &str) -> String {
    let trimmed = value.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() > 8 {
        let prefix: String = chars[..4].iter().collect();
        let suffix: String = chars[chars.len() - 4..].iter().collect();
        format!("{prefix}...{suffix}")
    } else {
        "<redacted>".to_owned()
    }
}

#[must_use]
pub fn redact_secret_in_text(text: &str, secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return text.to_owned();
    }
    text.replace(trimmed, &mask_secret(trimmed))
}

#[must_use]
pub fn mask_api_key(key: &str) -> String {
    let trimmed = key.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    let len = chars.len();

    if len > 8 {
        mask_secret(trimmed)
    } else if len >= 4 {
        let prefix: String = chars[..2].iter().collect();
        let suffix: String = chars[len - 2..].iter().collect();
        format!("{prefix}...{suffix}")
    } else {
        "****".to_owned()
    }
}

fn resolve_master_key() -> Result<Vec<u8>, VaultError> {
    if laravel::context::Context::current().is_some() {
        let config = laravel::config();
        let vault = config.section::<VaultConfig>();
        if let Some(raw) = vault.master_key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return decode_master_key(raw);
        }
    } else if let Some(raw) = non_empty_env("VAULT_MASTER_KEY") {
        return decode_master_key(&raw);
    }

    if cfg!(test) && is_test_environment() {
        return Ok(TEST_FALLBACK_MASTER_KEY.to_vec());
    }

    Err(VaultError::MissingMasterKey)
}

fn resolve_previous_master_key() -> Result<Option<Vec<u8>>, VaultError> {
    if laravel::context::Context::current().is_some() {
        let config = laravel::config();
        let vault = config.section::<VaultConfig>();
        if let Some(raw) = vault
            .previous_master_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return decode_master_key(raw).map(Some);
        }
        return Ok(None);
    }

    if let Some(raw) = non_empty_env("VAULT_PREVIOUS_MASTER_KEY") {
        return decode_master_key(&raw).map(Some);
    }

    Ok(None)
}

fn validate_key_bytes(key: &[u8], label: &str) -> Result<(), VaultError> {
    if key.is_empty() {
        return Err(VaultError::MissingMasterKey);
    }
    if key.len() < 32 {
        return Err(VaultError::InvalidMasterKey(format!(
            "{label} must be at least 32 bytes"
        )));
    }
    Ok(())
}

fn decrypt_system_json_with_key(
    master_key: &[u8],
    salt: &[u8; SALT_LEN],
    iv: [u8; IV_LEN],
    tag_bytes: [u8; AUTH_TAG_LEN],
    ciphertext: &[u8],
) -> Result<serde_json::Value, VaultError> {
    let mut buffer = Zeroizing::new(ciphertext.to_vec());
    let key = derive_system_key(master_key, salt)?;
    let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|_| VaultError::DecryptionFailed)?;
    let nonce = Nonce::from(iv);
    let tag = Tag::from(tag_bytes);

    cipher
        .decrypt_in_place_detached(&nonce, SYSTEM_JSON_AAD, &mut buffer, &tag)
        .map_err(|_| VaultError::DecryptionFailed)?;

    serde_json::from_slice(&buffer).map_err(|err| VaultError::MalformedPayload(format!("json: {err}")))
}

fn resolve_pbkdf2_iterations() -> Result<u32, VaultError> {
    if laravel::context::Context::current().is_some() {
        let iterations = laravel::config().section::<VaultConfig>().pbkdf2_iterations;
        if iterations == 0 {
            return Err(VaultError::InvalidIterations);
        }
        return Ok(iterations);
    }

    if let Some(raw) = non_empty_env("VAULT_PBKDF2_ITERATIONS") {
        let parsed = raw.parse::<u32>().map_err(|_| VaultError::InvalidIterations)?;
        if parsed == 0 {
            return Err(VaultError::InvalidIterations);
        }
        return Ok(parsed);
    }

    Ok(DEFAULT_PBKDF2_ITERATIONS)
}

fn is_test_environment() -> bool {
    if cfg!(test) {
        return true;
    }
    if std::env::var("APP_ENV")
        .map(|val| val.eq_ignore_ascii_case("testing"))
        .unwrap_or(false)
    {
        return true;
    }
    laravel::context::Context::current().is_some()
        && matches!(laravel::config().app.env, laravel::config::app::Environment::Testing)
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

fn decode_master_key(raw: &str) -> Result<Vec<u8>, VaultError> {
    if let Some(encoded) = raw.strip_prefix("base64:") {
        let decoded = BASE64
            .decode(encoded.trim())
            .map_err(|err| VaultError::InvalidMasterKey(err.to_string()))?;
        if decoded.is_empty() {
            return Err(VaultError::InvalidMasterKey("decoded key is empty".into()));
        }
        return Ok(decoded);
    }

    let bytes = raw.as_bytes().to_vec();
    if bytes.is_empty() {
        return Err(VaultError::MissingMasterKey);
    }
    Ok(bytes)
}

fn generate_distinct_iv(existing: &[[u8; IV_LEN]]) -> Result<[u8; IV_LEN], VaultError> {
    for _ in 0..16 {
        let mut iv = [0u8; IV_LEN];
        OsRng.fill_bytes(&mut iv);
        if !existing.contains(&iv) {
            return Ok(iv);
        }
    }
    Err(VaultError::EncryptionFailed)
}

fn derive_system_key(master_key: &[u8], salt: &[u8; SALT_LEN]) -> Result<Zeroizing<[u8; DERIVED_KEY_LEN]>, VaultError> {
    let hk = Hkdf::<Sha256>::new(Some(salt), master_key);
    let mut key = Zeroizing::new([0u8; DERIVED_KEY_LEN]);
    hk.expand(SYSTEM_JSON_INFO, &mut *key)
        .map_err(|_| VaultError::EncryptionFailed)?;
    Ok(key)
}

fn derive_field_key(
    master_derived: &[u8; DERIVED_KEY_LEN],
    salt: &[u8; SALT_LEN],
    field_info: &[u8],
) -> Result<Zeroizing<[u8; DERIVED_KEY_LEN]>, VaultError> {
    let hk = Hkdf::<Sha256>::new(Some(salt), master_derived);
    let mut field_key = Zeroizing::new([0u8; DERIVED_KEY_LEN]);
    hk.expand(field_info, &mut *field_key)
        .map_err(|_| VaultError::EncryptionFailed)?;
    Ok(field_key)
}

fn encrypt_field(
    master_derived: &[u8; DERIVED_KEY_LEN],
    salt: &[u8; SALT_LEN],
    field_info: &[u8],
    iv: &[u8; IV_LEN],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<(String, String), VaultError> {
    let field_key = derive_field_key(master_derived, salt, field_info)?;
    let cipher = Aes256Gcm::new_from_slice(&*field_key).map_err(|_| VaultError::EncryptionFailed)?;
    let nonce = Nonce::from(*iv);

    let mut buffer = Zeroizing::new(plaintext.to_vec());
    let tag = cipher
        .encrypt_in_place_detached(&nonce, aad, &mut buffer)
        .map_err(|_| VaultError::EncryptionFailed)?;

    let tag_bytes: [u8; AUTH_TAG_LEN] = tag.into();
    Ok((BASE64.encode(&*buffer), BASE64.encode(tag_bytes)))
}

fn decrypt_field(
    master_derived: &[u8; DERIVED_KEY_LEN],
    salt: &[u8; SALT_LEN],
    field_info: &[u8],
    ciphertext_b64: &str,
    iv_b64: &str,
    tag_b64: &str,
    aad: &[u8],
) -> Result<SecretString, VaultError> {
    let field_key = derive_field_key(master_derived, salt, field_info)?;
    let cipher = Aes256Gcm::new_from_slice(&*field_key).map_err(|_| VaultError::DecryptionFailed)?;

    let iv = decode_fixed::<IV_LEN>(iv_b64, "iv")?;
    let tag_bytes = decode_fixed::<AUTH_TAG_LEN>(tag_b64, "auth_tag")?;
    let mut buffer = Zeroizing::new(
        BASE64
            .decode(ciphertext_b64)
            .map_err(|err| VaultError::MalformedPayload(format!("ciphertext base64: {err}")))?,
    );

    let nonce = Nonce::from(iv);
    let tag = Tag::from(tag_bytes);

    cipher
        .decrypt_in_place_detached(&nonce, aad, &mut buffer, &tag)
        .map_err(|_| VaultError::DecryptionFailed)?;

    let text = Zeroizing::new(
        String::from_utf8(std::mem::take(&mut *buffer))
            .map_err(|err| VaultError::MalformedPayload(format!("utf8: {err}")))?,
    );

    Ok(SecretString::new(text.as_str()))
}

fn decode_fixed<const N: usize>(b64: &str, label: &str) -> Result<[u8; N], VaultError> {
    let bytes = BASE64
        .decode(b64)
        .map_err(|err| VaultError::MalformedPayload(format!("{label} base64: {err}")))?;
    bytes
        .try_into()
        .map_err(|_| VaultError::MalformedPayload(format!("{label} must be {N} bytes")))
}

// Keep `hmac` explicitly referenced so crypto primitives stay aligned with PBKDF2-HMAC-SHA256.
#[allow(dead_code)]
type _HmacSha256 = Hmac<Sha256>;

#[cfg(test)]
mod tests {
    use super::*;

    fn test_vault() -> CryptoVault {
        CryptoVault::new(b"unit-test-master-key-32-bytes-long!".to_vec(), 1_000).expect("test vault should initialize")
    }

    #[test]
    fn secret_string_debug_is_redacted() {
        let secret = SecretString::new("super-sensitive-api-secret-value");
        assert_eq!(format!("{secret:?}"), "[REDACTED]");
        assert_eq!(secret.expose_secret(), "super-sensitive-api-secret-value");
    }

    #[test]
    fn mask_api_key_formats_prefix_and_suffix() {
        assert_eq!(mask_api_key("xK9pAbCdEfGh8mQz"), "xK9p...8mQz");
        assert_eq!(mask_api_key("12345678"), "12...78");
        assert_eq!(mask_api_key("abc"), "****");
    }

    #[test]
    fn mask_secret_and_redact_text_protect_listen_keys() {
        let long_key = "pqia91ma19a5s61cv6a81va65sdf19v8a65a1a5s61cv6a81va65sdf19v8a65a1";
        assert_eq!(mask_secret(long_key), "pqia...65a1");
        assert_eq!(mask_secret("short123"), "<redacted>");
        assert_eq!(mask_secret(""), "<redacted>");

        let url = format!("wss://fstream.binance.com/ws/{long_key}");
        let redacted = redact_secret_in_text(&url, long_key);
        assert_eq!(redacted, "wss://fstream.binance.com/ws/pqia...65a1");
        assert!(!redacted.contains(long_key));
    }

    #[test]
    fn encrypt_decrypt_roundtrip_with_and_without_passphrase() {
        let vault = test_vault();
        let api_key = SecretString::new("xK9pValidBinanceApiKey1234568mQz");
        let api_secret = SecretString::new("secret-value-for-signing-orders-999");
        let passphrase = SecretString::new("okx-passphrase-42");

        let encrypted = vault
            .encrypt_for_user(42, &api_key, &api_secret, Some(&passphrase))
            .expect("encryption with passphrase should succeed");

        assert_eq!(encrypted.encryption_version, 2);
        assert_eq!(encrypted.api_key_masked, "xK9p...8mQz");
        assert_ne!(encrypted.api_key_iv, encrypted.api_secret_iv);
        assert_ne!(encrypted.passphrase_iv.as_deref(), Some(encrypted.api_key_iv.as_str()));
        assert_ne!(
            encrypted.passphrase_iv.as_deref(),
            Some(encrypted.api_secret_iv.as_str())
        );

        let decrypted = vault
            .decrypt_for_user(42, &encrypted)
            .expect("decryption with matching user_id should succeed");

        assert_eq!(decrypted.api_key.expose_secret(), api_key.expose_secret());
        assert_eq!(decrypted.api_secret.expose_secret(), api_secret.expose_secret());
        assert_eq!(
            decrypted.passphrase.as_ref().map(SecretString::expose_secret),
            Some("okx-passphrase-42")
        );

        let encrypted_no_pass = vault
            .encrypt_for_user(42, &api_key, &api_secret, None)
            .expect("encryption without passphrase should succeed");
        assert!(encrypted_no_pass.encrypted_passphrase.is_none());
        assert!(encrypted_no_pass.passphrase_iv.is_none());
        assert!(encrypted_no_pass.passphrase_auth_tag.is_none());
        assert_ne!(encrypted_no_pass.api_key_iv, encrypted_no_pass.api_secret_iv);

        let decrypted_no_pass = vault
            .decrypt_for_user(42, &encrypted_no_pass)
            .expect("decryption without passphrase should succeed");
        assert!(decrypted_no_pass.passphrase.is_none());
    }

    #[test]
    fn wrong_user_id_aad_fails_decryption() {
        let vault = test_vault();
        let api_key = SecretString::new("xK9pValidApiKey8mQz");
        let api_secret = SecretString::new("very-secret-api-secret");

        let encrypted = vault
            .encrypt_for_user(100, &api_key, &api_secret, None)
            .expect("encryption should succeed");

        let err = vault
            .decrypt_for_user(101, &encrypted)
            .expect_err("wrong user_id AAD must reject decryption");
        assert!(matches!(err, VaultError::DecryptionFailed));
    }

    #[test]
    fn encrypt_produces_distinct_salts_and_ivs_across_calls() {
        let vault = test_vault();
        let api_key = SecretString::new("xK9pValidApiKey8mQz");
        let api_secret = SecretString::new("very-secret-api-secret");

        let first = vault
            .encrypt_for_user(1, &api_key, &api_secret, None)
            .expect("first encrypt");
        let second = vault
            .encrypt_for_user(1, &api_key, &api_secret, None)
            .expect("second encrypt");

        assert_ne!(first.key_salt, second.key_salt);
        assert_ne!(first.api_key_iv, second.api_key_iv);
        assert_ne!(first.api_secret_iv, second.api_secret_iv);
        assert_ne!(first.encrypted_api_key, second.encrypted_api_key);
        assert_ne!(first.encrypted_api_secret, second.encrypted_api_secret);
    }

    #[test]
    fn static_encrypt_decrypt_roundtrip_uses_env_or_test_fallback() {
        let api_key = SecretString::new("mockValidKey12345678");
        let api_secret = SecretString::new("mockValidSecret12345678");

        // Ensure default 600_000 iterations or test env works via static API too
        let encrypted = CryptoVault::encrypt_credentials(77, &api_key, &api_secret, None)
            .expect("static encrypt_credentials should succeed");
        let decrypted =
            CryptoVault::decrypt_credentials(77, &encrypted).expect("static decrypt_credentials should succeed");

        assert_eq!(decrypted.api_key.expose_secret(), api_key.expose_secret());
        assert_eq!(decrypted.api_secret.expose_secret(), api_secret.expose_secret());
    }

    #[test]
    fn short_or_missing_master_key_is_rejected() {
        assert!(matches!(
            CryptoVault::new(Vec::new(), 1_000),
            Err(VaultError::MissingMasterKey)
        ));
        assert!(matches!(
            CryptoVault::new(b"short".to_vec(), 1_000),
            Err(VaultError::InvalidMasterKey(_))
        ));
        assert!(matches!(
            CryptoVault::new(vec![b'a'; 31], 1_000),
            Err(VaultError::InvalidMasterKey(_))
        ));
        assert!(CryptoVault::new(vec![b'a'; 32], 1_000).is_ok());
    }

    #[test]
    fn system_json_roundtrip_seals_secrets_and_rejects_tampering() {
        let vault = test_vault();
        let payload = serde_json::json!({
            "update_id": 12345,
            "message": { "text": "my-secret-binance-api-key-999" }
        });

        let sealed = vault
            .encrypt_system_json(&payload)
            .expect("encrypt_system_json should succeed");
        assert!(!sealed.contains("my-secret-binance-api-key-999"));
        assert!(sealed.starts_with("v1:"));

        let decrypted = vault
            .decrypt_system_json(&sealed)
            .expect("decrypt_system_json should succeed");
        assert_eq!(decrypted, payload);

        let mut parts: Vec<String> = sealed.split(':').map(str::to_owned).collect();
        parts[0] = "v2".to_owned();
        assert!(matches!(
            vault.decrypt_system_json(&parts.join(":")),
            Err(VaultError::MalformedPayload(_))
        ));

        let other_vault = CryptoVault::new(b"another-unit-test-master-key-32-bytes!".to_vec(), 1_000).unwrap();
        assert!(matches!(
            other_vault.decrypt_system_json(&sealed),
            Err(VaultError::DecryptionFailed)
        ));
    }

    #[test]
    fn previous_master_key_fallback_decrypts_user_and_system_payloads() {
        let old_key = b"old-master-key-at-least-32-bytes-long!".to_vec();
        let new_key = b"new-master-key-at-least-32-bytes-long!".to_vec();

        let old_vault = CryptoVault::new(old_key.clone(), 1_000).unwrap();
        let rotating_vault = CryptoVault::with_previous_master_key(new_key.clone(), Some(old_key), 1_000).unwrap();
        assert!(rotating_vault.has_previous_master_key());

        let api_key = SecretString::new("xK9pValidBinanceApiKey1234568mQz");
        let api_secret = SecretString::new("secret-value-for-signing-orders-999");

        let encrypted_with_old = old_vault.encrypt_for_user(55, &api_key, &api_secret, None).unwrap();
        let (decrypted, used_prev) = rotating_vault
            .decrypt_for_user_with_key_source(55, &encrypted_with_old)
            .expect("fallback decryption should succeed");
        assert!(used_prev);
        assert_eq!(decrypted.api_key.expose_secret(), api_key.expose_secret());
        assert_eq!(decrypted.api_secret.expose_secret(), api_secret.expose_secret());

        let reencrypted_with_new = rotating_vault
            .encrypt_for_user(55, &decrypted.api_key, &decrypted.api_secret, None)
            .unwrap();
        let (_, used_prev_after) = rotating_vault
            .decrypt_for_user_with_key_source(55, &reencrypted_with_new)
            .expect("primary decryption should succeed");
        assert!(!used_prev_after);

        let sealed_old = old_vault
            .encrypt_system_json(&serde_json::json!({ "ok": true }))
            .unwrap();
        assert_eq!(
            rotating_vault.decrypt_system_json(&sealed_old).unwrap(),
            serde_json::json!({ "ok": true })
        );

        let new_only = CryptoVault::new(new_key, 1_000).unwrap();
        assert!(matches!(
            new_only.decrypt_for_user(55, &encrypted_with_old),
            Err(VaultError::DecryptionFailed)
        ));
        assert!(new_only.decrypt_for_user(55, &reencrypted_with_new).is_ok());
    }

    #[test]
    fn validate_raw_key_accepts_hex_and_base64_and_rejects_short_keys() {
        let hex64 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(CryptoVault::validate_raw_key(hex64).is_ok());

        let b64_32 = format!("base64:{}", BASE64.encode([9u8; 32]));
        assert!(CryptoVault::validate_raw_key(&b64_32).is_ok());

        let b64_16 = format!("base64:{}", BASE64.encode([9u8; 16]));
        assert!(matches!(
            CryptoVault::validate_raw_key(&b64_16),
            Err(VaultError::InvalidMasterKey(_))
        ));

        assert!(matches!(
            CryptoVault::validate_raw_key("too-short"),
            Err(VaultError::InvalidMasterKey(_))
        ));
        assert!(matches!(
            CryptoVault::validate_raw_key("   "),
            Err(VaultError::MissingMasterKey)
        ));
    }
}
