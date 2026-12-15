#![forbid(unsafe_code)]

pub mod generated;

use generated::{
    BeadFact, BeadSlice, CreateBeadCommand, LinkBeadsCommand, ScheduleWarpCommand,
    TransitionBeadCommand,
};
use pgaaf_core_axioms::{
    AggregateKey, AppInstanceId, DecisionContext, DecisionOutput, IntentType, OutboxIntent,
    OutboxOrdering, PreconditionProof, PureDecide, TenantId, Uuid,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const ALLOWED_BEAD_STATES: &[&str] = &["open", "active", "done", "archived"];
pub const ALLOWED_RELATION_KINDS: &[&str] = &["depends_on", "blocks", "refines", "relates_to"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum B3zlError {
    EmptyLabel,
    LabelTooLong,
    InvalidState(String),
    PreconditionMismatch { expected: i64, actual: i64 },
    SelfLink { bead_id: Uuid },
    InvalidRelation(String),
    EmptyScheduledDuring,
    EmptyStrand,
}

/// Creation decision slice carrying caller-supplied proofs (if any) and target public ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateBeadSlice {
    pub proposed_public_id: Uuid,
    pub proofs: Vec<PreconditionProof>,
}

pub struct CreateBead;

impl PureDecide for CreateBead {
    type Slice = CreateBeadSlice;
    type Command = CreateBeadCommand;
    type Fact = BeadFact;
    type Error = B3zlError;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error> {
        let label = cmd.label.trim();
        if label.is_empty() {
            return Err(B3zlError::EmptyLabel);
        }
        if label.chars().count() > 160 {
            return Err(B3zlError::LabelTooLong);
        }
        let owner = cmd.owner.trim();

        let aggregate_key = AggregateKey(format!("b3zl.bead:{}", slice.proposed_public_id));
        let fact = BeadFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            entity_public_id: slice.proposed_public_id,
            ledger_seq: 1,
            event_type: "bead.created".to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
            payload_json: json!({
                "label": label,
                "state": "open",
                "owner": owner,
                "actor": ctx.principal_id.0,
            }),
        };

        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("b3zl.bead.created".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "bead_id": slice.proposed_public_id,
                "label": label,
                "owner": owner,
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

pub struct TransitionBead;

impl PureDecide for TransitionBead {
    type Slice = BeadSlice;
    type Command = TransitionBeadCommand;
    type Fact = BeadFact;
    type Error = B3zlError;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error> {
        let state = cmd.state.trim();
        if !ALLOWED_BEAD_STATES.contains(&state) {
            return Err(B3zlError::InvalidState(cmd.state));
        }
        if slice.ledger_seq != cmd.expected_ledger_seq {
            return Err(B3zlError::PreconditionMismatch {
                expected: cmd.expected_ledger_seq,
                actual: slice.ledger_seq,
            });
        }
        let owner = cmd.owner.trim();

        let next_seq = slice.ledger_seq + 1;
        let aggregate_key = AggregateKey(format!("b3zl.bead:{}", cmd.bead_id));
        let proof = PreconditionProof {
            aggregate_key: aggregate_key.clone(),
            expected_ledger_seq: cmd.expected_ledger_seq,
        };

        let fact = BeadFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            entity_public_id: cmd.bead_id,
            ledger_seq: next_seq,
            event_type: "bead.transitioned".to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
            payload_json: json!({
                "state": state,
                "owner": owner,
                "actor": ctx.principal_id.0,
            }),
        };

        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("b3zl.bead.transitioned".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "bead_id": cmd.bead_id,
                "state": state,
                "owner": owner,
                "ledger_seq": next_seq,
                "actor": ctx.principal_id.0,
                "logical_clock_ms": ctx.logical_clock_ms,
            }),
        };

        Ok(DecisionOutput::new(vec![fact], vec![intent], vec![proof]))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LatticeLinkFact {
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub link_public_id: Uuid,
    pub source_bead_id: Uuid,
    pub target_bead_id: Uuid,
    pub relation: String,
    pub logical_clock_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkBeadsSlice {
    pub proposed_public_id: Uuid,
    pub proofs: Vec<PreconditionProof>,
}

pub struct LinkBeads;

impl PureDecide for LinkBeads {
    type Slice = LinkBeadsSlice;
    type Command = LinkBeadsCommand;
    type Fact = LatticeLinkFact;
    type Error = B3zlError;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error> {
        if cmd.source_bead_id == cmd.target_bead_id {
            return Err(B3zlError::SelfLink {
                bead_id: cmd.source_bead_id,
            });
        }
        let relation = cmd.relation.trim();
        if !ALLOWED_RELATION_KINDS.contains(&relation) {
            return Err(B3zlError::InvalidRelation(cmd.relation));
        }

        let aggregate_key = AggregateKey(format!("b3zl.lattice_link:{}", slice.proposed_public_id));
        let fact = LatticeLinkFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            link_public_id: slice.proposed_public_id,
            source_bead_id: cmd.source_bead_id,
            target_bead_id: cmd.target_bead_id,
            relation: relation.to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
        };

        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("b3zl.beads.linked".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "link_id": slice.proposed_public_id,
                "source_bead_id": cmd.source_bead_id,
                "target_bead_id": cmd.target_bead_id,
                "relation": relation,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarpWindowFact {
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub warp_window_public_id: Uuid,
    pub bead_id: Uuid,
    pub scheduled_during: String,
    pub strand: String,
    pub logical_clock_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleWarpSlice {
    pub proposed_public_id: Uuid,
    pub proofs: Vec<PreconditionProof>,
}

pub struct ScheduleWarp;

impl PureDecide for ScheduleWarp {
    type Slice = ScheduleWarpSlice;
    type Command = ScheduleWarpCommand;
    type Fact = WarpWindowFact;
    type Error = B3zlError;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error> {
        let scheduled_during = cmd.scheduled_during.trim();
        if scheduled_during.is_empty() {
            return Err(B3zlError::EmptyScheduledDuring);
        }
        let strand = cmd.strand.trim();
        if strand.is_empty() {
            return Err(B3zlError::EmptyStrand);
        }

        let aggregate_key = AggregateKey(format!("b3zl.warp_window:{}", cmd.bead_id));
        let fact = WarpWindowFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            warp_window_public_id: slice.proposed_public_id,
            bead_id: cmd.bead_id,
            scheduled_during: scheduled_during.to_string(),
            strand: strand.to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
        };

        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("b3zl.warp.scheduled".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "warp_window_id": slice.proposed_public_id,
                "bead_id": cmd.bead_id,
                "scheduled_during": scheduled_during,
                "strand": strand,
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
    use pgaaf_core_axioms::{IdempotencyKey, PrincipalId};

    fn sample_ctx() -> DecisionContext {
        DecisionContext {
            tenant_id: TenantId(Uuid::from_u128(1)),
            app_instance_id: AppInstanceId(Uuid::from_u128(2)),
            principal_id: PrincipalId(Uuid::from_u128(3)),
            idempotency_key: IdempotencyKey("b3zl-k-1".into()),
            request_sha256: [0u8; 32],
            logical_clock_ms: 1_700_000_000_000,
            policy_epoch: 1,
        }
    }

    fn sample_bead_slice(bead_id: Uuid, ledger_seq: i64) -> BeadSlice {
        BeadSlice {
            tenant_id: TenantId(Uuid::from_u128(1)),
            app_instance_id: AppInstanceId(Uuid::from_u128(2)),
            internal_id: 42,
            public_id: bead_id,
            label: "Initial bead".into(),
            state: "open".into(),
            owner: "alice".into(),
            ledger_seq,
            created_by: PrincipalId(Uuid::from_u128(3)),
        }
    }

    #[test]
    fn create_bead_validates_label_and_emits_fact_and_intent() {
        let slice = CreateBeadSlice {
            proposed_public_id: Uuid::from_u128(10),
            proofs: vec![],
        };

        let empty_err = CreateBead::decide(
            &slice,
            CreateBeadCommand {
                label: "   ".into(),
                owner: "alice".into(),
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(empty_err, B3zlError::EmptyLabel);

        let long_err = CreateBead::decide(
            &slice,
            CreateBeadCommand {
                label: "a".repeat(161),
                owner: "alice".into(),
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(long_err, B3zlError::LabelTooLong);

        let out = CreateBead::decide(
            &slice,
            CreateBeadCommand {
                label: "  Build lattice indexer  ".into(),
                owner: "  alice ".into(),
            },
            &sample_ctx(),
        )
        .expect("valid create_bead");
        assert_eq!(out.facts.len(), 1);
        assert_eq!(out.facts[0].ledger_seq, 1);
        assert_eq!(out.facts[0].event_type, "bead.created");
        assert_eq!(out.facts[0].payload_json["label"], "Build lattice indexer");
        assert_eq!(out.facts[0].payload_json["owner"], "alice");
        assert_eq!(out.intents.len(), 1);
        assert_eq!(out.intents[0].intent_type.0, "b3zl.bead.created");
    }

    #[test]
    fn transition_bead_validates_state_and_ledger_seq() {
        let bead_id = Uuid::from_u128(11);
        let slice = sample_bead_slice(bead_id, 2);

        let bad_state = TransitionBead::decide(
            &slice,
            TransitionBeadCommand {
                bead_id,
                state: "blocked".into(),
                owner: "bob".into(),
                expected_ledger_seq: 2,
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(bad_state, B3zlError::InvalidState("blocked".into()));

        let seq_err = TransitionBead::decide(
            &slice,
            TransitionBeadCommand {
                bead_id,
                state: "active".into(),
                owner: "bob".into(),
                expected_ledger_seq: 1,
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(
            seq_err,
            B3zlError::PreconditionMismatch {
                expected: 1,
                actual: 2
            }
        );

        for allowed in ALLOWED_BEAD_STATES {
            let out = TransitionBead::decide(
                &slice,
                TransitionBeadCommand {
                    bead_id,
                    state: (*allowed).into(),
                    owner: "bob".into(),
                    expected_ledger_seq: 2,
                },
                &sample_ctx(),
            )
            .expect("allowed transition");
            assert_eq!(out.facts[0].ledger_seq, 3);
            assert_eq!(out.facts[0].event_type, "bead.transitioned");
            assert_eq!(out.facts[0].payload_json["state"], *allowed);
            assert_eq!(out.intents[0].intent_type.0, "b3zl.bead.transitioned");
            assert_eq!(out.proofs.len(), 1);
            assert_eq!(out.proofs[0].expected_ledger_seq, 2);
        }
    }

    #[test]
    fn link_beads_rejects_self_link_and_invalid_relation() {
        let slice = LinkBeadsSlice {
            proposed_public_id: Uuid::from_u128(20),
            proofs: vec![],
        };
        let a = Uuid::from_u128(21);
        let b = Uuid::from_u128(22);

        let self_err = LinkBeads::decide(
            &slice,
            LinkBeadsCommand {
                source_bead_id: a,
                target_bead_id: a,
                relation: "depends_on".into(),
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(self_err, B3zlError::SelfLink { bead_id: a });

        let rel_err = LinkBeads::decide(
            &slice,
            LinkBeadsCommand {
                source_bead_id: a,
                target_bead_id: b,
                relation: "duplicates".into(),
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(rel_err, B3zlError::InvalidRelation("duplicates".into()));

        for rel in ALLOWED_RELATION_KINDS {
            let out = LinkBeads::decide(
                &slice,
                LinkBeadsCommand {
                    source_bead_id: a,
                    target_bead_id: b,
                    relation: (*rel).into(),
                },
                &sample_ctx(),
            )
            .expect("valid link");
            assert_eq!(out.facts.len(), 1);
            assert_eq!(out.facts[0].source_bead_id, a);
            assert_eq!(out.facts[0].target_bead_id, b);
            assert_eq!(out.facts[0].relation, *rel);
            assert_eq!(out.intents[0].intent_type.0, "b3zl.beads.linked");
        }
    }

    #[test]
    fn schedule_warp_validates_range_and_strand() {
        let slice = ScheduleWarpSlice {
            proposed_public_id: Uuid::from_u128(30),
            proofs: vec![],
        };
        let bead_id = Uuid::from_u128(31);

        let range_err = ScheduleWarp::decide(
            &slice,
            ScheduleWarpCommand {
                bead_id,
                scheduled_during: "   ".into(),
                strand: "primary".into(),
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(range_err, B3zlError::EmptyScheduledDuring);

        let strand_err = ScheduleWarp::decide(
            &slice,
            ScheduleWarpCommand {
                bead_id,
                scheduled_during: "[2026-07-01 09:00:00+00,2026-07-01 11:00:00+00)".into(),
                strand: "".into(),
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(strand_err, B3zlError::EmptyStrand);

        let out = ScheduleWarp::decide(
            &slice,
            ScheduleWarpCommand {
                bead_id,
                scheduled_during: " [2026-07-01 09:00:00+00,2026-07-01 11:00:00+00) ".into(),
                strand: " primary ".into(),
            },
            &sample_ctx(),
        )
        .expect("valid schedule_warp");
        assert_eq!(out.facts.len(), 1);
        assert_eq!(out.facts[0].bead_id, bead_id);
        assert_eq!(
            out.facts[0].scheduled_during,
            "[2026-07-01 09:00:00+00,2026-07-01 11:00:00+00)"
        );
        assert_eq!(out.facts[0].strand, "primary");
        assert_eq!(out.intents[0].intent_type.0, "b3zl.warp.scheduled");
    }
}
