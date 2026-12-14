#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

pub use uuid::Uuid;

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
