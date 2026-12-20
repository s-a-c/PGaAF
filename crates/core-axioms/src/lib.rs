#![forbid(unsafe_code)]

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::fmt;
use std::str::FromStr;
use time::UtcOffset;
use time::format_description::well_known::Rfc3339;

pub use time::OffsetDateTime;
pub use uuid::Uuid;

/// Maximum compact UTF-8 JSONB payload size at gateway ingress (`48 KiB`),
/// reserving 25% headroom below the PG `64 KiB` `jsonb::text` domain check.
pub const MAX_JSONB_COMPACT_BYTES: usize = 49_152;

/// Maximum 0-indexed JSONB nesting depth matching PG `NOT jsonb_path_exists(VALUE, '$.**{9}')`.
pub const MAX_JSONB_DEPTH: usize = 8;

/// PostgreSQL timestamp epoch (`2000-01-01T00:00:00Z`) in Unix seconds.
const PG_EPOCH_UNIX_SECS: i64 = 946_684_800;
const PG_EPOCH_UNIX_MICROS: i128 = (PG_EPOCH_UNIX_SECS as i128) * 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TenantId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AppInstanceId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PrincipalId(pub Uuid);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct IdempotencyKey(pub String);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AggregateKey(pub String);

impl fmt::Display for AggregateKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct IntentType(pub String);

impl fmt::Display for IntentType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboxOrdering {
    StrictFifo,
    Relaxed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LsnError {
    InvalidFormat,
    InvalidHex,
}

impl fmt::Display for LsnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat => write!(f, "LSN must be formatted as <HEX>/<HEX>"),
            Self::InvalidHex => {
                write!(f, "LSN components must be valid 32-bit uppercase/lowercase hex")
            }
        }
    }
}

impl std::error::Error for LsnError {}

/// Strict typed PostgreSQL Log Sequence Number (`upper/lower` hex).
/// Rejects any non-hex character or SQL metacharacter before formatting into `WAIT FOR LSN`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PgLsn {
    upper: u32,
    lower: u32,
}

impl PgLsn {
    pub fn parse(raw: &str) -> Result<Self, LsnError> {
        let mut parts = raw.split('/');
        let hi = parts.next().ok_or(LsnError::InvalidFormat)?;
        let lo = parts.next().ok_or(LsnError::InvalidFormat)?;
        if parts.next().is_some()
            || hi.is_empty()
            || lo.is_empty()
            || hi.len() > 8
            || lo.len() > 8
        {
            return Err(LsnError::InvalidFormat);
        }
        if !hi.bytes().all(|b| b.is_ascii_hexdigit()) || !lo.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(LsnError::InvalidHex);
        }
        let upper = u32::from_str_radix(hi, 16).map_err(|_| LsnError::InvalidHex)?;
        let lower = u32::from_str_radix(lo, 16).map_err(|_| LsnError::InvalidHex)?;
        Ok(Self { upper, lower })
    }

    pub fn as_pg_literal(&self) -> String {
        format!("{:X}/{:X}", self.upper, self.lower)
    }
}

impl fmt::Display for PgLsn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:X}/{:X}", self.upper, self.lower)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadRoute {
    StandbyWaitForLsn,
    PrimaryFailoverFallback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CausalToken {
    pub timeline_id: u32,
    pub lsn: PgLsn,
}

impl CausalToken {
    /// Routes a read-your-writes request to the standby when timelines match,
    /// or fences back to the primary when a failover bumped `server_tli`.
    pub fn route_standby_or_primary(&self, server_tli: u32) -> ReadRoute {
        if self.timeline_id == server_tli {
            ReadRoute::StandbyWaitForLsn
        } else {
            ReadRoute::PrimaryFailoverFallback
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionContext {
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub principal_id: PrincipalId,
    pub idempotency_key: IdempotencyKey,
    pub request_sha256: [u8; 32],
    pub logical_clock_ms: i64,
    pub policy_epoch: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PreconditionProof {
    pub aggregate_key: AggregateKey,
    pub expected_ledger_seq: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxIntent {
    pub aggregate_key: AggregateKey,
    pub intent_type: IntentType,
    pub ordering: OutboxOrdering,
    pub payload_json: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionOutput<F> {
    pub facts: Vec<F>,
    pub intents: Vec<OutboxIntent>,
    pub proofs: Vec<PreconditionProof>,
}

impl<F> DecisionOutput<F> {
    /// Constructs a `DecisionOutput` with `proofs` canonically sorted by `aggregate_key`
    /// so multi-aggregate `FOR UPDATE` locking cannot deadlock (`0504` §4.2).
    pub fn new(
        facts: Vec<F>,
        intents: Vec<OutboxIntent>,
        mut proofs: Vec<PreconditionProof>,
    ) -> Self {
        proofs.sort();
        Self {
            facts,
            intents,
            proofs,
        }
    }
}

pub trait PureDecide {
    type Slice;
    type Command;
    type Fact;
    type Error;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error>;
}

/// Typed validation errors shared across PG 19 domain newtypes, enums, ranges, digests, and JSONB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DomainValidationError {
    EmptyValue,
    LengthOutOfBounds {
        min: usize,
        max: usize,
        actual: usize,
    },
    PatternMismatch {
        pattern: &'static str,
    },
    IntOutOfRange {
        min: i64,
        max: i64,
        actual: i64,
    },
    InvalidRangeBounds,
    InvalidDigestHex,
    NonObjectJson,
    NullJsonValue,
    JsonSizeExceeded {
        max_bytes: usize,
        actual_bytes: usize,
    },
    JsonDepthExceeded {
        max_depth: usize,
    },
    UnknownEnumLabel {
        type_name: &'static str,
        label: String,
    },
}

impl fmt::Display for DomainValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyValue => write!(f, "value must not be empty"),
            Self::LengthOutOfBounds { min, max, actual } => {
                write!(
                    f,
                    "value length {actual} is outside allowed bounds [{min}, {max}]"
                )
            }
            Self::PatternMismatch { pattern } => {
                write!(f, "value does not match required ASCII pattern `{pattern}`")
            }
            Self::IntOutOfRange { min, max, actual } => {
                write!(
                    f,
                    "integer value {actual} is outside allowed bounds [{min}, {max}]"
                )
            }
            Self::InvalidRangeBounds => {
                write!(
                    f,
                    "tstzrange bounds must be finite half-open [start, end) with start < end"
                )
            }
            Self::InvalidDigestHex => {
                write!(f, "SHA-256 digest must be exactly 64 ASCII hex characters")
            }
            Self::NonObjectJson => write!(f, "JSONB payload root must be a JSON object"),
            Self::NullJsonValue => write!(f, "JSONB payload must not contain null values"),
            Self::JsonSizeExceeded {
                max_bytes,
                actual_bytes,
            } => write!(
                f,
                "JSONB payload size {actual_bytes} bytes exceeds limit of {max_bytes} bytes"
            ),
            Self::JsonDepthExceeded { max_depth } => {
                write!(
                    f,
                    "JSONB payload nesting depth exceeds limit of {max_depth}"
                )
            }
            Self::UnknownEnumLabel { type_name, label } => {
                write!(f, "unknown enum label `{label}` for `{type_name}`")
            }
        }
    }
}

impl std::error::Error for DomainValidationError {}

/// Canonical 32-byte SHA-256 digest mapping to `runtime.sha256_bytes` (`bytea`, 36 B on disk).
/// Serializes as 64 lowercase ASCII hex characters over JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sha256Digest(pub [u8; 32]);

impl Sha256Digest {
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn from_hex(raw: &str) -> Result<Self, DomainValidationError> {
        let bytes = raw.as_bytes();
        if bytes.len() != 64 {
            return Err(DomainValidationError::InvalidDigestHex);
        }
        let mut out = [0u8; 32];
        for (i, &[hi_b, lo_b]) in bytes.as_chunks::<2>().0.iter().enumerate() {
            let hi = decode_hex_nibble(hi_b).ok_or(DomainValidationError::InvalidDigestHex)?;
            let lo = decode_hex_nibble(lo_b).ok_or(DomainValidationError::InvalidDigestHex)?;
            out[i] = (hi << 4) | lo;
        }
        Ok(Self(out))
    }

    pub fn to_hex(&self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for &b in &self.0 {
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
        out
    }
}

const fn decode_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

impl fmt::Display for Sha256Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl FromStr for Sha256Digest {
    type Err = DomainValidationError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_hex(s)
    }
}

impl From<[u8; 32]> for Sha256Digest {
    fn from(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl From<Sha256Digest> for [u8; 32] {
    fn from(digest: Sha256Digest) -> Self {
        digest.0
    }
}

impl Serialize for Sha256Digest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Sha256Digest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::from_hex(&raw).map_err(serde::de::Error::custom)
    }
}

/// Finite, non-empty, canonical half-open `[start, end)` UTC timestamp range
/// matching `runtime.bounded_tstzrange` with microsecond precision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PgTstzRange {
    start: OffsetDateTime,
    end: OffsetDateTime,
}

fn truncate_to_utc_micros(dt: OffsetDateTime) -> OffsetDateTime {
    let utc = dt.to_offset(UtcOffset::UTC);
    let micros_nanos = (utc.nanosecond() / 1_000) * 1_000;
    utc.replace_nanosecond(micros_nanos)
        .expect("truncated microsecond nanoseconds are always valid")
}

impl PgTstzRange {
    pub fn new(start: OffsetDateTime, end: OffsetDateTime) -> Result<Self, DomainValidationError> {
        let start = truncate_to_utc_micros(start);
        let end = truncate_to_utc_micros(end);
        if start >= end {
            return Err(DomainValidationError::InvalidRangeBounds);
        }
        Ok(Self { start, end })
    }

    pub const fn start(&self) -> OffsetDateTime {
        self.start
    }

    pub const fn end(&self) -> OffsetDateTime {
        self.end
    }

    pub fn from_pg_micros(start_us: i64, end_us: i64) -> Result<Self, DomainValidationError> {
        if start_us >= end_us {
            return Err(DomainValidationError::InvalidRangeBounds);
        }
        let to_dt = |us: i64| -> Result<OffsetDateTime, DomainValidationError> {
            let unix_us = i128::from(us) + PG_EPOCH_UNIX_MICROS;
            let unix_nanos = unix_us
                .checked_mul(1_000)
                .ok_or(DomainValidationError::InvalidRangeBounds)?;
            OffsetDateTime::from_unix_timestamp_nanos(unix_nanos)
                .map_err(|_| DomainValidationError::InvalidRangeBounds)
        };
        Ok(Self {
            start: to_dt(start_us)?,
            end: to_dt(end_us)?,
        })
    }

    pub fn to_pg_micros(&self) -> (i64, i64) {
        let to_us = |dt: OffsetDateTime| -> i64 {
            let unix_us = dt.unix_timestamp_nanos().div_euclid(1_000);
            (unix_us - PG_EPOCH_UNIX_MICROS) as i64
        };
        (to_us(self.start), to_us(self.end))
    }

    pub fn parse_rfc3339_bounds(start: &str, end: &str) -> Result<Self, DomainValidationError> {
        let s = parse_pg_or_rfc3339_timestamp(start)?;
        let e = parse_pg_or_rfc3339_timestamp(end)?;
        Self::new(s, e)
    }

    /// Parses canonical PostgreSQL half-open `[start,end)` literal (with optional quoted RFC 3339 or PG text bounds).
    pub fn parse_pg_literal(raw: &str) -> Result<Self, DomainValidationError> {
        let trimmed = raw.trim();
        let inner = trimmed
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(')'))
            .ok_or(DomainValidationError::InvalidRangeBounds)?;
        let (raw_start, raw_end) = inner
            .split_once(',')
            .ok_or(DomainValidationError::InvalidRangeBounds)?;
        fn unquote(part: &str) -> &str {
            let p = part.trim();
            p.strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(p)
        }
        Self::parse_rfc3339_bounds(unquote(raw_start), unquote(raw_end))
    }
}

fn parse_pg_or_rfc3339_timestamp(raw: &str) -> Result<OffsetDateTime, DomainValidationError> {
    let trimmed = raw.trim();
    if let Ok(dt) = OffsetDateTime::parse(trimmed, &Rfc3339) {
        return Ok(dt);
    }
    // Normalize PostgreSQL text timestamps such as "2026-06-01 00:00:00+00" -> "2026-06-01T00:00:00+00:00".
    let mut normalized = trimmed.replacen(' ', "T", 1);
    let bytes = normalized.as_bytes();
    if bytes.len() >= 3
        && (bytes[bytes.len() - 3] == b'+' || bytes[bytes.len() - 3] == b'-')
        && bytes[bytes.len() - 2].is_ascii_digit()
        && bytes[bytes.len() - 1].is_ascii_digit()
    {
        normalized.push_str(":00");
    }
    OffsetDateTime::parse(&normalized, &Rfc3339)
        .map_err(|_| DomainValidationError::InvalidRangeBounds)
}

#[derive(Serialize, Deserialize)]
struct PgTstzRangeSerde {
    start: String,
    end: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PgTstzRangeInput {
    Object(PgTstzRangeSerde),
    Literal(String),
}

impl Serialize for PgTstzRange {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let start = self
            .start
            .format(&Rfc3339)
            .map_err(serde::ser::Error::custom)?;
        let end = self
            .end
            .format(&Rfc3339)
            .map_err(serde::ser::Error::custom)?;
        PgTstzRangeSerde { start, end }.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for PgTstzRange {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match PgTstzRangeInput::deserialize(deserializer)? {
            PgTstzRangeInput::Object(raw) => {
                Self::parse_rfc3339_bounds(&raw.start, &raw.end).map_err(serde::de::Error::custom)
            }
            PgTstzRangeInput::Literal(raw) => {
                Self::parse_pg_literal(&raw).map_err(serde::de::Error::custom)
            }
        }
    }
}

/// Immutable Contract-Seam Composite returned by generated `Commit` routines
/// (`runtime.command_receipt_v1` / `runtime.strict_command_receipt_v1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandReceiptV1 {
    pub public_id: Uuid,
    pub ledger_seq: i64,
    pub replayed: bool,
    pub detail: Value,
}

/// Driver-free trait implemented by Forma-generated PostgreSQL enum Rust ADTs.
pub trait PgEnumLabel: Sized {
    const TYPE_SCHEMA: &'static str;
    const TYPE_NAME: &'static str;

    fn as_pg_label(&self) -> &'static str;
    fn from_pg_label(raw: &str) -> Result<Self, DomainValidationError>;
}

/// Driver-free trait implemented by Forma-generated PostgreSQL domain Rust newtypes.
pub trait PgDomainValue: Sized {
    const TYPE_SCHEMA: &'static str;
    const TYPE_NAME: &'static str;
    type Base;

    fn as_base(&self) -> &Self::Base;
    fn try_from_base(raw: Self::Base) -> Result<Self, DomainValidationError>;
}

/// Validates a JSONB payload at gateway ingress before sending to `runtime.no_null_jsonb_object`:
/// - root must be a JSON object (`NonObjectJson`)
/// - zero `Value::Null` at any depth (`NullJsonValue`)
/// - 0-indexed nesting depth `<= 8` matching PG `NOT jsonb_path_exists(VALUE, '$.**{9}')` (`JsonDepthExceeded`)
/// - compact UTF-8 size `<= 49152` bytes (`48 KiB`, `JsonSizeExceeded`)
pub fn validate_jsonb_payload(v: &Value) -> Result<(), DomainValidationError> {
    if !v.is_object() {
        return Err(DomainValidationError::NonObjectJson);
    }
    validate_jsonb_node(v, 0)?;
    let compact = serde_json::to_vec(v).map_err(|_| DomainValidationError::NonObjectJson)?;
    if compact.len() > MAX_JSONB_COMPACT_BYTES {
        return Err(DomainValidationError::JsonSizeExceeded {
            max_bytes: MAX_JSONB_COMPACT_BYTES,
            actual_bytes: compact.len(),
        });
    }
    Ok(())
}

fn validate_jsonb_node(v: &Value, depth: usize) -> Result<(), DomainValidationError> {
    if depth > MAX_JSONB_DEPTH {
        return Err(DomainValidationError::JsonDepthExceeded {
            max_depth: MAX_JSONB_DEPTH,
        });
    }
    match v {
        Value::Null => Err(DomainValidationError::NullJsonValue),
        Value::Object(map) => {
            for child in map.values() {
                validate_jsonb_node(child, depth + 1)?;
            }
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                validate_jsonb_node(item, depth + 1)?;
            }
            Ok(())
        }
        Value::Bool(_) | Value::Number(_) | Value::String(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sha256_digest_hex_and_serde_roundtrip() {
        let upper = "0123456789ABCDEF0123456789abcdef0123456789ABCDEF0123456789abcdef";
        let lower = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let digest = Sha256Digest::from_hex(upper).expect("valid 64-char hex");
        assert_eq!(digest.to_hex(), lower);
        assert_eq!(digest.to_string(), lower);
        assert_eq!(Sha256Digest::from_str(lower).unwrap(), digest);

        let serialized = serde_json::to_string(&digest).unwrap();
        assert_eq!(serialized, format!("\"{lower}\""));
        let decoded: Sha256Digest = serde_json::from_str(&serialized).unwrap();
        assert_eq!(decoded, digest);

        assert_eq!(
            Sha256Digest::from_hex("abcd"),
            Err(DomainValidationError::InvalidDigestHex)
        );
        assert_eq!(
            Sha256Digest::from_hex(&"g".repeat(64)),
            Err(DomainValidationError::InvalidDigestHex)
        );
    }

    #[test]
    fn pg_tstz_range_truncates_micros_enforces_bounds_and_roundtrips() {
        let start = OffsetDateTime::parse("2026-01-01T00:00:00.123456789Z", &Rfc3339).unwrap();
        let end = OffsetDateTime::parse("2026-01-01T01:00:00.654321987Z", &Rfc3339).unwrap();
        let range = PgTstzRange::new(start, end).expect("valid range");
        assert_eq!(range.start().nanosecond(), 123_456_000);
        assert_eq!(range.end().nanosecond(), 654_321_000);

        let (s_us, e_us) = range.to_pg_micros();
        let roundtrip = PgTstzRange::from_pg_micros(s_us, e_us).expect("from pg micros");
        assert_eq!(roundtrip, range);

        // Sub-microsecond difference that truncates to equal bounds must be rejected.
        let near_end = OffsetDateTime::parse("2026-01-01T00:00:00.123456999Z", &Rfc3339).unwrap();
        assert_eq!(
            PgTstzRange::new(start, near_end),
            Err(DomainValidationError::InvalidRangeBounds)
        );
        assert_eq!(
            PgTstzRange::new(end, start),
            Err(DomainValidationError::InvalidRangeBounds)
        );

        let json = serde_json::to_value(range).unwrap();
        assert_eq!(
            json,
            json!({
                "start": "2026-01-01T00:00:00.123456Z",
                "end": "2026-01-01T01:00:00.654321Z"
            })
        );
        let decoded: PgTstzRange = serde_json::from_value(json).unwrap();
        assert_eq!(decoded, range);

        let parsed = PgTstzRange::parse_pg_literal(
            "[\"2026-01-01T00:00:00.123456Z\",\"2026-01-01T01:00:00.654321Z\")",
        )
        .expect("parse pg literal");
        assert_eq!(parsed, range);
        assert_eq!(
            PgTstzRange::parse_pg_literal(
                "(\"2026-01-01T00:00:00Z\",\"2026-01-01T01:00:00Z\"]"
            ),
            Err(DomainValidationError::InvalidRangeBounds)
        );
    }

    #[test]
    fn validate_jsonb_payload_enforces_object_null_depth_and_size() {
        assert_eq!(
            validate_jsonb_payload(&json!([1, 2, 3])),
            Err(DomainValidationError::NonObjectJson)
        );
        assert_eq!(
            validate_jsonb_payload(&json!("hello")),
            Err(DomainValidationError::NonObjectJson)
        );
        assert_eq!(
            validate_jsonb_payload(&json!({"a": null})),
            Err(DomainValidationError::NullJsonValue)
        );
        assert_eq!(
            validate_jsonb_payload(&json!({"a": [1, null]})),
            Err(DomainValidationError::NullJsonValue)
        );

        // Depth 8 (root level 0 -> 8 nested keys -> leaf at level 8) passes.
        let mut depth8 = json!(1);
        for _ in 0..8 {
            depth8 = json!({ "k": depth8 });
        }
        assert!(validate_jsonb_payload(&depth8).is_ok());

        // Depth 9 (leaf at level 9) fails matching PG `$.**{9}`.
        let depth9 = json!({ "k": depth8 });
        assert_eq!(
            validate_jsonb_payload(&depth9),
            Err(DomainValidationError::JsonDepthExceeded {
                max_depth: MAX_JSONB_DEPTH
            })
        );

        // Exact 49,152-byte compact JSON object passes; 49,153-byte fails.
        let overhead = "{\"s\":\"\"}".len();
        let exact = json!({ "s": "a".repeat(MAX_JSONB_COMPACT_BYTES - overhead) });
        assert_eq!(serde_json::to_vec(&exact).unwrap().len(), MAX_JSONB_COMPACT_BYTES);
        assert!(validate_jsonb_payload(&exact).is_ok());

        let over = json!({ "s": "a".repeat(MAX_JSONB_COMPACT_BYTES - overhead + 1) });
        assert_eq!(
            validate_jsonb_payload(&over),
            Err(DomainValidationError::JsonSizeExceeded {
                max_bytes: MAX_JSONB_COMPACT_BYTES,
                actual_bytes: MAX_JSONB_COMPACT_BYTES + 1,
            })
        );
    }
}
