#![forbid(unsafe_code)]

pub mod generated;

use generated::{
    AssignWorkItemCommand, CreateWorkItemCommand, ReserveSlotCommand, UnassignWorkItemCommand,
    WorkItemFact, WorkItemSlice,
};
use pgaaf_core_axioms::{
    AggregateKey, AppInstanceId, DecisionContext, DecisionOutput, IntentType, OutboxIntent,
    OutboxOrdering, PgDomainValue, PgTstzRange, PreconditionProof, PureDecide, TenantId, Uuid,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerDeskError {
    EmptyHolder,
    PreconditionMismatch { expected: i64, actual: i64 },
}

impl fmt::Display for LedgerDeskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyHolder => write!(f, "reservation holder must be non-empty"),
            Self::PreconditionMismatch { expected, actual } => {
                write!(
                    f,
                    "precondition mismatch: expected ledger_seq {expected}, actual {actual}"
                )
            }
        }
    }
}

impl std::error::Error for LedgerDeskError {}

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
        let title = cmd.title.as_base().as_str();
        let priority = *cmd.priority.as_base();

        let aggregate_key = AggregateKey(format!("desk.work_item:{}", slice.proposed_public_id));
        let fact = WorkItemFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            entity_public_id: slice.proposed_public_id,
            ledger_seq: 1,
            event_type: "work_item.created".to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
            payload_json: json!({
                "title": title,
                "priority": priority,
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
                "title": title,
                "priority": priority,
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
        if slice.ledger_seq != cmd.expected_ledger_seq {
            return Err(LedgerDeskError::PreconditionMismatch {
                expected: cmd.expected_ledger_seq,
                actual: slice.ledger_seq,
            });
        }

        let assignee = cmd.assignee.as_base().as_str();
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

pub struct UnassignWorkItem;

impl PureDecide for UnassignWorkItem {
    type Slice = WorkItemSlice;
    type Command = UnassignWorkItemCommand;
    type Fact = WorkItemFact;
    type Error = LedgerDeskError;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error> {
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
            event_type: "work_item.unassign_work_item".to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
            payload_json: json!({
                "actor": ctx.principal_id.0,
            }),
        };

        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("ledgerdesk.work_item.unassigned".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "work_item_id": cmd.work_item_id,
                "ledger_seq": next_seq,
                "logical_clock_ms": ctx.logical_clock_ms,
            }),
        };

        Ok(DecisionOutput::new(vec![fact], vec![intent], vec![proof]))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReservationFact {
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub reservation_public_id: Uuid,
    pub resource_id: Uuid,
    pub valid_during: PgTstzRange,
    pub holder: String,
    pub logical_clock_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReserveSlotSlice {
    pub proposed_public_id: Uuid,
    pub proofs: Vec<PreconditionProof>,
}

pub struct ReserveSlot;

impl PureDecide for ReserveSlot {
    type Slice = ReserveSlotSlice;
    type Command = ReserveSlotCommand;
    type Fact = ReservationFact;
    type Error = LedgerDeskError;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error> {
        let holder = cmd.holder.trim();
        if holder.is_empty() {
            return Err(LedgerDeskError::EmptyHolder);
        }

        let aggregate_key = AggregateKey(format!("desk.resource_reservation:{}", cmd.resource_id));
        let fact = ReservationFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            reservation_public_id: slice.proposed_public_id,
            resource_id: cmd.resource_id,
            valid_during: cmd.valid_during,
            holder: holder.to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
        };

        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("ledgerdesk.resource_reservation.reserved".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "reservation_id": slice.proposed_public_id,
                "resource_id": cmd.resource_id,
                "valid_during": cmd.valid_during,
                "holder": holder,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generated::{AssigneeName, WorkItemStatus, WorkPriority, WorkTitle};
    use pgaaf_core_axioms::{IdempotencyKey, PrincipalId};

    fn sample_ctx() -> DecisionContext {
        DecisionContext {
            tenant_id: TenantId(Uuid::from_u128(1)),
            app_instance_id: AppInstanceId(Uuid::from_u128(2)),
            principal_id: PrincipalId(Uuid::from_u128(3)),
            idempotency_key: IdempotencyKey("k-1".into()),
            request_sha256: [0u8; 32],
            logical_clock_ms: 1_700_000_000_000,
            policy_epoch: 1,
        }
    }

    #[test]
    fn reserve_slot_rejects_empty_holder_and_emits_fact() {
        let slice = ReserveSlotSlice {
            proposed_public_id: Uuid::from_u128(4),
            proofs: vec![],
        };
        let range = PgTstzRange::parse_pg_literal(
            "[2026-06-01 10:00:00+00,2026-06-01 12:00:00+00)",
        )
        .expect("valid range");
        let err = ReserveSlot::decide(
            &slice,
            ReserveSlotCommand {
                resource_id: Uuid::from_u128(5),
                valid_during: range,
                holder: "   ".into(),
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(err, LedgerDeskError::EmptyHolder);

        let out = ReserveSlot::decide(
            &slice,
            ReserveSlotCommand {
                resource_id: Uuid::from_u128(5),
                valid_during: range,
                holder: "alice".into(),
            },
            &sample_ctx(),
        )
        .expect("valid reserve slot");
        assert_eq!(out.facts.len(), 1);
        assert_eq!(out.intents.len(), 1);
        assert_eq!(out.facts[0].holder, "alice");
    }

    #[test]
    fn unassign_work_item_enforces_precondition_and_emits_fact() {
        let work_item_id = Uuid::from_u128(9);
        let slice = WorkItemSlice {
            tenant_id: TenantId(Uuid::from_u128(1)),
            app_instance_id: AppInstanceId(Uuid::from_u128(2)),
            internal_id: 1,
            public_id: work_item_id,
            title: WorkTitle::try_from("Ship Wave 4".to_string()).unwrap(),
            status: WorkItemStatus::Assigned,
            priority: *WorkPriority::try_from(2).unwrap().as_base(),
            assignee: Some(AssigneeName::try_from("alice".to_string()).unwrap()),
            ledger_seq: 2,
            created_by: PrincipalId(Uuid::from_u128(3)),
        };

        let out = UnassignWorkItem::decide(
            &slice,
            UnassignWorkItemCommand {
                work_item_id,
                expected_ledger_seq: 2,
            },
            &sample_ctx(),
        )
        .expect("valid unassign");
        assert_eq!(out.facts[0].ledger_seq, 3);
        assert_eq!(out.intents[0].intent_type.0, "ledgerdesk.work_item.unassigned");
    }
}
