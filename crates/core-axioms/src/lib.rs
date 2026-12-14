#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TenantId(pub Uuid);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PrincipalId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct IdempotencyKey(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LsnError {
    InvalidFormat,
    InvalidHex,
}

impl fmt::Display for LsnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat => write!(f, "LSN must be formatted as <HEX>/<HEX>"),
            Self::InvalidHex => write!(f, "LSN components must be valid 32-bit uppercase/lowercase hex"),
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
        if parts.next().is_some() || hi.is_empty() || lo.is_empty() || hi.len() > 8 || lo.len() > 8 {
            return Err(LsnError::InvalidFormat);
        }
        if !hi.bytes().all(|b| b.is_ascii_hexdigit()) || !lo.bytes().all(|b| b.is_ascii_hexdigit()) {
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
    pub principal_id: PrincipalId,
    pub idempotency_key: IdempotencyKey,
    pub policy_epoch: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PreconditionProof {
    pub entity: String,
    pub key: String,
    pub expected_version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxIntent {
    pub topic: String,
    pub payload: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionOutput {
    pub command_name: String,
    pub canonical_payload: Value,
    pub proofs: Vec<PreconditionProof>,
    pub outbox_intents: Vec<OutboxIntent>,
}

pub trait PureDecide<Input, Err> {
    fn decide(ctx: &DecisionContext, input: &Input) -> Result<DecisionOutput, Err>;
}
