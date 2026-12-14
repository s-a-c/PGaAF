#![forbid(unsafe_code)]

pub mod generated;

use generated::{AssignWorkItemCommand, CreateWorkItemCommand, WorkItemFact, WorkItemSlice};
use pgaaf_core_axioms::{
    AggregateKey, DecisionContext, DecisionOutput, IntentType, OutboxIntent, OutboxOrdering,
    PreconditionProof, PureDecide, Uuid,
};
use serde_json::json;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerDeskError {
    EmptyTitle,
    TitleTooLong,
    InvalidPriority,
    EmptyAssignee,
    PreconditionMismatch { expected: i64, actual: i64 },
}

/// Creation decision slice carrying caller-supplied proofs (if any) and target public ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateWorkItemSlice {
    pub proposed_public_id: Uuid,
    pub proofs: Vec<PreconditionProof>,
}

pub struct CreateWorkItem;

impl PureDecide for CreateWorkItem {
    type Slice = CreateWorkItemSlice;
    type Command = CreateWorkItemCommand;
    type Fact = WorkItemFact;
    type Error = LedgerDeskError;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error> {
        let trimmed = cmd.title.trim();
        if trimmed.is_empty() {
            return Err(LedgerDeskError::EmptyTitle);
        }
        if trimmed.chars().count() > 200 {
            return Err(LedgerDeskError::TitleTooLong);
        }
        if !(0..=4).contains(&cmd.priority) {
            return Err(LedgerDeskError::InvalidPriority);
        }

        let aggregate_key = AggregateKey(format!("desk.work_item:{}", slice.proposed_public_id));
        let fact = WorkItemFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            entity_public_id: slice.proposed_public_id,
            ledger_seq: 1,
            event_type: "work_item.created".to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
            payload_json: json!({
                "title": trimmed,
                "priority": cmd.priority,
                "actor": ctx.principal_id.0,
            }),
        };

        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("ledgerdesk.work_item.created".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "work_item_id": slice.proposed_public_id,
                "title": trimmed,
                "priority": cmd.priority,
                "actor": ctx.principal_id.0,
                "logical_clock_ms": ctx.logical_clock_ms,
            }),
        };

        Ok(DecisionOutput::new(
            vec![fact],
            vec![intent],
            slice.proofs.clone(),
        ))
    }
}

pub struct AssignWorkItem;

impl PureDecide for AssignWorkItem {
    type Slice = WorkItemSlice;
    type Command = AssignWorkItemCommand;
    type Fact = WorkItemFact;
    type Error = LedgerDeskError;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error> {
        let assignee = cmd.assignee.trim();
        if assignee.is_empty() {
            return Err(LedgerDeskError::EmptyAssignee);
        }
        if slice.ledger_seq != cmd.expected_ledger_seq {
            return Err(LedgerDeskError::PreconditionMismatch {
                expected: cmd.expected_ledger_seq,
                actual: slice.ledger_seq,
            });
        }

        let next_seq = slice.ledger_seq + 1;
        let aggregate_key = AggregateKey(format!("desk.work_item:{}", cmd.work_item_id));
        let proof = PreconditionProof {
            aggregate_key: aggregate_key.clone(),
            expected_ledger_seq: cmd.expected_ledger_seq,
        };

        let fact = WorkItemFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            entity_public_id: cmd.work_item_id,
            ledger_seq: next_seq,
            event_type: "work_item.assigned".to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
            payload_json: json!({
                "assignee": assignee,
                "actor": ctx.principal_id.0,
            }),
        };

        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("ledgerdesk.work_item.assigned".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "work_item_id": cmd.work_item_id,
                "assignee": assignee,
                "ledger_seq": next_seq,
                "logical_clock_ms": ctx.logical_clock_ms,
            }),
        };

        Ok(DecisionOutput::new(vec![fact], vec![intent], vec![proof]))
    }
}
