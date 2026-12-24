#![forbid(unsafe_code)]

pub mod generated;

use generated::{
    BeadFact, BeadSlice, ClearBeadOwnerCommand, CreateBeadCommand, LinkBeadsCommand, RelationKind,
    ScheduleWarpCommand, ScheduleWarpLinkCommand, TransitionBeadCommand, WarpStrand,
};
use pgaaf_core_axioms::{
    AggregateKey, AppInstanceId, DecisionContext, DecisionOutput, IntentType, OutboxIntent,
    OutboxOrdering, PgDomainValue, PgEnumLabel, PgTstzRange, PreconditionProof, PureDecide,
    TenantId, Uuid,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum B3zlError {
    PreconditionMismatch {
        expected: i64,
        actual: i64,
    },
    SelfLink {
        bead_id: Uuid,
    },
    DuplicateLink {
        source_bead_id: Uuid,
        target_bead_id: Uuid,
        relation: RelationKind,
    },
    CycleDetected {
        source_bead_id: Uuid,
        target_bead_id: Uuid,
        relation: RelationKind,
    },
}

impl fmt::Display for B3zlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PreconditionMismatch { expected, actual } => {
                write!(
                    f,
                    "precondition mismatch: expected ledger_seq {expected}, actual {actual}"
                )
            }
            Self::SelfLink { bead_id } => write!(f, "self-link rejected for bead {bead_id}"),
            Self::DuplicateLink {
                source_bead_id,
                target_bead_id,
                relation,
            } => write!(
                f,
                "duplicate link {source_bead_id} -> {target_bead_id} ({})",
                relation.as_pg_label()
            ),
            Self::CycleDetected {
                source_bead_id,
                target_bead_id,
                relation,
            } => write!(
                f,
                "cycle detected adding {source_bead_id} -> {target_bead_id} ({})",
                relation.as_pg_label()
            ),
        }
    }
}

impl std::error::Error for B3zlError {}

fn is_acyclic_relation(rel: RelationKind) -> bool {
    matches!(
        rel,
        RelationKind::DependsOn | RelationKind::Blocks | RelationKind::Refines
    )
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
        let label = cmd.label.as_base().as_str();
        let owner = cmd.owner.as_base().as_str();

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
        if slice.ledger_seq != cmd.expected_ledger_seq {
            return Err(B3zlError::PreconditionMismatch {
                expected: cmd.expected_ledger_seq,
                actual: slice.ledger_seq,
            });
        }

        let state = cmd.state.as_pg_label();
        let owner = cmd.owner.as_base().as_str();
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

pub struct ClearBeadOwner;

impl PureDecide for ClearBeadOwner {
    type Slice = BeadSlice;
    type Command = ClearBeadOwnerCommand;
    type Fact = BeadFact;
    type Error = B3zlError;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error> {
        if slice.ledger_seq != cmd.expected_ledger_seq {
            return Err(B3zlError::PreconditionMismatch {
                expected: cmd.expected_ledger_seq,
                actual: slice.ledger_seq,
            });
        }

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
            event_type: "bead.clear_bead_owner".to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
            payload_json: json!({
                "actor": ctx.principal_id.0,
            }),
        };

        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("b3zl.bead.owner_cleared".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "bead_id": cmd.bead_id,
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
    pub relation: RelationKind,
    pub logical_clock_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkBeadsSlice {
    pub proposed_public_id: Uuid,
    pub existing_edges: Vec<(Uuid, Uuid, RelationKind)>,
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

        if slice
            .existing_edges
            .iter()
            .any(|&(s, t, r)| s == cmd.source_bead_id && t == cmd.target_bead_id && r == cmd.relation)
        {
            return Err(B3zlError::DuplicateLink {
                source_bead_id: cmd.source_bead_id,
                target_bead_id: cmd.target_bead_id,
                relation: cmd.relation,
            });
        }

        if is_acyclic_relation(cmd.relation) {
            let mut outgoing: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
            for &(src, dst, rel) in &slice.existing_edges {
                if is_acyclic_relation(rel) {
                    outgoing.entry(src).or_default().push(dst);
                }
            }
            let mut visited = BTreeSet::new();
            let mut queue = VecDeque::new();
            visited.insert(cmd.target_bead_id);
            queue.push_back(cmd.target_bead_id);
            while let Some(curr) = queue.pop_front() {
                if let Some(neighbors) = outgoing.get(&curr) {
                    for &dst in neighbors {
                        if dst == cmd.source_bead_id {
                            return Err(B3zlError::CycleDetected {
                                source_bead_id: cmd.source_bead_id,
                                target_bead_id: cmd.target_bead_id,
                                relation: cmd.relation,
                            });
                        }
                        if visited.insert(dst) {
                            queue.push_back(dst);
                        }
                    }
                }
            }
        }

        let aggregate_key = AggregateKey(format!("b3zl.lattice_link:{}", slice.proposed_public_id));
        let fact = LatticeLinkFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            link_public_id: slice.proposed_public_id,
            source_bead_id: cmd.source_bead_id,
            target_bead_id: cmd.target_bead_id,
            relation: cmd.relation,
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
                "relation": cmd.relation.as_pg_label(),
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
    pub scheduled_during: PgTstzRange,
    pub strand: WarpStrand,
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
        let aggregate_key = AggregateKey(format!("b3zl.warp_window:{}", cmd.bead_id));
        let fact = WarpWindowFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            warp_window_public_id: slice.proposed_public_id,
            bead_id: cmd.bead_id,
            scheduled_during: cmd.scheduled_during,
            strand: cmd.strand,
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
                "scheduled_during": cmd.scheduled_during,
                "strand": cmd.strand.as_pg_label(),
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
pub struct WarpLinkFact {
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub warp_link_public_id: Uuid,
    pub source_bead_id: Uuid,
    pub target_bead_id: Uuid,
    pub relation: RelationKind,
    pub valid_during: PgTstzRange,
    pub logical_clock_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleWarpLinkSlice {
    pub proposed_public_id: Uuid,
    pub proofs: Vec<PreconditionProof>,
}

/// Schedules a temporal warp link. Temporal overlap and containment are enforced in PG 19 via `WITHOUT OVERLAPS` and `FOREIGN KEY ... PERIOD`.
pub struct ScheduleWarpLink;

impl PureDecide for ScheduleWarpLink {
    type Slice = ScheduleWarpLinkSlice;
    type Command = ScheduleWarpLinkCommand;
    type Fact = WarpLinkFact;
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

        let aggregate_key = AggregateKey(format!(
            "b3zl.warp_link:{}:{}:{}",
            cmd.source_bead_id,
            cmd.target_bead_id,
            cmd.relation.as_pg_label()
        ));
        let fact = WarpLinkFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            warp_link_public_id: slice.proposed_public_id,
            source_bead_id: cmd.source_bead_id,
            target_bead_id: cmd.target_bead_id,
            relation: cmd.relation,
            valid_during: cmd.valid_during,
            logical_clock_ms: ctx.logical_clock_ms,
        };
        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("b3zl.warp_link.scheduled".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "warp_link_id": slice.proposed_public_id,
                "source_bead_id": cmd.source_bead_id,
                "target_bead_id": cmd.target_bead_id,
                "relation": cmd.relation.as_pg_label(),
                "valid_during": cmd.valid_during,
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
    use crate::generated::{BeadLabel, BeadState, OwnerName};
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
            label: BeadLabel::try_from("Initial bead".to_string()).unwrap(),
            state: BeadState::Open,
            owner: Some(OwnerName::try_from("alice".to_string()).unwrap()),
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

        assert!(BeadLabel::try_from("   ".to_string()).is_err());
        assert!(BeadLabel::try_from("a".repeat(161)).is_err());

        let out = CreateBead::decide(
            &slice,
            CreateBeadCommand {
                label: BeadLabel::try_from("Build lattice indexer".to_string()).unwrap(),
                owner: OwnerName::try_from("alice".to_string()).unwrap(),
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
    fn transition_bead_and_clear_owner_enforce_ledger_seq() {
        let bead_id = Uuid::from_u128(11);
        let slice = sample_bead_slice(bead_id, 2);

        let seq_err = TransitionBead::decide(
            &slice,
            TransitionBeadCommand {
                bead_id,
                state: BeadState::Active,
                owner: OwnerName::try_from("bob".to_string()).unwrap(),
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

        for state in [
            BeadState::Open,
            BeadState::Active,
            BeadState::Done,
            BeadState::Archived,
        ] {
            let out = TransitionBead::decide(
                &slice,
                TransitionBeadCommand {
                    bead_id,
                    state,
                    owner: OwnerName::try_from("bob".to_string()).unwrap(),
                    expected_ledger_seq: 2,
                },
                &sample_ctx(),
            )
            .expect("allowed transition");
            assert_eq!(out.facts[0].ledger_seq, 3);
            assert_eq!(out.facts[0].event_type, "bead.transitioned");
            assert_eq!(out.facts[0].payload_json["state"], state.as_pg_label());
            assert_eq!(out.intents[0].intent_type.0, "b3zl.bead.transitioned");
            assert_eq!(out.proofs.len(), 1);
            assert_eq!(out.proofs[0].expected_ledger_seq, 2);
        }

        let clear_out = ClearBeadOwner::decide(
            &slice,
            ClearBeadOwnerCommand {
                bead_id,
                expected_ledger_seq: 2,
            },
            &sample_ctx(),
        )
        .expect("valid clear_bead_owner");
        assert_eq!(clear_out.facts[0].ledger_seq, 3);
        assert_eq!(clear_out.intents[0].intent_type.0, "b3zl.bead.owner_cleared");
    }

    #[test]
    fn link_beads_rejects_self_link_and_emits_typed_relation() {
        let slice = LinkBeadsSlice {
            proposed_public_id: Uuid::from_u128(20),
            existing_edges: vec![],
            proofs: vec![],
        };
        let a = Uuid::from_u128(21);
        let b = Uuid::from_u128(22);

        let self_err = LinkBeads::decide(
            &slice,
            LinkBeadsCommand {
                source_bead_id: a,
                target_bead_id: a,
                relation: RelationKind::DependsOn,
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(self_err, B3zlError::SelfLink { bead_id: a });

        for rel in [
            RelationKind::DependsOn,
            RelationKind::Blocks,
            RelationKind::Refines,
            RelationKind::RelatesTo,
        ] {
            let out = LinkBeads::decide(
                &slice,
                LinkBeadsCommand {
                    source_bead_id: a,
                    target_bead_id: b,
                    relation: rel,
                },
                &sample_ctx(),
            )
            .expect("valid link");
            assert_eq!(out.facts.len(), 1);
            assert_eq!(out.facts[0].source_bead_id, a);
            assert_eq!(out.facts[0].target_bead_id, b);
            assert_eq!(out.facts[0].relation, rel);
            assert_eq!(out.intents[0].intent_type.0, "b3zl.beads.linked");
        }
    }

    #[test]
    fn schedule_warp_emits_typed_range_and_strand() {
        let slice = ScheduleWarpSlice {
            proposed_public_id: Uuid::from_u128(30),
            proofs: vec![],
        };
        let bead_id = Uuid::from_u128(31);
        let range = PgTstzRange::parse_pg_literal(
            "[2026-07-01 09:00:00+00,2026-07-01 11:00:00+00)",
        )
        .expect("valid range");

        let out = ScheduleWarp::decide(
            &slice,
            ScheduleWarpCommand {
                bead_id,
                scheduled_during: range,
                strand: WarpStrand::Primary,
            },
            &sample_ctx(),
        )
        .expect("valid schedule_warp");
        assert_eq!(out.facts.len(), 1);
        assert_eq!(out.facts[0].bead_id, bead_id);
        assert_eq!(out.facts[0].scheduled_during, range);
        assert_eq!(out.facts[0].strand, WarpStrand::Primary);
        assert_eq!(out.intents[0].intent_type.0, "b3zl.warp.scheduled");
    }

    #[test]
    fn link_beads_rejects_multi_hop_cycles_and_duplicates_but_allows_diamonds_and_relates_to() {
        let a = Uuid::from_u128(101);
        let b = Uuid::from_u128(102);
        let c = Uuid::from_u128(103);
        let d = Uuid::from_u128(104);

        // Existing chain: A -> B -> C
        let slice = LinkBeadsSlice {
            proposed_public_id: Uuid::from_u128(200),
            existing_edges: vec![
                (a, b, RelationKind::DependsOn),
                (b, c, RelationKind::Blocks),
            ],
            proofs: vec![],
        };

        // Closing cycle C -> A via directed DAG relation must fail
        let cycle_err = LinkBeads::decide(
            &slice,
            LinkBeadsCommand {
                source_bead_id: c,
                target_bead_id: a,
                relation: RelationKind::Refines,
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(
            cycle_err,
            B3zlError::CycleDetected {
                source_bead_id: c,
                target_bead_id: a,
                relation: RelationKind::Refines,
            }
        );

        // Exact duplicate edge must fail
        let dup_err = LinkBeads::decide(
            &slice,
            LinkBeadsCommand {
                source_bead_id: a,
                target_bead_id: b,
                relation: RelationKind::DependsOn,
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(
            dup_err,
            B3zlError::DuplicateLink {
                source_bead_id: a,
                target_bead_id: b,
                relation: RelationKind::DependsOn,
            }
        );

        // Symmetric relates_to from C -> A is allowed
        assert!(
            LinkBeads::decide(
                &slice,
                LinkBeadsCommand {
                    source_bead_id: c,
                    target_bead_id: a,
                    relation: RelationKind::RelatesTo,
                },
                &sample_ctx(),
            )
            .is_ok()
        );

        // Diamond DAG A -> D -> C is allowed
        let diamond_slice = LinkBeadsSlice {
            proposed_public_id: Uuid::from_u128(201),
            existing_edges: vec![
                (a, b, RelationKind::DependsOn),
                (b, c, RelationKind::DependsOn),
                (a, d, RelationKind::DependsOn),
            ],
            proofs: vec![],
        };
        assert!(
            LinkBeads::decide(
                &diamond_slice,
                LinkBeadsCommand {
                    source_bead_id: d,
                    target_bead_id: c,
                    relation: RelationKind::DependsOn,
                },
                &sample_ctx(),
            )
            .is_ok()
        );
    }

    #[test]
    fn schedule_warp_link_rejects_self_link_and_emits_fact() {
        let a = Uuid::from_u128(301);
        let b = Uuid::from_u128(302);
        let range = PgTstzRange::parse_pg_literal(
            "[2026-07-01 09:30:00+00,2026-07-01 10:30:00+00)",
        )
        .expect("valid range");
        let slice = ScheduleWarpLinkSlice {
            proposed_public_id: Uuid::from_u128(303),
            proofs: vec![],
        };
        assert_eq!(
            ScheduleWarpLink::decide(
                &slice,
                ScheduleWarpLinkCommand {
                    source_bead_id: a,
                    target_bead_id: a,
                    relation: RelationKind::DependsOn,
                    valid_during: range,
                },
                &sample_ctx(),
            )
            .unwrap_err(),
            B3zlError::SelfLink { bead_id: a }
        );
        let out = ScheduleWarpLink::decide(
            &slice,
            ScheduleWarpLinkCommand {
                source_bead_id: a,
                target_bead_id: b,
                relation: RelationKind::DependsOn,
                valid_during: range,
            },
            &sample_ctx(),
        )
        .expect("valid schedule_warp_link");
        assert_eq!(out.facts[0].source_bead_id, a);
        assert_eq!(out.facts[0].target_bead_id, b);
        assert_eq!(out.intents[0].intent_type.0, "b3zl.warp_link.scheduled");
    }
}
