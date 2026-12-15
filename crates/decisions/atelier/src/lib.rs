#![forbid(unsafe_code)]

pub mod generated;

use generated::{
    CreateProjectCommand, ModelProjectFact, ModelProjectSlice, PublishReleaseCommand,
    RegisterRevisionCommand, UpdateProjectStatusCommand,
};
use pgaaf_core_axioms::{
    AggregateKey, AppInstanceId, DecisionContext, DecisionOutput, IntentType, OutboxIntent,
    OutboxOrdering, PreconditionProof, PureDecide, TenantId, Uuid,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AtelierError {
    InvalidSlug,
    EmptyTitle,
    InvalidTargetSchema,
    EmptyStatus,
    InvalidIrSha256,
    EmptyVersionLabel,
    EmptyManifestToml,
    EmptyModelsToml,
    EmptyActiveDuring,
    EmptyChannel,
    PreconditionMismatch { expected: i64, actual: i64 },
}

impl fmt::Display for AtelierError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSlug => {
                write!(
                    f,
                    "project slug must be 1..=64 chars matching ^[a-z][a-z0-9_-]*$"
                )
            }
            Self::EmptyTitle => write!(f, "project title must be non-empty"),
            Self::InvalidTargetSchema => {
                write!(
                    f,
                    "target schema must be a valid lowercase snake_case SQL identifier"
                )
            }
            Self::EmptyStatus => write!(f, "project status must be non-empty"),
            Self::InvalidIrSha256 => {
                write!(f, "forma_ir_sha256 must be a 64-character lowercase hex digest")
            }
            Self::EmptyVersionLabel => write!(f, "version_label must be non-empty"),
            Self::EmptyManifestToml => write!(f, "manifest_toml must be non-empty"),
            Self::EmptyModelsToml => write!(f, "models_toml must be non-empty"),
            Self::EmptyActiveDuring => write!(f, "active_during range must be non-empty"),
            Self::EmptyChannel => write!(f, "release channel must be non-empty"),
            Self::PreconditionMismatch { expected, actual } => {
                write!(
                    f,
                    "precondition mismatch: expected ledger_seq {expected}, actual {actual}"
                )
            }
        }
    }
}

impl std::error::Error for AtelierError {}

fn is_valid_project_slug(slug: &str) -> bool {
    let len = slug.chars().count();
    if !(1..=64).contains(&len) {
        return false;
    }
    let mut bytes = slug.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

fn is_valid_sql_ident(ident: &str) -> bool {
    let mut bytes = ident.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first == b'_')
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn is_valid_sha256_hex(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Creation decision slice carrying caller-supplied proofs (if any) and target public ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateProjectSlice {
    pub proposed_public_id: Uuid,
    pub proofs: Vec<PreconditionProof>,
}

pub struct CreateProject;

impl PureDecide for CreateProject {
    type Slice = CreateProjectSlice;
    type Command = CreateProjectCommand;
    type Fact = ModelProjectFact;
    type Error = AtelierError;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error> {
        let slug = cmd.slug.trim();
        if !is_valid_project_slug(slug) {
            return Err(AtelierError::InvalidSlug);
        }
        let title = cmd.title.trim();
        if title.is_empty() {
            return Err(AtelierError::EmptyTitle);
        }
        let target_schema = cmd.target_schema.trim();
        if !is_valid_sql_ident(target_schema) {
            return Err(AtelierError::InvalidTargetSchema);
        }

        let aggregate_key =
            AggregateKey(format!("atelier.model_project:{}", slice.proposed_public_id));
        let fact = ModelProjectFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            entity_public_id: slice.proposed_public_id,
            ledger_seq: 1,
            event_type: "model_project.create_project".to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
            payload_json: json!({
                "slug": slug,
                "title": title,
                "target_schema": target_schema,
                "actor": ctx.principal_id.0,
            }),
        };

        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("atelier.project.created".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "model_project_id": slice.proposed_public_id,
                "slug": slug,
                "title": title,
                "target_schema": target_schema,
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

pub struct UpdateProjectStatus;

impl PureDecide for UpdateProjectStatus {
    type Slice = ModelProjectSlice;
    type Command = UpdateProjectStatusCommand;
    type Fact = ModelProjectFact;
    type Error = AtelierError;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error> {
        let status = cmd.status.trim();
        if status.is_empty() {
            return Err(AtelierError::EmptyStatus);
        }
        let latest_ir_sha256 = cmd.latest_ir_sha256.trim();
        if !latest_ir_sha256.is_empty() && !is_valid_sha256_hex(latest_ir_sha256) {
            return Err(AtelierError::InvalidIrSha256);
        }
        if slice.ledger_seq != cmd.expected_ledger_seq {
            return Err(AtelierError::PreconditionMismatch {
                expected: cmd.expected_ledger_seq,
                actual: slice.ledger_seq,
            });
        }

        let next_seq = slice.ledger_seq + 1;
        let aggregate_key = AggregateKey(format!("atelier.model_project:{}", cmd.model_project_id));
        let proof = PreconditionProof {
            aggregate_key: aggregate_key.clone(),
            expected_ledger_seq: cmd.expected_ledger_seq,
        };

        let fact = ModelProjectFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            entity_public_id: cmd.model_project_id,
            ledger_seq: next_seq,
            event_type: "model_project.update_project_status".to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
            payload_json: json!({
                "status": status,
                "latest_ir_sha256": latest_ir_sha256,
                "actor": ctx.principal_id.0,
            }),
        };

        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("atelier.project.updated".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "model_project_id": cmd.model_project_id,
                "status": status,
                "latest_ir_sha256": latest_ir_sha256,
                "ledger_seq": next_seq,
                "logical_clock_ms": ctx.logical_clock_ms,
            }),
        };

        Ok(DecisionOutput::new(vec![fact], vec![intent], vec![proof]))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRevisionFact {
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub revision_public_id: Uuid,
    pub project_id: Uuid,
    pub version_label: String,
    pub manifest_toml: String,
    pub models_toml: String,
    pub forma_ir_sha256: String,
    pub logical_clock_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterRevisionSlice {
    pub proposed_public_id: Uuid,
    pub proofs: Vec<PreconditionProof>,
}

pub struct RegisterRevision;

impl PureDecide for RegisterRevision {
    type Slice = RegisterRevisionSlice;
    type Command = RegisterRevisionCommand;
    type Fact = ModelRevisionFact;
    type Error = AtelierError;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error> {
        let version_label = cmd.version_label.trim();
        if version_label.is_empty() {
            return Err(AtelierError::EmptyVersionLabel);
        }
        if cmd.manifest_toml.trim().is_empty() {
            return Err(AtelierError::EmptyManifestToml);
        }
        if cmd.models_toml.trim().is_empty() {
            return Err(AtelierError::EmptyModelsToml);
        }
        let forma_ir_sha256 = cmd.forma_ir_sha256.trim();
        if !is_valid_sha256_hex(forma_ir_sha256) {
            return Err(AtelierError::InvalidIrSha256);
        }

        let aggregate_key =
            AggregateKey(format!("atelier.model_revision:{}", slice.proposed_public_id));
        let fact = ModelRevisionFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            revision_public_id: slice.proposed_public_id,
            project_id: cmd.project_id,
            version_label: version_label.to_string(),
            manifest_toml: cmd.manifest_toml,
            models_toml: cmd.models_toml,
            forma_ir_sha256: forma_ir_sha256.to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
        };

        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("atelier.revision.registered".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "model_revision_id": slice.proposed_public_id,
                "project_id": cmd.project_id,
                "version_label": version_label,
                "forma_ir_sha256": forma_ir_sha256,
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
pub struct ReleaseWindowFact {
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub release_public_id: Uuid,
    pub project_id: Uuid,
    pub revision_id: Uuid,
    pub active_during: String,
    pub channel: String,
    pub logical_clock_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishReleaseSlice {
    pub proposed_public_id: Uuid,
    pub proofs: Vec<PreconditionProof>,
}

pub struct PublishRelease;

impl PureDecide for PublishRelease {
    type Slice = PublishReleaseSlice;
    type Command = PublishReleaseCommand;
    type Fact = ReleaseWindowFact;
    type Error = AtelierError;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error> {
        let active_during = cmd.active_during.trim();
        if active_during.is_empty() {
            return Err(AtelierError::EmptyActiveDuring);
        }
        let channel = cmd.channel.trim();
        if channel.is_empty() {
            return Err(AtelierError::EmptyChannel);
        }

        let aggregate_key = AggregateKey(format!("atelier.release_window:{}", cmd.project_id));
        let fact = ReleaseWindowFact {
            tenant_id: ctx.tenant_id,
            app_instance_id: ctx.app_instance_id,
            release_public_id: slice.proposed_public_id,
            project_id: cmd.project_id,
            revision_id: cmd.revision_id,
            active_during: active_during.to_string(),
            channel: channel.to_string(),
            logical_clock_ms: ctx.logical_clock_ms,
        };

        let intent = OutboxIntent {
            aggregate_key,
            intent_type: IntentType("atelier.release.published".to_string()),
            ordering: OutboxOrdering::StrictFifo,
            payload_json: json!({
                "tenant_id": ctx.tenant_id.0,
                "app_instance_id": ctx.app_instance_id.0,
                "release_window_id": slice.proposed_public_id,
                "project_id": cmd.project_id,
                "revision_id": cmd.revision_id,
                "active_during": active_during,
                "channel": channel,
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

    const SAMPLE_SHA256: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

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
    fn create_project_validates_slug_title_and_schema() {
        let slice = CreateProjectSlice {
            proposed_public_id: Uuid::from_u128(10),
            proofs: vec![],
        };

        let bad_slug = CreateProject::decide(
            &slice,
            CreateProjectCommand {
                slug: "Bad_Slug!".into(),
                title: "B3ZL".into(),
                target_schema: "b3zl".into(),
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(bad_slug, AtelierError::InvalidSlug);

        let too_long_slug = CreateProject::decide(
            &slice,
            CreateProjectCommand {
                slug: "a".repeat(65),
                title: "B3ZL".into(),
                target_schema: "b3zl".into(),
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(too_long_slug, AtelierError::InvalidSlug);

        let empty_title = CreateProject::decide(
            &slice,
            CreateProjectCommand {
                slug: "b3zl-core".into(),
                title: "   ".into(),
                target_schema: "b3zl".into(),
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(empty_title, AtelierError::EmptyTitle);

        let bad_schema = CreateProject::decide(
            &slice,
            CreateProjectCommand {
                slug: "b3zl-core".into(),
                title: "B3ZL".into(),
                target_schema: "B3ZL-Schema".into(),
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(bad_schema, AtelierError::InvalidTargetSchema);

        let out = CreateProject::decide(
            &slice,
            CreateProjectCommand {
                slug: "b3zl-core".into(),
                title: "B3ZL Core".into(),
                target_schema: "b3zl".into(),
            },
            &sample_ctx(),
        )
        .expect("valid create_project");
        assert_eq!(out.facts.len(), 1);
        assert_eq!(out.facts[0].ledger_seq, 1);
        assert_eq!(out.facts[0].event_type, "model_project.create_project");
        assert_eq!(out.intents.len(), 1);
        assert_eq!(out.intents[0].intent_type.0, "atelier.project.created");
    }

    #[test]
    fn update_project_status_enforces_precondition_and_sha256() {
        let project_id = Uuid::from_u128(10);
        let slice = ModelProjectSlice {
            tenant_id: TenantId(Uuid::from_u128(1)),
            app_instance_id: AppInstanceId(Uuid::from_u128(2)),
            internal_id: 1,
            public_id: project_id,
            slug: "b3zl".into(),
            title: "B3ZL".into(),
            target_schema: "b3zl".into(),
            status: "draft".into(),
            latest_ir_sha256: String::new(),
            ledger_seq: 1,
            created_by: PrincipalId(Uuid::from_u128(3)),
        };

        let empty_status = UpdateProjectStatus::decide(
            &slice,
            UpdateProjectStatusCommand {
                model_project_id: project_id,
                status: "  ".into(),
                latest_ir_sha256: SAMPLE_SHA256.into(),
                expected_ledger_seq: 1,
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(empty_status, AtelierError::EmptyStatus);

        let bad_sha = UpdateProjectStatus::decide(
            &slice,
            UpdateProjectStatusCommand {
                model_project_id: project_id,
                status: "verified".into(),
                latest_ir_sha256: "not-a-sha256".into(),
                expected_ledger_seq: 1,
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(bad_sha, AtelierError::InvalidIrSha256);

        let mismatch = UpdateProjectStatus::decide(
            &slice,
            UpdateProjectStatusCommand {
                model_project_id: project_id,
                status: "verified".into(),
                latest_ir_sha256: SAMPLE_SHA256.into(),
                expected_ledger_seq: 2,
            },
            &sample_ctx(),
        )
        .unwrap_err();
        assert_eq!(
            mismatch,
            AtelierError::PreconditionMismatch {
                expected: 2,
                actual: 1
            }
        );

        let out = UpdateProjectStatus::decide(
            &slice,
            UpdateProjectStatusCommand {
                model_project_id: project_id,
                status: "verified".into(),
                latest_ir_sha256: SAMPLE_SHA256.into(),
                expected_ledger_seq: 1,
            },
            &sample_ctx(),
        )
        .expect("valid update_project_status");
        assert_eq!(out.facts.len(), 1);
        assert_eq!(out.facts[0].ledger_seq, 2);
        assert_eq!(out.proofs.len(), 1);
        assert_eq!(out.proofs[0].expected_ledger_seq, 1);
        assert_eq!(out.intents[0].intent_type.0, "atelier.project.updated");
    }

    #[test]
    fn register_revision_validates_fields_and_hex_digest() {
        let slice = RegisterRevisionSlice {
            proposed_public_id: Uuid::from_u128(20),
            proofs: vec![],
        };
        let project_id = Uuid::from_u128(10);

        assert_eq!(
            RegisterRevision::decide(
                &slice,
                RegisterRevisionCommand {
                    project_id,
                    version_label: " ".into(),
                    manifest_toml: "[package]".into(),
                    models_toml: "[entities.bead]".into(),
                    forma_ir_sha256: SAMPLE_SHA256.into(),
                },
                &sample_ctx(),
            )
            .unwrap_err(),
            AtelierError::EmptyVersionLabel
        );

        assert_eq!(
            RegisterRevision::decide(
                &slice,
                RegisterRevisionCommand {
                    project_id,
                    version_label: "v1.0.0".into(),
                    manifest_toml: "   ".into(),
                    models_toml: "[entities.bead]".into(),
                    forma_ir_sha256: SAMPLE_SHA256.into(),
                },
                &sample_ctx(),
            )
            .unwrap_err(),
            AtelierError::EmptyManifestToml
        );

        assert_eq!(
            RegisterRevision::decide(
                &slice,
                RegisterRevisionCommand {
                    project_id,
                    version_label: "v1.0.0".into(),
                    manifest_toml: "[package]".into(),
                    models_toml: "\n\t".into(),
                    forma_ir_sha256: SAMPLE_SHA256.into(),
                },
                &sample_ctx(),
            )
            .unwrap_err(),
            AtelierError::EmptyModelsToml
        );

        // Uppercase hex is rejected by the strict lowercase sha256_hex domain.
        assert_eq!(
            RegisterRevision::decide(
                &slice,
                RegisterRevisionCommand {
                    project_id,
                    version_label: "v1.0.0".into(),
                    manifest_toml: "[package]".into(),
                    models_toml: "[entities.bead]".into(),
                    forma_ir_sha256: SAMPLE_SHA256.to_ascii_uppercase(),
                },
                &sample_ctx(),
            )
            .unwrap_err(),
            AtelierError::InvalidIrSha256
        );

        // Short hex is rejected.
        assert_eq!(
            RegisterRevision::decide(
                &slice,
                RegisterRevisionCommand {
                    project_id,
                    version_label: "v1.0.0".into(),
                    manifest_toml: "[package]".into(),
                    models_toml: "[entities.bead]".into(),
                    forma_ir_sha256: "deadbeef".into(),
                },
                &sample_ctx(),
            )
            .unwrap_err(),
            AtelierError::InvalidIrSha256
        );

        let out = RegisterRevision::decide(
            &slice,
            RegisterRevisionCommand {
                project_id,
                version_label: "v1.0.0".into(),
                manifest_toml: "[package]".into(),
                models_toml: "[entities.bead]".into(),
                forma_ir_sha256: SAMPLE_SHA256.into(),
            },
            &sample_ctx(),
        )
        .expect("valid register_revision");
        assert_eq!(out.facts.len(), 1);
        assert_eq!(out.facts[0].version_label, "v1.0.0");
        assert_eq!(out.facts[0].forma_ir_sha256, SAMPLE_SHA256);
        assert_eq!(out.intents.len(), 1);
        assert_eq!(out.intents[0].intent_type.0, "atelier.revision.registered");
    }

    #[test]
    fn publish_release_validates_window_and_channel() {
        let slice = PublishReleaseSlice {
            proposed_public_id: Uuid::from_u128(30),
            proofs: vec![],
        };
        let project_id = Uuid::from_u128(10);
        let revision_id = Uuid::from_u128(20);

        assert_eq!(
            PublishRelease::decide(
                &slice,
                PublishReleaseCommand {
                    project_id,
                    revision_id,
                    active_during: "  ".into(),
                    channel: "stable".into(),
                },
                &sample_ctx(),
            )
            .unwrap_err(),
            AtelierError::EmptyActiveDuring
        );

        assert_eq!(
            PublishRelease::decide(
                &slice,
                PublishReleaseCommand {
                    project_id,
                    revision_id,
                    active_during: "[2026-06-01 00:00:00+00,2026-07-01 00:00:00+00)".into(),
                    channel: "   ".into(),
                },
                &sample_ctx(),
            )
            .unwrap_err(),
            AtelierError::EmptyChannel
        );

        let out = PublishRelease::decide(
            &slice,
            PublishReleaseCommand {
                project_id,
                revision_id,
                active_during: "[2026-06-01 00:00:00+00,2026-07-01 00:00:00+00)".into(),
                channel: "stable".into(),
            },
            &sample_ctx(),
        )
        .expect("valid publish_release");
        assert_eq!(out.facts.len(), 1);
        assert_eq!(out.facts[0].channel, "stable");
        assert_eq!(out.intents.len(), 1);
        assert_eq!(out.intents[0].intent_type.0, "atelier.release.published");
    }
}
