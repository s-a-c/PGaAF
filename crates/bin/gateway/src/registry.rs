use async_trait::async_trait;
use pgaaf_core_axioms::{DecisionContext, PureDecide, Uuid};
use pgaaf_decision_atelier::generated::{
    CreateProjectCommand, FORMA_IR_SHA256 as ATELIER_IR_SHA256,
    FORMA_SCHEMA_NAME as ATELIER_SCHEMA_NAME, ModelProjectSlice, PublishReleaseCommand,
    RegisterRevisionCommand, UpdateProjectStatusCommand,
};
use pgaaf_decision_atelier::{
    AtelierError, CreateProject, CreateProjectSlice, PublishRelease, PublishReleaseSlice,
    RegisterRevision, RegisterRevisionSlice, UpdateProjectStatus,
};
use pgaaf_decision_b3zl::generated::{
    BeadSlice, CreateBeadCommand, FORMA_IR_SHA256 as B3ZL_IR_SHA256,
    FORMA_SCHEMA_NAME as B3ZL_SCHEMA_NAME, LinkBeadsCommand, ScheduleWarpCommand,
    TransitionBeadCommand,
};
use pgaaf_decision_b3zl::{
    B3zlError, CreateBead, CreateBeadSlice, LinkBeads, LinkBeadsSlice, ScheduleWarp,
    ScheduleWarpSlice, TransitionBead,
};
use pgaaf_decision_ledgerdesk::generated::{
    AssignWorkItemCommand, CreateWorkItemCommand, FORMA_IR_SHA256 as DESK_IR_SHA256,
    FORMA_SCHEMA_NAME as DESK_SCHEMA_NAME, ReserveSlotCommand, WorkItemSlice,
};
use pgaaf_decision_ledgerdesk::{
    AssignWorkItem, CreateWorkItem, CreateWorkItemSlice, LedgerDeskError, ReserveSlot,
    ReserveSlotSlice,
};
use pgaaf_forma::{FormaIR, FormaPackage};
use pgaaf_foundation::{
    AuthContext, CommandRequest, ErrorCatalogEntry, FormaPreviewResult, QueryRequest, SurfaceError,
    resolve_sqlstate,
};
use pgaaf_strata::tokio_postgres;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// Deep-module gateway seam encapsulating a compiled consumer application's
/// `FORMA_IR_SHA256`, pure `Decide` dispatch, and PostgreSQL 19 routine bindings (`0522` q3).
#[async_trait]
pub trait DomainModule: Send + Sync {
    fn schema_name(&self) -> &'static str;
    fn forma_ir_sha256(&self) -> &'static str;
    fn scopes(&self) -> &'static [&'static str];
    fn handles_command(&self, contract_id: &str) -> bool;
    fn handles_query(&self, contract_id: &str) -> bool;
    fn handles_event(&self, contract_id: &str) -> bool;

    async fn execute_command(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        auth: &AuthContext,
        req: &CommandRequest,
        decision_ctx: &DecisionContext,
        error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<Value, SurfaceError>;

    async fn execute_query(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        auth: &AuthContext,
        req: &QueryRequest,
        error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<Value, SurfaceError>;
}

/// Pluggable registry of compiled `DomainModule` adapters hosted by `PgGatewayBackend`.
#[derive(Default)]
pub struct DomainRegistry {
    modules: Vec<Arc<dyn DomainModule>>,
}

impl DomainRegistry {
    pub fn new() -> Self {
        Self {
            modules: Vec::new(),
        }
    }

    pub fn register<M: DomainModule + 'static>(&mut self, module: M) {
        self.modules.push(Arc::new(module));
    }

    /// Returns the default Wave 4 multi-app registry (`desk`, `atelier`, `b3zl`).
    pub fn default_registry() -> Self {
        let mut reg = Self::new();
        reg.register(LedgerDeskDomainModule);
        reg.register(AtelierDomainModule);
        reg.register(B3zlDomainModule);
        reg
    }

    pub fn modules(&self) -> &[Arc<dyn DomainModule>] {
        &self.modules
    }

    pub fn find_by_schema(&self, schema_name: &str) -> Option<&Arc<dyn DomainModule>> {
        self.modules
            .iter()
            .find(|m| m.schema_name() == schema_name)
    }

    pub fn find_command(&self, contract_id: &str) -> Option<&Arc<dyn DomainModule>> {
        self.modules
            .iter()
            .find(|m| m.handles_command(contract_id))
    }

    pub fn find_query(&self, contract_id: &str) -> Option<&Arc<dyn DomainModule>> {
        self.modules.iter().find(|m| m.handles_query(contract_id))
    }

    pub fn find_event(&self, contract_id: &str) -> Option<&Arc<dyn DomainModule>> {
        self.modules.iter().find(|m| m.handles_event(contract_id))
    }

    /// Aggregates OAuth scopes across all registered domain modules in deterministic order.
    pub fn all_scopes(&self) -> Vec<&'static str> {
        let mut scopes = Vec::new();
        for module in &self.modules {
            for &scope in module.scopes() {
                if !scopes.contains(&scope) {
                    scopes.push(scope);
                }
            }
        }
        scopes
    }
}

fn map_pg_err(
    error_catalog: &[ErrorCatalogEntry],
    err: &tokio_postgres::Error,
    cid: &str,
) -> SurfaceError {
    let sqlstate = err.code().map(|c| c.code()).unwrap_or("XX000");
    SurfaceError::from_problem(resolve_sqlstate(error_catalog, sqlstate, cid))
}

fn map_sqlstate(error_catalog: &[ErrorCatalogEntry], sqlstate: &str, cid: &str) -> SurfaceError {
    SurfaceError::from_problem(resolve_sqlstate(error_catalog, sqlstate, cid))
}

// ---------------------------------------------------------------------------
// 1. LedgerDesk DomainModule (`desk`)
// ---------------------------------------------------------------------------

pub struct LedgerDeskDomainModule;

impl LedgerDeskDomainModule {
    const SCOPES: &'static [&'static str] = &["desk_viewer", "desk_operator"];
    const COMMANDS: &'static [&'static str] = &[
        "desk.create_work_item",
        "desk.assign_work_item",
        "desk.reserve_slot",
    ];
    const QUERIES: &'static [&'static str] = &["desk.list_work_items", "desk.get_work_item"];
    const EVENTS: &'static [&'static str] = &[
        "desk.event_work_item_created",
        "desk.event_work_item_assigned",
    ];

    fn map_decide_err(
        error_catalog: &[ErrorCatalogEntry],
        err: LedgerDeskError,
        cid: &str,
    ) -> SurfaceError {
        let sqlstate = match err {
            LedgerDeskError::PreconditionMismatch { .. } => "P0009",
            _ => "P0001",
        };
        map_sqlstate(error_catalog, sqlstate, cid)
    }
}

#[async_trait]
impl DomainModule for LedgerDeskDomainModule {
    fn schema_name(&self) -> &'static str {
        DESK_SCHEMA_NAME
    }

    fn forma_ir_sha256(&self) -> &'static str {
        DESK_IR_SHA256
    }

    fn scopes(&self) -> &'static [&'static str] {
        Self::SCOPES
    }

    fn handles_command(&self, contract_id: &str) -> bool {
        Self::COMMANDS.contains(&contract_id)
    }

    fn handles_query(&self, contract_id: &str) -> bool {
        Self::QUERIES.contains(&contract_id)
    }

    fn handles_event(&self, contract_id: &str) -> bool {
        Self::EVENTS.contains(&contract_id)
    }

    async fn execute_command(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        auth: &AuthContext,
        req: &CommandRequest,
        decision_ctx: &DecisionContext,
        error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<Value, SurfaceError> {
        match req.contract_id.as_str() {
            "desk.create_work_item" => {
                let cmd: CreateWorkItemCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), cid))?;
                let slice = CreateWorkItemSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                CreateWorkItem::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| Self::map_decide_err(error_catalog, e, cid))?;
                let receipt: Value = tx
                    .query_one(
                        "SELECT desk.create_work_item($1, $2, $3)",
                        &[&req.idempotency_key.0, &cmd.title, &cmd.priority],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?
                    .get(0);
                Ok(receipt)
            }
            "desk.assign_work_item" => {
                let cmd: AssignWorkItemCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), cid))?;
                let slice = WorkItemSlice {
                    tenant_id: auth.tenant_id,
                    app_instance_id: auth.app_instance_id,
                    internal_id: 0,
                    public_id: cmd.work_item_id,
                    title: String::new(),
                    status: "open".into(),
                    assignee: String::new(),
                    priority: 0,
                    ledger_seq: cmd.expected_ledger_seq,
                    created_by: auth.principal_id,
                };
                AssignWorkItem::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| Self::map_decide_err(error_catalog, e, cid))?;
                let receipt: Value = tx
                    .query_one(
                        "SELECT desk.assign_work_item($1, $2, $3, $4)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.work_item_id,
                            &cmd.assignee,
                            &cmd.expected_ledger_seq,
                        ],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?
                    .get(0);
                Ok(receipt)
            }
            "desk.reserve_slot" => {
                let cmd: ReserveSlotCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), cid))?;
                let slice = ReserveSlotSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                ReserveSlot::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| Self::map_decide_err(error_catalog, e, cid))?;
                let receipt: Value = tx
                    .query_one(
                        "SELECT desk.reserve_slot($1, $2, $3::text::tstzrange, $4)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.resource_id,
                            &cmd.valid_during,
                            &cmd.holder,
                        ],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?
                    .get(0);
                Ok(receipt)
            }
            other => Err(SurfaceError::not_found(
                format!("Unknown command contract '{other}'"),
                cid,
            )),
        }
    }

    async fn execute_query(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        _auth: &AuthContext,
        req: &QueryRequest,
        error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<Value, SurfaceError> {
        match req.contract_id.as_str() {
            "desk.list_work_items" => {
                let rows = tx
                    .query(
                        "SELECT work_item_id, title, status, assignee, priority, ledger_seq \
                         FROM desk.list_work_items()",
                        &[],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?;
                let items: Vec<Value> = rows
                    .into_iter()
                    .map(|r| {
                        json!({
                            "work_item_id": r.get::<_, Uuid>(0),
                            "title": r.get::<_, String>(1),
                            "status": r.get::<_, String>(2),
                            "assignee": r.get::<_, String>(3),
                            "priority": r.get::<_, i16>(4),
                            "ledger_seq": r.get::<_, i64>(5),
                        })
                    })
                    .collect();
                Ok(Value::Array(items))
            }
            "desk.get_work_item" => {
                let id_str = req
                    .resource_key
                    .as_deref()
                    .or_else(|| req.params.get("work_item_id").and_then(Value::as_str))
                    .or_else(|| req.params.get("public_id").and_then(Value::as_str))
                    .ok_or_else(|| {
                        SurfaceError::bad_request("Missing work_item_id parameter", cid)
                    })?;
                let id = Uuid::parse_str(id_str)
                    .map_err(|_| SurfaceError::bad_request("Invalid work_item_id UUID", cid))?;
                let row = tx
                    .query_opt(
                        "SELECT work_item_id, title, status, assignee, priority, ledger_seq \
                         FROM desk.get_work_item($1)",
                        &[&id],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?;
                let Some(r) = row else {
                    return Err(SurfaceError::not_found(
                        format!("Work item {id} not found"),
                        cid,
                    ));
                };
                Ok(json!({
                    "work_item_id": r.get::<_, Uuid>(0),
                    "title": r.get::<_, String>(1),
                    "status": r.get::<_, String>(2),
                    "assignee": r.get::<_, String>(3),
                    "priority": r.get::<_, i16>(4),
                    "ledger_seq": r.get::<_, i64>(5),
                }))
            }
            other => Err(SurfaceError::not_found(
                format!("Unknown query contract '{other}'"),
                cid,
            )),
        }
    }
}

// ---------------------------------------------------------------------------
// 2. Atelier DomainModule (`atelier`)
// ---------------------------------------------------------------------------

/// Request DTO for `atelier.register_revision` allowing callers to omit or pass an empty
/// `forma_ir_sha256` so in-memory Forma verification computes and populates the canonical digest.
#[derive(Debug, Clone, Deserialize)]
struct RegisterRevisionPayload {
    project_id: Uuid,
    version_label: String,
    manifest_toml: String,
    models_toml: String,
    #[serde(default)]
    forma_ir_sha256: String,
}

/// Request DTO for `atelier.update_project_status` allowing `latest_ir_sha256` to default to `""`.
#[derive(Debug, Clone, Deserialize)]
struct UpdateProjectStatusPayload {
    model_project_id: Uuid,
    status: String,
    #[serde(default)]
    latest_ir_sha256: String,
    expected_ledger_seq: i64,
}

/// Verified in-memory Forma compilation result for `atelier.register_revision` (`0522` q4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedFormaRevision {
    pub forma_ir_sha256: String,
    pub compiled_sql_units: usize,
}

/// Role-matching predicate shared by `PgGatewayBackend::verify_contract_roles` and
/// `PgGatewayBackend::subscribe_events`.
pub(crate) fn roles_allow(required_roles: &[String], caller_roles: &[String]) -> bool {
    required_roles.is_empty() || required_roles.iter().any(|r| caller_roles.contains(r))
}

fn compile_and_check(
    manifest_toml: &str,
    models_toml: &str,
    expected_sha256: &str,
) -> Result<(FormaPackage, String), FormaPreviewResult> {
    let ir = FormaIR::load_from_toml_strings(manifest_toml, &[("models.toml", models_toml)])
        .map_err(|e| FormaPreviewResult {
            valid: false,
            forma_ir_sha256: None,
            compiled_sql_units: 0,
            diagnostics: vec![format!("Forma IR validation failed: {e}")],
        })?;
    let pkg = FormaPackage::compile_ir(&ir).map_err(|e| FormaPreviewResult {
        valid: false,
        forma_ir_sha256: None,
        compiled_sql_units: 0,
        diagnostics: vec![format!("Forma compile/3VL lint failed: {e}")],
    })?;

    let computed_sha = pkg.manifest.package_sha256.clone();
    let supplied_trimmed = expected_sha256.trim();
    if !supplied_trimmed.is_empty() && supplied_trimmed != computed_sha {
        return Err(FormaPreviewResult {
            valid: false,
            forma_ir_sha256: Some(computed_sha.clone()),
            compiled_sql_units: pkg.sql_units.len(),
            diagnostics: vec![format!(
                "forma_ir_sha256 mismatch: caller supplied '{supplied_trimmed}', \
                 compiled FormaIR digest is '{computed_sha}'"
            )],
        });
    }

    Ok((pkg, computed_sha))
}

/// Parses, 3VL-lints, and compiles `manifest_toml` + `models_toml` in memory via `pgaaf-forma`,
/// returning a structured [`FormaPreviewResult`] without committing.
pub(crate) fn preview_atelier_revision_forma(
    manifest_toml: &str,
    models_toml: &str,
    expected_sha256: &str,
) -> FormaPreviewResult {
    match compile_and_check(manifest_toml, models_toml, expected_sha256) {
        Ok((pkg, computed_sha)) => FormaPreviewResult {
            valid: true,
            forma_ir_sha256: Some(computed_sha),
            compiled_sql_units: pkg.sql_units.len(),
            diagnostics: Vec::new(),
        },
        Err(result) => result,
    }
}

/// Parses, 3VL-lints, and compiles `manifest_toml` + `models_toml` in memory via `pgaaf-forma`.
/// Fails closed with `400 Bad Request` on any parse, validation, lint, or digest mismatch error.
#[allow(clippy::result_large_err)]
pub fn verify_atelier_revision_forma(
    manifest_toml: &str,
    models_toml: &str,
    supplied_sha256: &str,
    cid: &str,
) -> Result<VerifiedFormaRevision, SurfaceError> {
    let (pkg, computed_sha) =
        compile_and_check(manifest_toml, models_toml, supplied_sha256).map_err(|res| {
            let detail = res
                .diagnostics
                .into_iter()
                .next()
                .unwrap_or_else(|| "Forma verification failed".to_string());
            SurfaceError::bad_request(detail, cid)
        })?;

    Ok(VerifiedFormaRevision {
        forma_ir_sha256: computed_sha,
        compiled_sql_units: pkg.sql_units.len(),
    })
}

pub struct AtelierDomainModule;

impl AtelierDomainModule {
    const SCOPES: &'static [&'static str] = &["atelier_viewer", "atelier_author"];
    const COMMANDS: &'static [&'static str] = &[
        "atelier.create_project",
        "atelier.update_project_status",
        "atelier.register_revision",
        "atelier.publish_release",
    ];
    const QUERIES: &'static [&'static str] = &[
        "atelier.list_projects",
        "atelier.get_project",
        "atelier.list_revisions",
        "atelier.list_releases",
    ];
    const EVENTS: &'static [&'static str] = &[
        "atelier.event_project_created",
        "atelier.event_revision_registered",
        "atelier.event_release_published",
    ];

    fn map_decide_err(
        error_catalog: &[ErrorCatalogEntry],
        err: AtelierError,
        cid: &str,
    ) -> SurfaceError {
        let sqlstate = match err {
            AtelierError::PreconditionMismatch { .. } => "P0009",
            _ => "P0001",
        };
        map_sqlstate(error_catalog, sqlstate, cid)
    }
}

#[async_trait]
impl DomainModule for AtelierDomainModule {
    fn schema_name(&self) -> &'static str {
        ATELIER_SCHEMA_NAME
    }

    fn forma_ir_sha256(&self) -> &'static str {
        ATELIER_IR_SHA256
    }

    fn scopes(&self) -> &'static [&'static str] {
        Self::SCOPES
    }

    fn handles_command(&self, contract_id: &str) -> bool {
        Self::COMMANDS.contains(&contract_id)
    }

    fn handles_query(&self, contract_id: &str) -> bool {
        Self::QUERIES.contains(&contract_id)
    }

    fn handles_event(&self, contract_id: &str) -> bool {
        Self::EVENTS.contains(&contract_id)
    }

    async fn execute_command(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        auth: &AuthContext,
        req: &CommandRequest,
        decision_ctx: &DecisionContext,
        error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<Value, SurfaceError> {
        match req.contract_id.as_str() {
            "atelier.create_project" => {
                let cmd: CreateProjectCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), cid))?;
                let slice = CreateProjectSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                CreateProject::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| Self::map_decide_err(error_catalog, e, cid))?;
                let receipt: Value = tx
                    .query_one(
                        "SELECT atelier.create_project($1, $2, $3, $4)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.slug,
                            &cmd.title,
                            &cmd.target_schema,
                        ],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?
                    .get(0);
                Ok(receipt)
            }
            "atelier.update_project_status" => {
                let raw: UpdateProjectStatusPayload = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), cid))?;
                let cmd = UpdateProjectStatusCommand {
                    model_project_id: raw.model_project_id,
                    status: raw.status,
                    latest_ir_sha256: raw.latest_ir_sha256,
                    expected_ledger_seq: raw.expected_ledger_seq,
                };
                let slice = ModelProjectSlice {
                    tenant_id: auth.tenant_id,
                    app_instance_id: auth.app_instance_id,
                    internal_id: 0,
                    public_id: cmd.model_project_id,
                    slug: String::new(),
                    title: String::new(),
                    target_schema: String::new(),
                    status: "draft".into(),
                    latest_ir_sha256: String::new(),
                    ledger_seq: cmd.expected_ledger_seq,
                    created_by: auth.principal_id,
                };
                UpdateProjectStatus::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| Self::map_decide_err(error_catalog, e, cid))?;
                let receipt: Value = tx
                    .query_one(
                        "SELECT atelier.update_project_status($1, $2, $3, $4, $5)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.model_project_id,
                            &cmd.status,
                            &cmd.latest_ir_sha256,
                            &cmd.expected_ledger_seq,
                        ],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?
                    .get(0);
                Ok(receipt)
            }
            "atelier.register_revision" => {
                let raw: RegisterRevisionPayload = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), cid))?;

                // CRITICAL (0522 q4): Verify Forma IR, 3VL lint, and deterministic digest in
                // memory BEFORE pure Decide and BEFORE any PostgreSQL 19 commit.
                let verified = verify_atelier_revision_forma(
                    &raw.manifest_toml,
                    &raw.models_toml,
                    &raw.forma_ir_sha256,
                    cid,
                )?;

                let cmd = RegisterRevisionCommand {
                    project_id: raw.project_id,
                    version_label: raw.version_label,
                    manifest_toml: raw.manifest_toml,
                    models_toml: raw.models_toml,
                    forma_ir_sha256: verified.forma_ir_sha256.clone(),
                };
                let slice = RegisterRevisionSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                RegisterRevision::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| Self::map_decide_err(error_catalog, e, cid))?;

                let mut receipt: Value = tx
                    .query_one(
                        "SELECT atelier.register_revision($1, $2, $3, $4, $5, $6)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.project_id,
                            &cmd.version_label,
                            &cmd.manifest_toml,
                            &cmd.models_toml,
                            &cmd.forma_ir_sha256,
                        ],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?
                    .get(0);

                if let Value::Object(ref mut map) = receipt {
                    map.insert(
                        "forma_ir_sha256".to_string(),
                        Value::String(verified.forma_ir_sha256),
                    );
                    map.insert(
                        "compiled_sql_units".to_string(),
                        json!(verified.compiled_sql_units),
                    );
                }
                Ok(receipt)
            }
            "atelier.publish_release" => {
                let cmd: PublishReleaseCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), cid))?;
                let slice = PublishReleaseSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                PublishRelease::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| Self::map_decide_err(error_catalog, e, cid))?;
                let receipt: Value = tx
                    .query_one(
                        "SELECT atelier.publish_release($1, $2, $3, $4::text::tstzrange, $5)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.project_id,
                            &cmd.revision_id,
                            &cmd.active_during,
                            &cmd.channel,
                        ],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?
                    .get(0);
                Ok(receipt)
            }
            other => Err(SurfaceError::not_found(
                format!("Unknown command contract '{other}'"),
                cid,
            )),
        }
    }

    async fn execute_query(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        _auth: &AuthContext,
        req: &QueryRequest,
        error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<Value, SurfaceError> {
        match req.contract_id.as_str() {
            "atelier.list_projects" => {
                let rows = tx
                    .query(
                        "SELECT project_id, slug, title, target_schema, status, latest_ir_sha256, ledger_seq \
                         FROM atelier.list_projects()",
                        &[],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?;
                let items: Vec<Value> = rows
                    .into_iter()
                    .map(|r| {
                        json!({
                            "project_id": r.get::<_, Uuid>(0),
                            "slug": r.get::<_, String>(1),
                            "title": r.get::<_, String>(2),
                            "target_schema": r.get::<_, String>(3),
                            "status": r.get::<_, String>(4),
                            "latest_ir_sha256": r.get::<_, String>(5),
                            "ledger_seq": r.get::<_, i64>(6),
                        })
                    })
                    .collect();
                Ok(Value::Array(items))
            }
            "atelier.get_project" => {
                let id_str = req
                    .resource_key
                    .as_deref()
                    .or_else(|| req.params.get("project_id").and_then(Value::as_str))
                    .or_else(|| req.params.get("model_project_id").and_then(Value::as_str))
                    .or_else(|| req.params.get("public_id").and_then(Value::as_str))
                    .ok_or_else(|| {
                        SurfaceError::bad_request("Missing project_id parameter", cid)
                    })?;
                let id = Uuid::parse_str(id_str)
                    .map_err(|_| SurfaceError::bad_request("Invalid project_id UUID", cid))?;
                let row = tx
                    .query_opt(
                        "SELECT project_id, slug, title, target_schema, status, latest_ir_sha256, ledger_seq \
                         FROM atelier.get_project($1)",
                        &[&id],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?;
                let Some(r) = row else {
                    return Err(SurfaceError::not_found(
                        format!("Project {id} not found"),
                        cid,
                    ));
                };
                Ok(json!({
                    "project_id": r.get::<_, Uuid>(0),
                    "slug": r.get::<_, String>(1),
                    "title": r.get::<_, String>(2),
                    "target_schema": r.get::<_, String>(3),
                    "status": r.get::<_, String>(4),
                    "latest_ir_sha256": r.get::<_, String>(5),
                    "ledger_seq": r.get::<_, i64>(6),
                }))
            }
            "atelier.list_revisions" => {
                let id_str = req
                    .resource_key
                    .as_deref()
                    .or_else(|| req.params.get("project_id").and_then(Value::as_str))
                    .or_else(|| req.params.get("p_project_id").and_then(Value::as_str))
                    .ok_or_else(|| {
                        SurfaceError::bad_request("Missing project_id parameter", cid)
                    })?;
                let id = Uuid::parse_str(id_str)
                    .map_err(|_| SurfaceError::bad_request("Invalid project_id UUID", cid))?;
                let rows = tx
                    .query(
                        "SELECT revision_id, project_id, version_label, forma_ir_sha256, manifest_toml, models_toml \
                         FROM atelier.list_revisions($1)",
                        &[&id],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?;
                let items: Vec<Value> = rows
                    .into_iter()
                    .map(|r| {
                        json!({
                            "revision_id": r.get::<_, Uuid>(0),
                            "project_id": r.get::<_, Uuid>(1),
                            "version_label": r.get::<_, String>(2),
                            "forma_ir_sha256": r.get::<_, String>(3),
                            "manifest_toml": r.get::<_, String>(4),
                            "models_toml": r.get::<_, String>(5),
                        })
                    })
                    .collect();
                Ok(Value::Array(items))
            }
            "atelier.list_releases" => {
                let rows = tx
                    .query(
                        "SELECT release_id, project_id, revision_id, active_during::text, channel \
                         FROM atelier.list_releases()",
                        &[],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?;
                let items: Vec<Value> = rows
                    .into_iter()
                    .map(|r| {
                        json!({
                            "release_id": r.get::<_, Uuid>(0),
                            "project_id": r.get::<_, Uuid>(1),
                            "revision_id": r.get::<_, Uuid>(2),
                            "active_during": r.get::<_, String>(3),
                            "channel": r.get::<_, String>(4),
                        })
                    })
                    .collect();
                Ok(Value::Array(items))
            }
            other => Err(SurfaceError::not_found(
                format!("Unknown query contract '{other}'"),
                cid,
            )),
        }
    }
}

// ---------------------------------------------------------------------------
// 3. B3ZL DomainModule (`b3zl`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
struct CreateBeadPayload {
    label: String,
    #[serde(default)]
    owner: String,
}

#[derive(Debug, Clone, Deserialize)]
struct TransitionBeadPayload {
    bead_id: Uuid,
    state: String,
    #[serde(default)]
    owner: String,
    expected_ledger_seq: i64,
}

pub struct B3zlDomainModule;

impl B3zlDomainModule {
    const SCOPES: &'static [&'static str] = &["b3zl_viewer", "b3zl_operator"];
    const COMMANDS: &'static [&'static str] = &[
        "b3zl.create_bead",
        "b3zl.transition_bead",
        "b3zl.link_beads",
        "b3zl.schedule_warp",
    ];
    const QUERIES: &'static [&'static str] = &[
        "b3zl.list_beads",
        "b3zl.get_bead",
        "b3zl.list_links",
    ];
    const EVENTS: &'static [&'static str] = &[
        "b3zl.event_bead_created",
        "b3zl.event_bead_transitioned",
        "b3zl.event_beads_linked",
    ];

    fn map_decide_err(
        error_catalog: &[ErrorCatalogEntry],
        err: B3zlError,
        cid: &str,
    ) -> SurfaceError {
        let sqlstate = match err {
            B3zlError::PreconditionMismatch { .. } => "P0009",
            _ => "P0001",
        };
        map_sqlstate(error_catalog, sqlstate, cid)
    }
}

#[async_trait]
impl DomainModule for B3zlDomainModule {
    fn schema_name(&self) -> &'static str {
        B3ZL_SCHEMA_NAME
    }

    fn forma_ir_sha256(&self) -> &'static str {
        B3ZL_IR_SHA256
    }

    fn scopes(&self) -> &'static [&'static str] {
        Self::SCOPES
    }

    fn handles_command(&self, contract_id: &str) -> bool {
        Self::COMMANDS.contains(&contract_id)
    }

    fn handles_query(&self, contract_id: &str) -> bool {
        Self::QUERIES.contains(&contract_id)
    }

    fn handles_event(&self, contract_id: &str) -> bool {
        Self::EVENTS.contains(&contract_id)
    }

    async fn execute_command(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        auth: &AuthContext,
        req: &CommandRequest,
        decision_ctx: &DecisionContext,
        error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<Value, SurfaceError> {
        match req.contract_id.as_str() {
            "b3zl.create_bead" => {
                let raw: CreateBeadPayload = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), cid))?;
                let cmd = CreateBeadCommand {
                    label: raw.label,
                    owner: raw.owner,
                };
                let slice = CreateBeadSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                CreateBead::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| Self::map_decide_err(error_catalog, e, cid))?;
                let receipt: Value = tx
                    .query_one(
                        "SELECT b3zl.create_bead($1, $2, $3)",
                        &[&req.idempotency_key.0, &cmd.label, &cmd.owner],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?
                    .get(0);
                Ok(receipt)
            }
            "b3zl.transition_bead" => {
                let raw: TransitionBeadPayload = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), cid))?;
                let cmd = TransitionBeadCommand {
                    bead_id: raw.bead_id,
                    state: raw.state,
                    owner: raw.owner,
                    expected_ledger_seq: raw.expected_ledger_seq,
                };
                let slice = BeadSlice {
                    tenant_id: auth.tenant_id,
                    app_instance_id: auth.app_instance_id,
                    internal_id: 0,
                    public_id: cmd.bead_id,
                    label: String::new(),
                    state: "open".into(),
                    owner: String::new(),
                    ledger_seq: cmd.expected_ledger_seq,
                    created_by: auth.principal_id,
                };
                TransitionBead::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| Self::map_decide_err(error_catalog, e, cid))?;
                let receipt: Value = tx
                    .query_one(
                        "SELECT b3zl.transition_bead($1, $2, $3, $4, $5)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.bead_id,
                            &cmd.state,
                            &cmd.owner,
                            &cmd.expected_ledger_seq,
                        ],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?
                    .get(0);
                Ok(receipt)
            }
            "b3zl.link_beads" => {
                let cmd: LinkBeadsCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), cid))?;
                let slice = LinkBeadsSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                LinkBeads::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| Self::map_decide_err(error_catalog, e, cid))?;
                let receipt: Value = tx
                    .query_one(
                        "SELECT b3zl.link_beads($1, $2, $3, $4)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.source_bead_id,
                            &cmd.target_bead_id,
                            &cmd.relation,
                        ],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?
                    .get(0);
                Ok(receipt)
            }
            "b3zl.schedule_warp" => {
                let cmd: ScheduleWarpCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), cid))?;
                let slice = ScheduleWarpSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                ScheduleWarp::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| Self::map_decide_err(error_catalog, e, cid))?;
                let receipt: Value = tx
                    .query_one(
                        "SELECT b3zl.schedule_warp($1, $2, $3::text::tstzrange, $4)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.bead_id,
                            &cmd.scheduled_during,
                            &cmd.strand,
                        ],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?
                    .get(0);
                Ok(receipt)
            }
            other => Err(SurfaceError::not_found(
                format!("Unknown command contract '{other}'"),
                cid,
            )),
        }
    }

    async fn execute_query(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        _auth: &AuthContext,
        req: &QueryRequest,
        error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<Value, SurfaceError> {
        match req.contract_id.as_str() {
            "b3zl.list_beads" => {
                let rows = tx
                    .query(
                        "SELECT bead_id, label, state, owner, ledger_seq \
                         FROM b3zl.list_beads()",
                        &[],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?;
                let items: Vec<Value> = rows
                    .into_iter()
                    .map(|r| {
                        json!({
                            "bead_id": r.get::<_, Uuid>(0),
                            "label": r.get::<_, String>(1),
                            "state": r.get::<_, String>(2),
                            "owner": r.get::<_, String>(3),
                            "ledger_seq": r.get::<_, i64>(4),
                        })
                    })
                    .collect();
                Ok(Value::Array(items))
            }
            "b3zl.get_bead" => {
                let id_str = req
                    .resource_key
                    .as_deref()
                    .or_else(|| req.params.get("bead_id").and_then(Value::as_str))
                    .or_else(|| req.params.get("public_id").and_then(Value::as_str))
                    .ok_or_else(|| SurfaceError::bad_request("Missing bead_id parameter", cid))?;
                let id = Uuid::parse_str(id_str)
                    .map_err(|_| SurfaceError::bad_request("Invalid bead_id UUID", cid))?;
                let row = tx
                    .query_opt(
                        "SELECT bead_id, label, state, owner, ledger_seq \
                         FROM b3zl.get_bead($1)",
                        &[&id],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?;
                let Some(r) = row else {
                    return Err(SurfaceError::not_found(
                        format!("Bead {id} not found"),
                        cid,
                    ));
                };
                Ok(json!({
                    "bead_id": r.get::<_, Uuid>(0),
                    "label": r.get::<_, String>(1),
                    "state": r.get::<_, String>(2),
                    "owner": r.get::<_, String>(3),
                    "ledger_seq": r.get::<_, i64>(4),
                }))
            }
            "b3zl.list_links" => {
                let rows = tx
                    .query(
                        "SELECT link_id, source_bead_id, target_bead_id, relation \
                         FROM b3zl.list_links()",
                        &[],
                    )
                    .await
                    .map_err(|e| map_pg_err(error_catalog, &e, cid))?;
                let items: Vec<Value> = rows
                    .into_iter()
                    .map(|r| {
                        json!({
                            "link_id": r.get::<_, Uuid>(0),
                            "source_bead_id": r.get::<_, Uuid>(1),
                            "target_bead_id": r.get::<_, Uuid>(2),
                            "relation": r.get::<_, String>(3),
                        })
                    })
                    .collect();
                Ok(Value::Array(items))
            }
            other => Err(SurfaceError::not_found(
                format!("Unknown query contract '{other}'"),
                cid,
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_registry_registers_three_modules_and_aggregates_scopes() {
        let reg = DomainRegistry::default_registry();
        assert_eq!(reg.modules().len(), 3);
        assert!(reg.find_by_schema("desk").is_some());
        assert!(reg.find_by_schema("atelier").is_some());
        assert!(reg.find_by_schema("b3zl").is_some());
        assert!(reg.find_by_schema("unknown").is_none());

        assert_eq!(
            reg.all_scopes(),
            vec![
                "desk_viewer",
                "desk_operator",
                "atelier_viewer",
                "atelier_author",
                "b3zl_viewer",
                "b3zl_operator",
            ]
        );

        assert_eq!(
            reg.find_command("desk.create_work_item")
                .map(|m| m.schema_name()),
            Some("desk")
        );
        assert_eq!(
            reg.find_command("atelier.register_revision")
                .map(|m| m.schema_name()),
            Some("atelier")
        );
        assert_eq!(
            reg.find_command("b3zl.schedule_warp")
                .map(|m| m.schema_name()),
            Some("b3zl")
        );
        assert!(reg.find_command("nope.unknown").is_none());

        assert_eq!(
            reg.find_query("atelier.list_releases")
                .map(|m| m.schema_name()),
            Some("atelier")
        );
        assert_eq!(
            reg.find_query("b3zl.list_links").map(|m| m.schema_name()),
            Some("b3zl")
        );

        assert_eq!(
            reg.find_event("desk.event_work_item_created")
                .map(|m| m.schema_name()),
            Some("desk")
        );
        assert_eq!(
            reg.find_event("atelier.event_release_published")
                .map(|m| m.schema_name()),
            Some("atelier")
        );
        assert_eq!(
            reg.find_event("b3zl.event_beads_linked")
                .map(|m| m.schema_name()),
            Some("b3zl")
        );
    }

    #[test]
    fn atelier_register_revision_verifies_b3zl_forma_and_rejects_mismatch_or_3vl() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let manifest_toml =
            std::fs::read_to_string(root.join("forma/b3zl/forma.toml")).expect("read b3zl forma.toml");
        let models_toml = std::fs::read_to_string(root.join("forma/b3zl/models/b3zl.toml"))
            .expect("read b3zl.toml");

        // Empty supplied sha256 populates the verified canonical digest.
        let verified = verify_atelier_revision_forma(&manifest_toml, &models_toml, "", "cid-1")
            .expect("valid b3zl Forma model");
        assert_eq!(verified.forma_ir_sha256, B3ZL_IR_SHA256);
        assert!(verified.compiled_sql_units >= 3);

        // Matching supplied sha256 passes.
        let verified_exact =
            verify_atelier_revision_forma(&manifest_toml, &models_toml, B3ZL_IR_SHA256, "cid-2")
                .expect("exact digest match");
        assert_eq!(verified_exact, verified);

        // Mismatched non-empty sha256 fails closed with 400 Bad Request.
        let mismatch = verify_atelier_revision_forma(
            &manifest_toml,
            &models_toml,
            "0000000000000000000000000000000000000000000000000000000000000000",
            "cid-3",
        )
        .expect_err("digest mismatch must fail closed");
        assert_eq!(mismatch.problem.status, 400);
        assert!(mismatch.problem.detail.contains("forma_ir_sha256 mismatch"));

        // 3VL violation (LEFT JOIN in query) fails closed with 400 Bad Request.
        let bad_3vl_models = models_toml.replace(
            "FROM b3zl.bead b\nORDER BY b.created_at DESC",
            "FROM b3zl.bead b LEFT JOIN b3zl.lattice_link l ON l.source_bead_id = b.public_id ORDER BY b.created_at DESC",
        );
        assert_ne!(bad_3vl_models, models_toml);
        let lint_err =
            verify_atelier_revision_forma(&manifest_toml, &bad_3vl_models, "", "cid-4")
                .expect_err("3VL LEFT JOIN must fail closed");
        assert_eq!(lint_err.problem.status, 400);
        assert!(lint_err.problem.detail.contains("Forma compile/3VL lint failed"));
    }

    #[test]
    fn atelier_preview_returns_structured_diagnostics_for_valid_3vl_and_mismatch() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let manifest_toml = std::fs::read_to_string(root.join("forma/b3zl/forma.toml"))
            .expect("read b3zl forma.toml");
        let models_toml = std::fs::read_to_string(root.join("forma/b3zl/models/b3zl.toml"))
            .expect("read b3zl.toml");

        let ok = preview_atelier_revision_forma(&manifest_toml, &models_toml, "");
        assert!(ok.valid);
        assert_eq!(ok.forma_ir_sha256.as_deref(), Some(B3ZL_IR_SHA256));
        assert!(ok.compiled_sql_units >= 3);
        assert!(ok.diagnostics.is_empty());

        let bad_3vl_models = models_toml.replace(
            "FROM b3zl.bead b\nORDER BY b.created_at DESC",
            "FROM b3zl.bead b LEFT JOIN b3zl.lattice_link l ON l.source_bead_id = b.public_id ORDER BY b.created_at DESC",
        );
        assert_ne!(bad_3vl_models, models_toml);
        let lint = preview_atelier_revision_forma(&manifest_toml, &bad_3vl_models, "");
        assert!(!lint.valid);
        assert!(lint.forma_ir_sha256.is_none());
        assert_eq!(lint.compiled_sql_units, 0);
        assert_eq!(lint.diagnostics.len(), 1);
        assert!(lint.diagnostics[0].contains("Forma compile/3VL lint failed"));

        let mismatch = preview_atelier_revision_forma(
            &manifest_toml,
            &models_toml,
            "0000000000000000000000000000000000000000000000000000000000000000",
        );
        assert!(!mismatch.valid);
        assert_eq!(mismatch.forma_ir_sha256.as_deref(), Some(B3ZL_IR_SHA256));
        assert!(mismatch.compiled_sql_units >= 3);
        assert_eq!(mismatch.diagnostics.len(), 1);
        assert!(mismatch.diagnostics[0].contains("forma_ir_sha256 mismatch"));
    }

    #[test]
    fn roles_allow_enforces_atelier_viewer_or_author() {
        let req = vec!["atelier_viewer".to_string(), "atelier_author".to_string()];
        assert!(!roles_allow(&req, &["desk_viewer".to_string()]));
        assert!(roles_allow(&req, &["atelier_author".to_string()]));
        assert!(roles_allow(&req, &["atelier_viewer".to_string()]));
        assert!(roles_allow(&[], &["desk_viewer".to_string()]));
    }
}
