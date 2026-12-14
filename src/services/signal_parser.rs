use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::LazyLock;

use laravel::db;
use regex::Regex;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SignalSide {
    Long,
    Short,
}

impl SignalSide {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Long => "LONG",
            Self::Short => "SHORT",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedSignal {
    pub raw_symbol: String,
    pub normalized_symbol: String,
    pub side: SignalSide,
    pub entry_min: Option<Decimal>,
    pub entry_max: Option<Decimal>,
    pub entry_target: Decimal,
    pub stop_loss: Decimal,
    pub targets: Vec<Decimal>,
    pub leverage: i32,
    pub confidence_score: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidatedSignal {
    pub parsed: ParsedSignal,
    pub stop_distance_pct: Decimal,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SignalValidationError {
    #[error("at least {required} targets are required, found {found}")]
    InsufficientTargets { found: usize, required: usize },
    #[error("entry range is inverted: min ({min}) > max ({max})")]
    InvalidEntryRange { min: Decimal, max: Decimal },
    #[error("invalid LONG hierarchy: {reason}")]
    InvalidLongHierarchy { reason: String },
    #[error("invalid SHORT hierarchy: {reason}")]
    InvalidShortHierarchy { reason: String },
    #[error("stop distance {distance_pct}% is outside allowed bounds [{min_pct}%, {max_pct}%]")]
    StopDistanceOutOfBounds {
        distance_pct: Decimal,
        min_pct: Decimal,
        max_pct: Decimal,
    },
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SignalParseError {
    #[error("signal message is empty")]
    EmptyMessage,
    #[error("missing trading symbol")]
    MissingSymbol,
    #[error("missing trade side (LONG/SHORT)")]
    MissingSide,
    #[error("conflicting trade sides detected in signal")]
    ConflictingSides,
    #[error("missing entry price")]
    MissingEntry,
    #[error("invalid entry price: {raw}")]
    InvalidEntry { raw: String },
    #[error("missing stop loss")]
    MissingStopLoss,
    #[error("invalid stop loss: {raw}")]
    InvalidStopLoss { raw: String },
    #[error("missing take profit targets")]
    MissingTargets,
    #[error("invalid target price: {raw}")]
    InvalidTarget { raw: String },
    #[error("leverage {value} is outside allowed range 1..=125")]
    InvalidLeverage { value: i32 },
    #[error("confidence score {value} is outside allowed range 0..=100")]
    InvalidConfidence { value: i32 },
    #[error("{field} must be strictly positive, got {value}")]
    NonPositivePrice { field: &'static str, value: Decimal },
    #[error(transparent)]
    Validation(#[from] SignalValidationError),
}

// ---------------------------------------------------------------------------
// LazyLock compiled regexes (zero per-call compilation)
// ---------------------------------------------------------------------------

static LABELED_SYMBOL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:^|[\n|;(]|\s)(?:pair|symbol|coin|ticker|asset|instrument)[ \t]*[:=][ \t]*([#$]?[A-Za-z0-9]+(?:[/_-][A-Za-z0-9]+)*(?:\.[Pp]|:[A-Za-z0-9]+)?)"
    )
    .expect("valid LABELED_SYMBOL_RE")
});

static EXPLICIT_PAIR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:^|[\s(\[|;,])([#$]?[A-Za-z0-9]*[A-Za-z][A-Za-z0-9]*(?:[/_-](?:USDT|USDC|BUSD|FDUSD)(?:[-_]?(?:SWAP|PERP))?|(?:USDT|USDC|BUSD|FDUSD)(?:\.P|-SWAP|-PERP|:USDT)?))(?:$|[\s),.\]:;!?|\n])"
    )
    .expect("valid EXPLICIT_PAIR_RE")
});

static CASHTAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|[\s|;,(\[])([#$][A-Za-z0-9]{2,20})\b").expect("valid CASHTAG_RE"));

static BARE_SYMBOL_SIDE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b([A-Za-z0-9]{2,15})\s+(?:LONG|SHORT|BUY|SELL|BULL|BEAR)\b|\b(?:LONG|SHORT|BUY|SELL|BULL|BEAR)\s+([A-Za-z0-9]{2,15})\b"
    )
    .expect("valid BARE_SYMBOL_SIDE_RE")
});

static LABELED_SIDE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:side|direction|position|signal|type)\b[ \t]*[:=\-][ \t]*(LONG|SHORT|BUY|SELL|BULL|BEAR)\b")
        .expect("valid LABELED_SIDE_RE")
});

static PRIMARY_LONG_SIDE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:LONG|BULL)\b").expect("valid PRIMARY_LONG_SIDE_RE"));

static PRIMARY_SHORT_SIDE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:SHORT|BEAR)\b").expect("valid PRIMARY_SHORT_SIDE_RE"));

static FALLBACK_BUY_SIDE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bBUY\b").expect("valid FALLBACK_BUY_SIDE_RE"));

static FALLBACK_SELL_SIDE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bSELL\b").expect("valid FALLBACK_SELL_SIDE_RE"));

static ENTRY_PRIMARY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[\n|;]|\s)(?:entry\s*(?:price|zone|range|target)?|ep|enter)[ \t]*[:=\-]?[ \t]*([^\n|;]+)")
        .expect("valid ENTRY_PRIMARY_RE")
});

static ENTRY_FALLBACK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[\n|;]|\s)(?:buy\s*zone|sell\s*zone|buy|sell)[ \t]*(?:[:=][ \t]*|[ \t]+@?[ \t]*)(\d[^\n|;]*)")
        .expect("valid ENTRY_FALLBACK_RE")
});

static NEXT_FIELD_LABEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:^|\s)(?:stop\s*-?\s*loss|s/l|\bsl\b|invalidation|inval|take\s*profits?|targets?|tp\s*\d*|t\d+|lev(?:erage)?|confidence(?:\s*score)?)\b"
    )
    .expect("valid NEXT_FIELD_LABEL_RE")
});

static ENTRY_RANGE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(-?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?)[ \t]*(?:-|to)[ \t]*(-?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?)",
    )
    .expect("valid ENTRY_RANGE_RE")
});

static NUMBER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"-?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?").expect("valid NUMBER_RE"));

static INLINE_DASH_SEP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d)-(\d)").expect("valid INLINE_DASH_SEP_RE"));

static STOP_LOSS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[\n|;]|\s)(?:stop\s*-?\s*loss|s/l|\bsl\b|invalidation|inval)[ \t]*[:=\-]?[ \t]*([^\n|;]+)")
        .expect("valid STOP_LOSS_RE")
});

static NUMBERED_TARGET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:^|[\n|;,(\s])(?:take\s*profit|target|tp|t)[ \t]*#?[ \t]*(\d{1,2})\b[ \t]*(?:([:=])[ \t]*\$?(-?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?)|(?:-[ \t]*|[ \t]+)\$?((?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?))\b"
    )
    .expect("valid NUMBERED_TARGET_RE")
});

static TARGET_HEADER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[\n|;]|\s)(?:take\s*profits?|targets?|tps?)[ \t]*[:=\-][ \t]*([^\n|;]*)")
        .expect("valid TARGET_HEADER_RE")
});

static BULLET_LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ \t]*(?:\d+[.)]|[-•>])[ \t]*(.+)$").expect("valid BULLET_LINE_RE"));

static ANY_LABEL_LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^[ \t]*[a-z][a-z0-9 /\-]{1,24}:").expect("valid ANY_LABEL_LINE_RE"));

static LEVERAGE_LABELED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\blev(?:erage)?\b[ \t]*[:=\-]?[ \t]*(-?\d+)(?:[ \t]*x)?\b").expect("valid LEVERAGE_LABELED_RE")
});

static MARGIN_LEV_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\bcross(?:ed)?\b|\bisolated\b)[ \t]*[:=\-]?[ \t]*(-?\d+)[ \t]*x\b")
        .expect("valid MARGIN_LEV_RE")
});

static LEVERAGE_SUFFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|[\s(,|;])(-?\d+)[ \t]*x\b").expect("valid LEVERAGE_SUFFIX_RE"));

static CONFIDENCE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\bconfidence(?:\s*score)?(?:\s*\([^)\n]{1,24}\))?[ \t]*[:=\-]?[ \t]*(-?\d+)(?:\s*(?:/\s*100\b|%))?",
    )
    .expect("valid CONFIDENCE_RE")
});

static NOTE_SECTION_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[^\w\n]*?(?:ai\s*note|note|catatan)\s*[:\-]").expect("valid NOTE_SECTION_LINE_RE")
});

const KEYWORD_BLOCKLIST: &[&str] = &[
    "LONG",
    "SHORT",
    "BUY",
    "SELL",
    "BULL",
    "BEAR",
    "ENTRY",
    "ENTER",
    "SL",
    "TP",
    "LEV",
    "LEVERAGE",
    "CONFIDENCE",
    "SCORE",
    "CROSS",
    "CROSSED",
    "ISOLATED",
    "PERP",
    "PERPETUAL",
    "SPOT",
    "MARGIN",
    "ZONE",
    "RANGE",
    "PRICE",
    "TARGET",
    "TARGETS",
    "STOP",
    "LOSS",
    "STOPLOSS",
    "INVALIDATION",
    "INVAL",
    "PAIR",
    "SYMBOL",
    "COIN",
    "TICKER",
    "ASSET",
    "INSTRUMENT",
    "SIGNAL",
    "LIMIT",
    "MARKET",
    "ORDER",
    "USDT",
    "USDC",
    "BUSD",
    "FDUSD",
];

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

pub fn clean_signal_text(raw: &str) -> String {
    let normalized_newlines = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized_newlines.len());

    for ch in normalized_newlines.nfkc() {
        match ch {
            '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' => {}
            '*' | '_' | '`' | '~' => {}
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2015}' | '\u{2212}' => out.push('-'),
            _ => out.push(ch),
        }
    }

    out
}

pub fn normalize_symbol(raw: &str) -> String {
    let mut s = raw.trim().trim_start_matches(['#', '$']).to_ascii_uppercase();

    loop {
        let mut stripped_any = false;
        for suffix in [".P", "-SWAP", "_SWAP", ":USDT", "-PERP", "_PERP"] {
            if let Some(stripped) = s.strip_suffix(suffix) {
                s = stripped.to_string();
                stripped_any = true;
            }
        }
        if !stripped_any {
            break;
        }
    }
    if let Some(stripped) = s.strip_suffix("PERP")
        && (stripped.ends_with("USDT")
            || stripped.ends_with("USDC")
            || stripped.ends_with("BUSD")
            || stripped.ends_with("FDUSD")
            || stripped.ends_with('-')
            || stripped.ends_with('/'))
    {
        s = stripped.to_string();
    }

    s = s.replace(['/', '-', '_'], "");

    match s.as_str() {
        "PEPE" | "PEPEUSDT" | "1000PEPE" => return "1000PEPEUSDT".to_string(),
        "SHIB" | "SHIBUSDT" | "1000SHIB" => return "1000SHIBUSDT".to_string(),
        "FLOKI" | "FLOKIUSDT" | "1000FLOKI" => return "1000FLOKIUSDT".to_string(),
        "BONK" | "BONKUSDT" | "1000BONK" => return "1000BONKUSDT".to_string(),
        "LUNC" | "LUNCUSDT" | "1000LUNC" => return "1000LUNCUSDT".to_string(),
        "XEC" | "XECUSDT" | "1000XEC" => return "1000XECUSDT".to_string(),
        "SATS" | "SATSUSDT" | "1000SATS" => return "1000SATSUSDT".to_string(),
        "RATS" | "RATSUSDT" | "1000RATS" => return "1000RATSUSDT".to_string(),
        _ => {}
    }

    if s.is_empty() {
        return s;
    }

    let has_quote = s.ends_with("USDT") || s.ends_with("USDC") || s.ends_with("BUSD") || s.ends_with("FDUSD");

    if has_quote { s } else { format!("{s}USDT") }
}

pub fn parse_signal_fields(raw_message: &str) -> Result<ParsedSignal, SignalParseError> {
    let cleaned = clean_signal_text(raw_message);
    if cleaned.trim().is_empty() {
        return Err(SignalParseError::EmptyMessage);
    }

    let raw_symbol = extract_symbol(&cleaned).ok_or(SignalParseError::MissingSymbol)?;
    let normalized_symbol = normalize_symbol(&raw_symbol);

    let side = extract_side(&cleaned)?;
    let (entry_min, entry_max, entry_target) = extract_entry(&cleaned)?;
    let stop_loss = extract_stop_loss(&cleaned)?;
    let targets = extract_targets(&cleaned)?;
    let leverage = extract_leverage(&cleaned)?;
    let confidence_score = extract_confidence(&cleaned)?;

    Ok(ParsedSignal {
        raw_symbol,
        normalized_symbol,
        side,
        entry_min,
        entry_max,
        entry_target,
        stop_loss,
        targets,
        leverage,
        confidence_score,
    })
}

pub fn validate_signal_hierarchy(parsed: &ParsedSignal) -> Result<Decimal, SignalValidationError> {
    if parsed.targets.len() < 3 {
        return Err(SignalValidationError::InsufficientTargets {
            found: parsed.targets.len(),
            required: 3,
        });
    }

    if let (Some(min), Some(max)) = (parsed.entry_min, parsed.entry_max)
        && min > max
    {
        return Err(SignalValidationError::InvalidEntryRange { min, max });
    }

    match parsed.side {
        SignalSide::Long => {
            if let (Some(min), Some(max)) = (parsed.entry_min, parsed.entry_max) {
                if parsed.stop_loss >= min {
                    return Err(SignalValidationError::InvalidLongHierarchy {
                        reason: format!("stop_loss ({}) must be < entry_min ({min})", parsed.stop_loss),
                    });
                }
                if max >= parsed.targets[0] {
                    return Err(SignalValidationError::InvalidLongHierarchy {
                        reason: format!("entry_max ({max}) must be < tp1 ({})", parsed.targets[0]),
                    });
                }
            }
            if parsed.stop_loss >= parsed.entry_target {
                return Err(SignalValidationError::InvalidLongHierarchy {
                    reason: format!(
                        "stop_loss ({}) must be < entry_target ({})",
                        parsed.stop_loss, parsed.entry_target
                    ),
                });
            }
            if parsed.entry_target >= parsed.targets[0] {
                return Err(SignalValidationError::InvalidLongHierarchy {
                    reason: format!(
                        "entry_target ({}) must be < tp1 ({})",
                        parsed.entry_target, parsed.targets[0]
                    ),
                });
            }
            for idx in 1..parsed.targets.len() {
                if parsed.targets[idx - 1] >= parsed.targets[idx] {
                    return Err(SignalValidationError::InvalidLongHierarchy {
                        reason: format!(
                            "tp{} ({}) must be < tp{} ({})",
                            idx,
                            parsed.targets[idx - 1],
                            idx + 1,
                            parsed.targets[idx]
                        ),
                    });
                }
            }
        }
        SignalSide::Short => {
            if let (Some(min), Some(max)) = (parsed.entry_min, parsed.entry_max) {
                if parsed.targets[0] >= min {
                    return Err(SignalValidationError::InvalidShortHierarchy {
                        reason: format!("tp1 ({}) must be < entry_min ({min})", parsed.targets[0]),
                    });
                }
                if max >= parsed.stop_loss {
                    return Err(SignalValidationError::InvalidShortHierarchy {
                        reason: format!("entry_max ({max}) must be < stop_loss ({})", parsed.stop_loss),
                    });
                }
            }
            if parsed.targets[0] >= parsed.entry_target {
                return Err(SignalValidationError::InvalidShortHierarchy {
                    reason: format!(
                        "tp1 ({}) must be < entry_target ({})",
                        parsed.targets[0], parsed.entry_target
                    ),
                });
            }
            if parsed.entry_target >= parsed.stop_loss {
                return Err(SignalValidationError::InvalidShortHierarchy {
                    reason: format!(
                        "entry_target ({}) must be < stop_loss ({})",
                        parsed.entry_target, parsed.stop_loss
                    ),
                });
            }
            for idx in 1..parsed.targets.len() {
                if parsed.targets[idx] >= parsed.targets[idx - 1] {
                    return Err(SignalValidationError::InvalidShortHierarchy {
                        reason: format!(
                            "tp{} ({}) must be < tp{} ({})",
                            idx + 1,
                            parsed.targets[idx],
                            idx,
                            parsed.targets[idx - 1]
                        ),
                    });
                }
            }
        }
    }

    let stop_distance_pct = ((parsed.entry_target - parsed.stop_loss).abs() / parsed.entry_target) * Decimal::from(100);
    let min_pct = Decimal::new(10, 2); // 0.10
    let max_pct = Decimal::new(1500, 2); // 15.00

    if stop_distance_pct < min_pct || stop_distance_pct > max_pct {
        return Err(SignalValidationError::StopDistanceOutOfBounds {
            distance_pct: stop_distance_pct,
            min_pct,
            max_pct,
        });
    }

    Ok(stop_distance_pct)
}

pub fn parse_and_validate_signal(raw_message: &str) -> Result<ValidatedSignal, SignalParseError> {
    let parsed = parse_signal_fields(raw_message)?;
    let stop_distance_pct = validate_signal_hierarchy(&parsed)?;

    Ok(ValidatedSignal {
        parsed,
        stop_distance_pct,
    })
}

pub async fn resolve_instrument_id(exchange_id: i16, symbol: &str) -> laravel::Result<Option<i32>> {
    let raw_upper = symbol.trim().trim_start_matches(['#', '$']).to_ascii_uppercase();
    let normalized = normalize_symbol(symbol);

    if normalized.is_empty() && raw_upper.is_empty() {
        return Ok(None);
    }

    let alias_id: Option<i32> = db::query!(
        "SELECT ia.instrument_id
         FROM instrument_aliases ia
         JOIN instruments i ON i.id = ia.instrument_id
         WHERE ia.exchange_id = {exchange_id}
           AND ia.is_active = TRUE
           AND i.is_active = TRUE
           AND UPPER(ia.alias) IN ({raw_upper}, {normalized})
         LIMIT 1"
    )
    .scalar::<i32>()
    .await?;

    if alias_id.is_some() {
        return Ok(alias_id);
    }

    db::query!(
        "SELECT id
         FROM instruments
         WHERE exchange_id = {exchange_id}
           AND is_active = TRUE
           AND UPPER(ticker) = {normalized}
         LIMIT 1"
    )
    .scalar::<i32>()
    .await
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn is_keyword(token: &str) -> bool {
    let upper = token.trim().trim_start_matches(['#', '$']).to_ascii_uppercase();
    KEYWORD_BLOCKLIST.contains(&upper.as_str())
}

fn clean_raw_symbol(token: &str) -> String {
    token.trim().trim_start_matches(['#', '$']).to_ascii_uppercase()
}

fn extract_symbol(cleaned: &str) -> Option<String> {
    if let Some(cap) = LABELED_SYMBOL_RE.captures(cleaned)
        && let Some(m) = cap.get(1)
    {
        let cand = clean_raw_symbol(m.as_str());
        if !cand.is_empty() && !is_keyword(&cand) {
            return Some(cand);
        }
    }

    if let Some(cap) = EXPLICIT_PAIR_RE.captures(cleaned)
        && let Some(m) = cap.get(1)
    {
        let cand = clean_raw_symbol(m.as_str());
        if !cand.is_empty() && !is_keyword(&cand) {
            return Some(cand);
        }
    }

    for cap in CASHTAG_RE.captures_iter(cleaned) {
        if let Some(m) = cap.get(1) {
            let cand = clean_raw_symbol(m.as_str());
            if !cand.is_empty() && !is_keyword(&cand) && !cand.chars().all(|c| c.is_ascii_digit()) {
                return Some(cand);
            }
        }
    }

    for cap in BARE_SYMBOL_SIDE_RE.captures_iter(cleaned) {
        let m = cap.get(1).or_else(|| cap.get(2));
        if let Some(matched) = m {
            let cand = clean_raw_symbol(matched.as_str());
            if !cand.is_empty() && !is_keyword(&cand) && !cand.chars().all(|c| c.is_ascii_digit()) {
                return Some(cand);
            }
        }
    }

    None
}

fn side_from_keyword(kw: &str) -> Option<SignalSide> {
    match kw.to_ascii_uppercase().as_str() {
        "LONG" | "BUY" | "BULL" => Some(SignalSide::Long),
        "SHORT" | "SELL" | "BEAR" => Some(SignalSide::Short),
        _ => None,
    }
}

fn strip_note_sections(cleaned: &str) -> String {
    cleaned
        .lines()
        .filter(|line| !NOTE_SECTION_LINE_RE.is_match(line))
        .collect::<Vec<_>>()
        .join("\n")
}

fn extract_side_from_text(text: &str) -> Result<SignalSide, SignalParseError> {
    let mut labeled_long = false;
    let mut labeled_short = false;
    for cap in LABELED_SIDE_RE.captures_iter(text) {
        if let Some(m) = cap.get(1) {
            match side_from_keyword(m.as_str()) {
                Some(SignalSide::Long) => labeled_long = true,
                Some(SignalSide::Short) => labeled_short = true,
                None => {}
            }
        }
    }
    match (labeled_long, labeled_short) {
        (true, false) => return Ok(SignalSide::Long),
        (false, true) => return Ok(SignalSide::Short),
        (true, true) => return Err(SignalParseError::ConflictingSides),
        (false, false) => {}
    }

    let has_primary_long = PRIMARY_LONG_SIDE_RE.is_match(text);
    let has_primary_short = PRIMARY_SHORT_SIDE_RE.is_match(text);
    match (has_primary_long, has_primary_short) {
        (true, false) => return Ok(SignalSide::Long),
        (false, true) => return Ok(SignalSide::Short),
        (true, true) => return Err(SignalParseError::ConflictingSides),
        (false, false) => {}
    }

    let has_buy = FALLBACK_BUY_SIDE_RE.is_match(text);
    let has_sell = FALLBACK_SELL_SIDE_RE.is_match(text);
    match (has_buy, has_sell) {
        (true, false) => Ok(SignalSide::Long),
        (false, true) => Ok(SignalSide::Short),
        (true, true) => Err(SignalParseError::ConflictingSides),
        (false, false) => Err(SignalParseError::MissingSide),
    }
}

fn extract_side(cleaned: &str) -> Result<SignalSide, SignalParseError> {
    let stripped = strip_note_sections(cleaned);
    match extract_side_from_text(&stripped) {
        Err(SignalParseError::MissingSide) if stripped != cleaned => extract_side_from_text(cleaned),
        res => res,
    }
}

fn truncate_at_next_label(segment: &str) -> &str {
    match NEXT_FIELD_LABEL_RE.find(segment) {
        Some(m) => segment[..m.start()].trim(),
        None => segment.trim(),
    }
}

fn parse_decimal_token(raw: &str) -> Option<Decimal> {
    let normalized = raw.trim().replace(',', "");
    Decimal::from_str(&normalized).ok()
}

fn ensure_positive(field: &'static str, value: Decimal) -> Result<Decimal, SignalParseError> {
    if value <= Decimal::ZERO {
        Err(SignalParseError::NonPositivePrice { field, value })
    } else {
        Ok(value)
    }
}

fn extract_entry(cleaned: &str) -> Result<(Option<Decimal>, Option<Decimal>, Decimal), SignalParseError> {
    let raw_segment = ENTRY_PRIMARY_RE
        .captures(cleaned)
        .and_then(|c| c.get(1))
        .or_else(|| ENTRY_FALLBACK_RE.captures(cleaned).and_then(|c| c.get(1)))
        .map(|m| truncate_at_next_label(m.as_str()))
        .ok_or(SignalParseError::MissingEntry)?;

    if let Some(range_cap) = ENTRY_RANGE_RE.captures(raw_segment) {
        let min_raw = range_cap.get(1).map(|m| m.as_str()).unwrap_or_default();
        let max_raw = range_cap.get(2).map(|m| m.as_str()).unwrap_or_default();
        let min = parse_decimal_token(min_raw).ok_or_else(|| SignalParseError::InvalidEntry {
            raw: raw_segment.to_string(),
        })?;
        let max = parse_decimal_token(max_raw).ok_or_else(|| SignalParseError::InvalidEntry {
            raw: raw_segment.to_string(),
        })?;

        ensure_positive("entry_min", min)?;
        ensure_positive("entry_max", max)?;

        let target = (min + max) / Decimal::TWO;
        return Ok((Some(min), Some(max), target));
    }

    let first_num = NUMBER_RE
        .find(raw_segment)
        .and_then(|m| parse_decimal_token(m.as_str()))
        .ok_or_else(|| SignalParseError::InvalidEntry {
            raw: raw_segment.to_string(),
        })?;

    ensure_positive("entry_target", first_num)?;
    Ok((None, None, first_num))
}

fn extract_stop_loss(cleaned: &str) -> Result<Decimal, SignalParseError> {
    let raw_value = STOP_LOSS_RE
        .captures(cleaned)
        .and_then(|c| c.get(1))
        .map(|m| truncate_at_next_label(m.as_str()))
        .ok_or(SignalParseError::MissingStopLoss)?;

    let sl = NUMBER_RE
        .find(raw_value)
        .and_then(|m| parse_decimal_token(m.as_str()))
        .ok_or_else(|| SignalParseError::InvalidStopLoss {
            raw: raw_value.to_string(),
        })?;

    ensure_positive("stop_loss", sl)
}

fn extract_targets(cleaned: &str) -> Result<Vec<Decimal>, SignalParseError> {
    let mut numbered: BTreeMap<usize, Decimal> = BTreeMap::new();

    for cap in NUMBERED_TARGET_RE.captures_iter(cleaned) {
        let idx_str = cap.get(1).map(|m| m.as_str()).unwrap_or_default();
        let raw_price = cap
            .get(3)
            .or_else(|| cap.get(4))
            .map(|m| m.as_str().trim())
            .unwrap_or_default();
        let idx = idx_str.parse::<usize>().map_err(|_| SignalParseError::InvalidTarget {
            raw: raw_price.to_string(),
        })?;

        let price = parse_decimal_token(raw_price).ok_or_else(|| SignalParseError::InvalidTarget {
            raw: raw_price.to_string(),
        })?;

        ensure_positive("target_price", price)?;
        numbered.insert(idx, price);
    }

    if !numbered.is_empty() {
        return Ok(numbered.into_values().collect());
    }

    let lines: Vec<&str> = cleaned.lines().collect();
    let mut unnumbered = Vec::new();

    for (line_idx, line) in lines.iter().enumerate() {
        for segment in line.split(['|', ';']) {
            let trimmed_seg = segment.trim();
            if trimmed_seg.to_ascii_lowercase().starts_with("entry target") {
                continue;
            }
            if let Some(cap) = TARGET_HEADER_RE.captures(trimmed_seg) {
                let rest_raw = cap
                    .get(1)
                    .map(|m| truncate_at_next_label(m.as_str()))
                    .unwrap_or_default();
                let rest_sep = INLINE_DASH_SEP_RE.replace_all(rest_raw, "$1 $2");
                let rest = INLINE_DASH_SEP_RE.replace_all(&rest_sep, "$1 $2");
                if !rest.is_empty() {
                    for m in NUMBER_RE.find_iter(&rest) {
                        let price = parse_decimal_token(m.as_str()).ok_or_else(|| SignalParseError::InvalidTarget {
                            raw: m.as_str().to_string(),
                        })?;
                        ensure_positive("target_price", price)?;
                        unnumbered.push(price);
                    }
                }

                if unnumbered.is_empty() {
                    for next_line in lines.iter().skip(line_idx + 1) {
                        let trimmed = next_line.trim();
                        if trimmed.is_empty() || ANY_LABEL_LINE_RE.is_match(trimmed) {
                            break;
                        }
                        let body = BULLET_LINE_RE
                            .captures(trimmed)
                            .and_then(|c| c.get(1))
                            .map(|m| m.as_str())
                            .unwrap_or(trimmed);

                        let mut found_in_line = false;
                        for m in NUMBER_RE.find_iter(body) {
                            let price =
                                parse_decimal_token(m.as_str()).ok_or_else(|| SignalParseError::InvalidTarget {
                                    raw: m.as_str().to_string(),
                                })?;
                            ensure_positive("target_price", price)?;
                            unnumbered.push(price);
                            found_in_line = true;
                        }
                        if !found_in_line {
                            break;
                        }
                    }
                }

                if !unnumbered.is_empty() {
                    return Ok(unnumbered);
                }
            }
        }
    }

    Err(SignalParseError::MissingTargets)
}

fn extract_leverage(cleaned: &str) -> Result<i32, SignalParseError> {
    let raw_lev = LEVERAGE_LABELED_RE
        .captures(cleaned)
        .and_then(|c| c.get(1))
        .or_else(|| MARGIN_LEV_RE.captures(cleaned).and_then(|c| c.get(1)))
        .or_else(|| LEVERAGE_SUFFIX_RE.captures(cleaned).and_then(|c| c.get(1)));

    let Some(m) = raw_lev else {
        return Ok(10);
    };

    let value = m
        .as_str()
        .parse::<i32>()
        .map_err(|_| SignalParseError::InvalidLeverage { value: 0 })?;

    if !(1..=125).contains(&value) {
        return Err(SignalParseError::InvalidLeverage { value });
    }

    Ok(value)
}

fn extract_confidence(cleaned: &str) -> Result<i32, SignalParseError> {
    let Some(cap) = CONFIDENCE_RE.captures(cleaned) else {
        return Ok(0);
    };

    let value = cap
        .get(1)
        .and_then(|m| m.as_str().parse::<i32>().ok())
        .ok_or(SignalParseError::InvalidConfidence { value: -1 })?;

    if !(0..=100).contains(&value) {
        return Err(SignalParseError::InvalidConfidence { value });
    }

    Ok(value)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).expect("valid decimal")
    }

    #[test]
    fn clean_signal_text_normalizes_unicode_dashes_zwc_and_markdown() {
        let raw = "\u{FEFF}*Pair:* `ＰＥＰＥ／ＵＳＤＴ`\u{200B}\r\n_Side:_ **ＬＯＮＧ**\u{200C}\r~Entry:~ ０．０１０\u{2013}０．０１２\u{200D}\nSL: ０．００９\u{2014}0\nDiff: \u{2212}1";
        let cleaned = clean_signal_text(raw);
        assert_eq!(
            cleaned,
            "Pair: PEPE/USDT\nSide: LONG\nEntry: 0.010-0.012\nSL: 0.009-0\nDiff: -1"
        );
    }

    #[test]
    fn normalizes_all_eight_1000x_aliases() {
        let cases = [
            ("PEPE", "1000PEPEUSDT"),
            ("PEPE/USDT", "1000PEPEUSDT"),
            ("PEPEUSDT", "1000PEPEUSDT"),
            ("1000PEPE", "1000PEPEUSDT"),
            ("SHIB", "1000SHIBUSDT"),
            ("SHIB/USDT", "1000SHIBUSDT"),
            ("SHIBUSDT", "1000SHIBUSDT"),
            ("FLOKI", "1000FLOKIUSDT"),
            ("FLOKI/USDT", "1000FLOKIUSDT"),
            ("FLOKIUSDT", "1000FLOKIUSDT"),
            ("BONK", "1000BONKUSDT"),
            ("BONK/USDT", "1000BONKUSDT"),
            ("BONKUSDT", "1000BONKUSDT"),
            ("LUNC", "1000LUNCUSDT"),
            ("LUNC/USDT", "1000LUNCUSDT"),
            ("LUNCUSDT", "1000LUNCUSDT"),
            ("XEC", "1000XECUSDT"),
            ("XEC/USDT", "1000XECUSDT"),
            ("XECUSDT", "1000XECUSDT"),
            ("SATS", "1000SATSUSDT"),
            ("SATS/USDT", "1000SATSUSDT"),
            ("SATSUSDT", "1000SATSUSDT"),
            ("RATS", "1000RATSUSDT"),
            ("RATS/USDT", "1000RATSUSDT"),
            ("RATSUSDT", "1000RATSUSDT"),
        ];

        for (input, expected) in cases {
            assert_eq!(normalize_symbol(input), expected, "failed for {input}");
        }
    }

    #[test]
    fn parses_side_variants_and_rejects_missing_or_conflicting() {
        for (kw, expected) in [
            ("LONG", SignalSide::Long),
            ("BUY", SignalSide::Long),
            ("BULL", SignalSide::Long),
            ("SHORT", SignalSide::Short),
            ("SELL", SignalSide::Short),
            ("BEAR", SignalSide::Short),
        ] {
            let msg = if expected == SignalSide::Long {
                format!("BTCUSDT {kw}\nEntry: 95000\nSL: 93000\nTP1: 97000\nTP2: 99000\nTP3: 101000")
            } else {
                format!("BTCUSDT {kw}\nEntry: 95000\nSL: 97000\nTP1: 93000\nTP2: 91000\nTP3: 89000")
            };
            let parsed = parse_and_validate_signal(&msg).expect("valid signal");
            assert_eq!(parsed.parsed.side, expected);
        }

        let missing_side = "BTCUSDT\nEntry: 95000\nSL: 93000\nTP1: 97000\nTP2: 99000\nTP3: 101000";
        assert_eq!(parse_signal_fields(missing_side), Err(SignalParseError::MissingSide));

        let conflicting = "BTCUSDT LONG SHORT\nEntry: 95000\nSL: 93000\nTP1: 97000\nTP2: 99000\nTP3: 101000";
        assert_eq!(
            parse_signal_fields(conflicting),
            Err(SignalParseError::ConflictingSides)
        );
    }

    #[test]
    fn parses_entry_single_and_range_and_rejects_inverted_range() {
        let single = "ETH/USDT LONG\nEntry: 3000\nSL: 2900\nTP1: 3100\nTP2: 3200\nTP3: 3300";
        let res = parse_and_validate_signal(single).expect("valid single entry");
        assert_eq!(res.parsed.entry_min, None);
        assert_eq!(res.parsed.entry_max, None);
        assert_eq!(res.parsed.entry_target, dec("3000"));

        let range = "ETH/USDT LONG\nEntry Zone: 3000 - 3100\nSL: 2900\nTP1: 3200\nTP2: 3300\nTP3: 3400";
        let res = parse_and_validate_signal(range).expect("valid range entry");
        assert_eq!(res.parsed.entry_min, Some(dec("3000")));
        assert_eq!(res.parsed.entry_max, Some(dec("3100")));
        assert_eq!(res.parsed.entry_target, dec("3050"));

        let inverted = "ETH/USDT LONG\nEntry Zone: 3100 - 3000\nSL: 2900\nTP1: 3200\nTP2: 3300\nTP3: 3400";
        let err = parse_and_validate_signal(inverted).unwrap_err();
        assert!(matches!(
            err,
            SignalParseError::Validation(SignalValidationError::InvalidEntryRange { .. })
        ));
    }

    #[test]
    fn parses_optional_leverage_and_confidence_with_bounds() {
        let base = "SOLUSDT LONG\nEntry: 150\nSL: 145\nTP1: 155\nTP2: 160\nTP3: 165";
        let default_res = parse_and_validate_signal(base).expect("valid default");
        assert_eq!(default_res.parsed.leverage, 10);
        assert_eq!(default_res.parsed.confidence_score, 0);

        let valid_1 = format!("{base}\nLev: 1x\nConfidence: 0%");
        let r1 = parse_and_validate_signal(&valid_1).expect("valid 1x / 0%");
        assert_eq!(r1.parsed.leverage, 1);
        assert_eq!(r1.parsed.confidence_score, 0);

        let valid_125 = format!("{base}\nLeverage: 125x\nConfidence Score: 100/100");
        let r125 = parse_and_validate_signal(&valid_125).expect("valid 125x / 100");
        assert_eq!(r125.parsed.leverage, 125);
        assert_eq!(r125.parsed.confidence_score, 100);

        assert_eq!(
            parse_signal_fields(&format!("{base}\nLev: 0x")),
            Err(SignalParseError::InvalidLeverage { value: 0 })
        );
        assert_eq!(
            parse_signal_fields(&format!("{base}\nLev: 126x")),
            Err(SignalParseError::InvalidLeverage { value: 126 })
        );
        assert_eq!(
            parse_signal_fields(&format!("{base}\nLev: -5x")),
            Err(SignalParseError::InvalidLeverage { value: -5 })
        );
        assert_eq!(
            parse_signal_fields(&format!("{base}\nConfidence: -1%")),
            Err(SignalParseError::InvalidConfidence { value: -1 })
        );
        assert_eq!(
            parse_signal_fields(&format!("{base}\nConfidence: 101%")),
            Err(SignalParseError::InvalidConfidence { value: 101 })
        );
    }

    #[test]
    fn parses_numbered_and_unnumbered_targets_and_rejects_under_three() {
        let numbered_4 = "BTCUSDT LONG\nEntry: 95000\nSL: 93000\nTP1: 97000\nTP2: 99000\nTP3: 101000\nTP4: 103000";
        let res = parse_and_validate_signal(numbered_4).expect("4 targets valid");
        assert_eq!(
            res.parsed.targets,
            vec![dec("97000"), dec("99000"), dec("101000"), dec("103000")]
        );

        let inline_list = "BTCUSDT LONG\nEntry: 95000\nSL: 93000\nTargets: 97000 - 99000 - 101000";
        let res = parse_and_validate_signal(inline_list).expect("inline list valid");
        assert_eq!(res.parsed.targets, vec![dec("97000"), dec("99000"), dec("101000")]);

        let multiline_bullets = "BTCUSDT LONG\nEntry: 95000\nSL: 93000\nTargets:\n1) 97000\n2. 99000\n- 101000";
        let res = parse_and_validate_signal(multiline_bullets).expect("multiline bullets valid");
        assert_eq!(res.parsed.targets, vec![dec("97000"), dec("99000"), dec("101000")]);

        let two_targets = "BTCUSDT LONG\nEntry: 95000\nSL: 93000\nTP1: 97000\nTP2: 99000";
        let err = parse_and_validate_signal(two_targets).unwrap_err();
        assert_eq!(
            err,
            SignalParseError::Validation(SignalValidationError::InsufficientTargets { found: 2, required: 3 })
        );
    }

    #[test]
    fn enforces_long_hierarchy_rules() {
        let cases = [
            // stop_loss >= entry
            "BTCUSDT LONG\nEntry: 95000\nSL: 95000\nTP1: 97000\nTP2: 99000\nTP3: 101000",
            // entry_min <= stop_loss
            "BTCUSDT LONG\nEntry: 94000 - 96000\nSL: 94000\nTP1: 97000\nTP2: 99000\nTP3: 101000",
            // entry_max >= tp1
            "BTCUSDT LONG\nEntry: 94000 - 97000\nSL: 92000\nTP1: 97000\nTP2: 99000\nTP3: 101000",
            // tp1 >= tp2
            "BTCUSDT LONG\nEntry: 95000\nSL: 93000\nTP1: 99000\nTP2: 99000\nTP3: 101000",
            // tp2 >= tp3
            "BTCUSDT LONG\nEntry: 95000\nSL: 93000\nTP1: 97000\nTP2: 101000\nTP3: 100000",
        ];

        for msg in cases {
            let err = parse_and_validate_signal(msg).unwrap_err();
            assert!(
                matches!(
                    err,
                    SignalParseError::Validation(SignalValidationError::InvalidLongHierarchy { .. })
                ),
                "expected InvalidLongHierarchy for:\n{msg}\ngot: {err:?}"
            );
        }
    }

    #[test]
    fn enforces_short_hierarchy_rules() {
        let cases = [
            // stop_loss <= entry
            "BTCUSDT SHORT\nEntry: 95000\nSL: 95000\nTP1: 93000\nTP2: 91000\nTP3: 89000",
            // entry_max >= stop_loss
            "BTCUSDT SHORT\nEntry: 94000 - 96000\nSL: 96000\nTP1: 93000\nTP2: 91000\nTP3: 89000",
            // entry_min <= tp1
            "BTCUSDT SHORT\nEntry: 93000 - 95000\nSL: 97000\nTP1: 93000\nTP2: 91000\nTP3: 89000",
            // tp1 <= tp2
            "BTCUSDT SHORT\nEntry: 95000\nSL: 97000\nTP1: 91000\nTP2: 91000\nTP3: 89000",
            // tp2 <= tp3
            "BTCUSDT SHORT\nEntry: 95000\nSL: 97000\nTP1: 93000\nTP2: 89000\nTP3: 90000",
        ];

        for msg in cases {
            let err = parse_and_validate_signal(msg).unwrap_err();
            assert!(
                matches!(
                    err,
                    SignalParseError::Validation(SignalValidationError::InvalidShortHierarchy { .. })
                ),
                "expected InvalidShortHierarchy for:\n{msg}\ngot: {err:?}"
            );
        }
    }

    #[test]
    fn enforces_stop_distance_bounds_for_long_and_short() {
        // Long exact 0.10% -> pass (entry 10000, SL 9990 -> diff 10 -> 0.10%)
        let long_min_pass = "BTCUSDT LONG\nEntry: 10000\nSL: 9990\nTP1: 10100\nTP2: 10200\nTP3: 10300";
        let ok = parse_and_validate_signal(long_min_pass).expect("0.10% should pass");
        assert_eq!(ok.stop_distance_pct, dec("0.10"));

        // Long 0.09% -> fail (entry 10000, SL 9991 -> diff 9 -> 0.09%)
        let long_min_fail = "BTCUSDT LONG\nEntry: 10000\nSL: 9991\nTP1: 10100\nTP2: 10200\nTP3: 10300";
        assert!(matches!(
            parse_and_validate_signal(long_min_fail),
            Err(SignalParseError::Validation(
                SignalValidationError::StopDistanceOutOfBounds { .. }
            ))
        ));

        // Long exact 15.00% -> pass (entry 10000, SL 8500)
        let long_max_pass = "BTCUSDT LONG\nEntry: 10000\nSL: 8500\nTP1: 10100\nTP2: 10200\nTP3: 10300";
        let ok = parse_and_validate_signal(long_max_pass).expect("15.00% should pass");
        assert_eq!(ok.stop_distance_pct, dec("15.00"));

        // Long 15.01% -> fail (entry 10000, SL 8499)
        let long_max_fail = "BTCUSDT LONG\nEntry: 10000\nSL: 8499\nTP1: 10100\nTP2: 10200\nTP3: 10300";
        assert!(matches!(
            parse_and_validate_signal(long_max_fail),
            Err(SignalParseError::Validation(
                SignalValidationError::StopDistanceOutOfBounds { .. }
            ))
        ));

        // Short exact 0.10% -> pass (entry 10000, SL 10010)
        let short_min_pass = "BTCUSDT SHORT\nEntry: 10000\nSL: 10010\nTP1: 9900\nTP2: 9800\nTP3: 9700";
        let ok = parse_and_validate_signal(short_min_pass).expect("0.10% short should pass");
        assert_eq!(ok.stop_distance_pct, dec("0.10"));

        // Short 0.09% -> fail (entry 10000, SL 10009)
        let short_min_fail = "BTCUSDT SHORT\nEntry: 10000\nSL: 10009\nTP1: 9900\nTP2: 9800\nTP3: 9700";
        assert!(matches!(
            parse_and_validate_signal(short_min_fail),
            Err(SignalParseError::Validation(
                SignalValidationError::StopDistanceOutOfBounds { .. }
            ))
        ));

        // Short exact 15.00% -> pass (entry 10000, SL 11500)
        let short_max_pass = "BTCUSDT SHORT\nEntry: 10000\nSL: 11500\nTP1: 9900\nTP2: 9800\nTP3: 9700";
        let ok = parse_and_validate_signal(short_max_pass).expect("15.00% short should pass");
        assert_eq!(ok.stop_distance_pct, dec("15.00"));

        // Short 15.01% -> fail (entry 10000, SL 11501)
        let short_max_fail = "BTCUSDT SHORT\nEntry: 10000\nSL: 11501\nTP1: 9900\nTP2: 9800\nTP3: 9700";
        assert!(matches!(
            parse_and_validate_signal(short_max_fail),
            Err(SignalParseError::Validation(
                SignalValidationError::StopDistanceOutOfBounds { .. }
            ))
        ));
    }

    #[test]
    fn parses_prd_pipe_separated_signal_and_edge_cases() {
        let prd_msg = "Pair: PEPE/USDT | LONG | Entry: 0.010000 | SL: 0.009700 | TP1: 0.010300 | TP2: 0.010600 | TP3: 0.011000 | Lev: 15x";
        let res = parse_and_validate_signal(prd_msg).expect("PRD pipe-separated signal must parse");
        assert_eq!(res.parsed.raw_symbol, "PEPE/USDT");
        assert_eq!(res.parsed.normalized_symbol, "1000PEPEUSDT");
        assert_eq!(res.parsed.side, SignalSide::Long);
        assert_eq!(res.parsed.entry_target, dec("0.010000"));
        assert_eq!(res.parsed.stop_loss, dec("0.009700"));
        assert_eq!(
            res.parsed.targets,
            vec![dec("0.010300"), dec("0.010600"), dec("0.011000")]
        );
        assert_eq!(res.parsed.leverage, 15);
        assert_eq!(res.stop_distance_pct, dec("3.00"));

        let cross_msg = "Cross 1000PEPEUSDT LONG\nEntry: 0.0100\nSL: 0.0097\nTargets: 0.0103,0.0106,0.0110";
        let res = parse_and_validate_signal(cross_msg).expect("Cross 1000PEPEUSDT must parse");
        assert_eq!(res.parsed.normalized_symbol, "1000PEPEUSDT");
        assert_eq!(res.parsed.leverage, 10);
        assert_eq!(res.parsed.targets, vec![dec("0.0103"), dec("0.0106"), dec("0.0110")]);

        let inch_msg =
            "Signal | 1INCH/USDT | LONG | Entry: 0.4000 | SL: 0.3800 | Targets: 0.4200-0.4400-0.4600 | Lev: 10x";
        let res = parse_and_validate_signal(inch_msg).expect("1INCH pipe signal must parse");
        assert_eq!(res.parsed.normalized_symbol, "1INCHUSDT");
        assert_eq!(res.parsed.targets, vec![dec("0.42"), dec("0.44"), dec("0.46")]);

        let inline_spaces = "BTCUSDT LONG Entry 95000 SL 93000 TP1 97000 TP2 99000 TP3 101000";
        let res = parse_and_validate_signal(inline_spaces).expect("space-separated inline signal");
        assert_eq!(res.parsed.targets, vec![dec("97000"), dec("99000"), dec("101000")]);

        let entry_target_label =
            "Pair: BTC/USDT | Direction: LONG | Entry Target: 95000 | SL: 93000 | Targets: 97000, 99000, 101000";
        let res =
            parse_and_validate_signal(entry_target_label).expect("Entry Target label must not collide with Targets");
        assert_eq!(res.parsed.entry_target, dec("95000"));
        assert_eq!(res.parsed.targets, vec![dec("97000"), dec("99000"), dec("101000")]);
    }

    #[test]
    fn parses_ai_agent_chart_pattern_short_signal() {
        let raw = "🤖 AI Agent Detect Chart Pattern\n\n🚨 Symbol: ZECUSDT 🔴 Short\n⏱ Timeframe: 15m\n📈 Leverage: 75x\n🔷 Pattern: Falling Wedge(Contracting)\n\n💰 Entry: 704.4746666667\n🛡 SL: 713.4855733333 (-95.93%)\n🎯 TP1: 695.0226666667 (+100.63%)\n⚡️ TP2: 683.9953333333 (+218.03%)\n🔥 TP3: 680.5754 (+254.44%)\n\n🧠 Confidence Score (AI): 60%\n📝 AI Note: Entry short di 704.47 belum menempel pada batas atas wedge/lower-high yang terkonfirmasi dan arah short-nya bertentangan dengan bias bullish dari pola Falling Wedge(Contracting) yang diklaim, sehingga kualitas sinyalnya sedang; sebaiknya tunggu konfirmasi rejection nyata di garis atas wedge atau gunakan pola acuan yang selaras dengan arah short.\n🔗 Lihat Chart di TradingView\n⚠️ Not Financial Advice";
        let parsed = parse_signal_fields(raw).expect("AI Agent chart pattern signal should parse");

        assert_eq!(parsed.raw_symbol, "ZECUSDT");
        assert_eq!(parsed.normalized_symbol, "ZECUSDT");
        assert_eq!(parsed.side, SignalSide::Short);
        assert_eq!(parsed.leverage, 75);
        assert_eq!(parsed.confidence_score, 60);
        assert_eq!(
            parsed.entry_target,
            Decimal::from_str("704.4746666667").expect("valid decimal")
        );
        assert_eq!(
            parsed.stop_loss,
            Decimal::from_str("713.4855733333").expect("valid decimal")
        );
        assert_eq!(parsed.targets.len(), 3);
        assert!(validate_signal_hierarchy(&parsed).is_ok());
    }

    #[test]
    fn ignores_opposing_side_keyword_inside_ai_note() {
        let raw = "Symbol: BTCUSDT Short\nEntry: 95000\nSL: 97000\nTP1: 93000\nTP2: 91000\nTP3: 89000\n📝 AI Note: Setup opposes long and bull momentum on higher timeframe.";
        let parsed = parse_signal_fields(raw).expect("opposing keywords inside AI Note must be ignored");
        assert_eq!(parsed.side, SignalSide::Short);
    }

    #[test]
    fn benchmark_1000_signals_p95_under_10ms() {
        let sample = "**#PEPE/USDT** `LONG`\nEntry Zone: 0.0100 – 0.0104\nSL: 0.0096\nTP1: 0.0110\nTP2: 0.0118\nTP3: 0.0125\nLeverage: 15x\nConfidence: 88%";
        let mut latencies_ns = Vec::with_capacity(1000);

        for _ in 0..1000 {
            let start = Instant::now();
            let res = parse_and_validate_signal(sample).expect("benchmark signal valid");
            assert_eq!(res.parsed.normalized_symbol, "1000PEPEUSDT");
            latencies_ns.push(start.elapsed().as_nanos());
        }

        latencies_ns.sort_unstable();
        let p95_ns = latencies_ns[949];
        assert!(p95_ns < 10_000_000, "P95 latency {p95_ns}ns exceeded 10ms budget");
    }
}
