#![forbid(unsafe_code)]

use pgaaf_core_axioms::{
    DecisionContext, DecisionOutput, OutboxIntent, PreconditionProof, PureDecide,
};
use serde_json::json;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerDeskError {
    EmptyTitle,
    TitleTooLong,
    EmptyAssignee,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateWorkItemInput {
    pub title: String,
    pub priority: i16,
    pub proofs: Vec<PreconditionProof>,
}

pub struct CreateWorkItem;

impl PureDecide<CreateWorkItemInput, LedgerDeskError> for CreateWorkItem {
    fn decide(
        ctx: &DecisionContext,
        input: &CreateWorkItemInput,
    ) -> Result<DecisionOutput, LedgerDeskError> {
        let trimmed = input.title.trim();
        if trimmed.is_empty() {
            return Err(LedgerDeskError::EmptyTitle);
        }
        if trimmed.len() > 200 {
            return Err(LedgerDeskError::TitleTooLong);
        }

        let mut proofs = input.proofs.clone();
        proofs.sort();

        Ok(DecisionOutput {
            command_name: "desk.create_work_item".to_string(),
            canonical_payload: json!({
                "tenant_id": ctx.tenant_id.0,
                "title": trimmed,
                "priority": input.priority,
            }),
            proofs,
            outbox_intents: vec![OutboxIntent {
                topic: "ledgerdesk.work_item.created".to_string(),
                payload: json!({
                    "tenant_id": ctx.tenant_id.0,
                    "title": trimmed,
                    "priority": input.priority,
                    "actor": ctx.principal_id.0,
                }),
            }],
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssignWorkItemInput {
    pub work_item_id: String,
    pub assignee: String,
    pub expected_version: i64,
}

pub struct AssignWorkItem;

impl PureDecide<AssignWorkItemInput, LedgerDeskError> for AssignWorkItem {
    fn decide(
        ctx: &DecisionContext,
        input: &AssignWorkItemInput,
    ) -> Result<DecisionOutput, LedgerDeskError> {
        let assignee = input.assignee.trim();
        if assignee.is_empty() {
            return Err(LedgerDeskError::EmptyAssignee);
        }

        let mut proofs = vec![PreconditionProof {
            entity: "desk.work_item".to_string(),
            key: input.work_item_id.clone(),
            expected_version: input.expected_version,
        }];
        proofs.sort();

        Ok(DecisionOutput {
            command_name: "desk.assign_work_item".to_string(),
            canonical_payload: json!({
                "tenant_id": ctx.tenant_id.0,
                "work_item_id": input.work_item_id,
                "assignee": assignee,
            }),
            proofs,
            outbox_intents: vec![OutboxIntent {
                topic: "ledgerdesk.work_item.assigned".to_string(),
                payload: json!({
                    "tenant_id": ctx.tenant_id.0,
                    "work_item_id": input.work_item_id,
                    "assignee": assignee,
                }),
            }],
        })
    }
}
