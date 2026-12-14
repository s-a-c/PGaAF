// PROTOTYPE — THROWAWAY (S-1006).
// Shared Wave 1 + Wave 2 wire types (zero PostgreSQL drivers, A7 compliant).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurfaceOperation {
    pub contract_id: String,
    pub primitive: String,
    pub summary: String,
    pub method: String,
    pub path: String,
    pub idempotent: bool,
    pub read_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurfaceEnvelope {
    pub schema_version: String,
    pub surface: String,
    pub policy_epoch: u64,
    pub operations: Vec<SurfaceOperation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkStatus {
    Open,
    Assigned,
    Closed,
}

impl WorkStatus {
    pub fn label(self) -> &'static str {
        match self {
            WorkStatus::Open => "open",
            WorkStatus::Assigned => "assigned",
            WorkStatus::Closed => "closed",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkItem {
    pub id: Uuid,
    pub title: String,
    pub assignee: String,
    pub status: WorkStatus,
    pub ledger_seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkItemListResponse {
    pub items: Vec<WorkItem>,
    pub observed_token: String,
    pub policy_epoch: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateWorkItemReq {
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssignWorkItemReq {
    pub work_item_id: Uuid,
    pub assignee: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandReceipt {
    pub item: WorkItem,
    pub commit_token: String,
    pub policy_epoch: u64,
    pub replayed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeltaWakeup {
    pub seq: u64,
    pub kind: String, // "work_item_changed" | "policy_epoch_revoked"
    pub causal_token: String,
    pub policy_epoch: u64,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProblemDetails {
    pub r#type: String,
    pub title: String,
    pub status: u16,
    pub detail: String,
    pub instance: String,
}
