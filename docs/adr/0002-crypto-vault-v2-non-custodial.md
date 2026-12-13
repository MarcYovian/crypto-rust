# ADR-0002: Non-Custodial `CryptoVault` v2 Envelope Encryption

- **Status:** Accepted
- **Date:** 2026-12-04
- **Deciders:** Core Engineering & Security

## Context

`crypto-rust` is a multi-tenant trading platform that stores user exchange API keys and secrets in PostgreSQL to execute futures trades and stream account updates. Plaintext storage or single-key ECB/CBC encryption exposes all tenants if the database or backups are compromised, and storing withdrawal-enabled keys turns the platform into a high-value custodial target.

## Decision Drivers

1. Zero plaintext API secrets at rest (DB, logs, flash messages, or memory dumps).
2. Cryptographic tenant binding so ciphertext from User A cannot be transplanted to User B.
3. Strict non-custodial boundary rejecting any API key with withdrawal permissions.

## Decision

Implement `CryptoVault` v2 (`src/services/crypto_vault.rs`, `ENCRYPTION_VERSION_V2 = 2`) backed by `exchange_accounts` and `exchange_credential_secrets`:

1. **Key Derivation:** Derive a per-record master key from `VAULT_MASTER_KEY` + 32-byte random `key_salt` using PBKDF2-HMAC-SHA256 (`600,000` iterations), then expand separate per-field subkeys (`api_key`, `api_secret`, optional `passphrase`) via HKDF-SHA256.
2. **Authenticated Encryption:** Encrypt each field with AES-256-GCM using distinct 96-bit random IVs (enforced at DB level via `chk_secrets_distinct_ivs`), storing per-field 16-byte auth tags and binding `user_id` as Additional Authenticated Data (AAD).
3. **Memory & Log Hygiene:** Wrap decrypted secrets in `SecretString(Zeroizing<String>)` with `[REDACTED]` `Debug` output, scrub `api_key`/`api_secret`/`passphrase` from validation flashes (`src/app.rs`), and refuse production startup if `VAULT_MASTER_KEY` is missing (`src/config/services.rs`).
4. **Non-Custodial Gate:** Probe exchange key permissions before saving and enforce `CHECK (can_withdraw = FALSE)` (`chk_ea_non_custodial`) in PostgreSQL. Deleting a credential performs immediate cryptographic key shredding of all ciphertext, salts, IVs, and auth tags.

## Consequences

- **Positive:** Database compromise without `VAULT_MASTER_KEY` yields no usable credentials; cross-tenant ciphertext replay fails GCM AAD verification; withdrawal abuse is blocked structurally.
- **Negative:** PBKDF2 with `600,000` iterations adds measurable CPU latency during credential save/decrypt (mitigated by keeping decrypt calls scoped to execution/stream setup, not per-tick loops).
- **Risk Mitigation:** Never alter `ENCRYPTION_VERSION_V2` parameters in-place without a versioned migration path (`encryption_version = 3`).
