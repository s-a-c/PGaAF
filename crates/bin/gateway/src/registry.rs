mod b3zl;

pub use b3zl::B3zlDomainModule;

use async_trait::async_trait;
use pgaaf_core_axioms::{
    CommandReceiptV1, DecisionContext, PgDomainValue, PgEnumLabel, PgTstzRange, PureDecide,
    Sha256Digest, Uuid,
};
use pgaaf_decision_atelier::generated::{
    AstOperationKind, AstTypeKind, CreateProjectCommand,
    FORMA_IR_SHA256 as ATELIER_IR_SHA256, FORMA_SCHEMA_NAME as ATELIER_SCHEMA_NAME,
    ModelProjectSlice, ProjectSlug, ProjectStatus, ProjectTitle, PublishReleaseCommand,
    RegisterRevisionCommand, ReleaseChannel, SchemaIdent, TypeRefQuery,
    UpdateProjectStatusCommand, VersionLabel,
};
use pgaaf_decision_atelier::{
    AtelierError, CreateProject, CreateProjectSlice, PublishRelease, PublishReleaseSlice,
    RegisterRevision, RegisterRevisionSlice, UpdateProjectStatus,
};
use pgaaf_decision_ledgerdesk::generated::{
    AssignWorkItemCommand, AssigneeName, CreateWorkItemCommand, FORMA_IR_SHA256 as DESK_IR_SHA256,
    FORMA_SCHEMA_NAME as DESK_SCHEMA_NAME, ReserveSlotCommand, UnassignWorkItemCommand,
    WorkItemSlice, WorkItemStatus, WorkPriority, WorkTitle,
};
use pgaaf_decision_ledgerdesk::{
    AssignWorkItem, CreateWorkItem, CreateWorkItemSlice, LedgerDeskError, ReserveSlot,
    ReserveSlotSlice, UnassignWorkItem,
};
use pgaaf_forma::{AstProjectionBundle, FormaIR, FormaPackage, extract_ast_projection};
use pgaaf_foundation::{
    AuthContext, CommandRequest, ErrorCatalogEntry, FormaPreviewResult, QueryRequest, SurfaceError,
    resolve_sqlstate,
};
use pgaaf_strata::tokio_postgres;
use pgaaf_strata::{PgDomainWire, PgEnumWire, PgWire, TypeCacheCallError};
use serde::Deserialize;
use serde_json::{Map, Value, json};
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
    ) -> Result<Value, TypeCacheCallError<SurfaceError>>;

    async fn execute_query(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        auth: &AuthContext,
        req: &QueryRequest,
        error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<Value, TypeCacheCallError<SurfaceError>>;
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

fn map_sqlstate(error_catalog: &[ErrorCatalogEntry], sqlstate: &str, cid: &str) -> SurfaceError {
    SurfaceError::from_problem(resolve_sqlstate(error_catalog, sqlstate, cid))
}

fn receipt_to_json(receipt: CommandReceiptV1) -> Value {
    let mut map = Map::new();
    map.insert("public_id".to_string(), json!(receipt.public_id));
    map.insert("ledger_seq".to_string(), json!(receipt.ledger_seq));
    map.insert("replayed".to_string(), json!(receipt.replayed));
    if let Some(digest) = receipt.detail.get("receipt_digest").cloned() {
        map.insert("receipt_digest".to_string(), digest);
    }
    if let Some(entity) = receipt.detail.get("entity").and_then(Value::as_str) {
        map.insert(format!("{entity}_id"), json!(receipt.public_id));
        if entity == "resource_reservation" {
            map.insert("reservation_id".to_string(), json!(receipt.public_id));
        }
    }
    map.insert("detail".to_string(), receipt.detail);
    Value::Object(map)
}

// ---------------------------------------------------------------------------
// 1. LedgerDesk DomainModule (`desk`)
// ---------------------------------------------------------------------------

fn default_work_priority() -> WorkPriority {
    WorkPriority::try_from(2).expect("default priority 2 is valid")
}

#[derive(Debug, Clone, Deserialize)]
struct CreateWorkItemPayload {
    title: WorkTitle,
    #[serde(default = "default_work_priority")]
    priority: WorkPriority,
}

pub struct LedgerDeskDomainModule;

impl LedgerDeskDomainModule {
    const SCOPES: &'static [&'static str] = &["desk_viewer", "desk_operator"];
    const COMMANDS: &'static [&'static str] = &[
        "desk.create_work_item",
        "desk.assign_work_item",
        "desk.unassign_work_item",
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
    ) -> Result<Value, TypeCacheCallError<SurfaceError>> {
        match req.contract_id.as_str() {
            "desk.create_work_item" => {
                let raw: CreateWorkItemPayload = serde_json::from_value(req.payload.clone())
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;
                let cmd = CreateWorkItemCommand {
                    title: raw.title,
                    priority: raw.priority,
                };
                let slice = CreateWorkItemSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                CreateWorkItem::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| TypeCacheCallError::Other(Self::map_decide_err(error_catalog, e, cid)))?;
                let title_wire = PgDomainWire(cmd.title);
                let priority_wire = PgDomainWire(cmd.priority);
                let row = tx
                    .query_one(
                        "SELECT desk.create_work_item($1, $2, $3)",
                        &[&req.idempotency_key.0, &title_wire, &priority_wire],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                Ok(receipt_to_json(receipt.0))
            }
            "desk.assign_work_item" => {
                let cmd: AssignWorkItemCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;
                let slice = WorkItemSlice {
                    tenant_id: auth.tenant_id,
                    app_instance_id: auth.app_instance_id,
                    internal_id: 0,
                    public_id: cmd.work_item_id,
                    title: WorkTitle::try_from("placeholder".to_string()).expect("valid title"),
                    status: WorkItemStatus::Open,
                    assignee: None,
                    priority: 0,
                    ledger_seq: cmd.expected_ledger_seq,
                    created_by: auth.principal_id,
                };
                AssignWorkItem::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| TypeCacheCallError::Other(Self::map_decide_err(error_catalog, e, cid)))?;
                let assignee_wire = PgDomainWire(cmd.assignee);
                let row = tx
                    .query_one(
                        "SELECT desk.assign_work_item($1, $2, $3, $4)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.work_item_id,
                            &assignee_wire,
                            &cmd.expected_ledger_seq,
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                Ok(receipt_to_json(receipt.0))
            }
            "desk.unassign_work_item" => {
                let cmd: UnassignWorkItemCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;
                let slice = WorkItemSlice {
                    tenant_id: auth.tenant_id,
                    app_instance_id: auth.app_instance_id,
                    internal_id: 0,
                    public_id: cmd.work_item_id,
                    title: WorkTitle::try_from("placeholder".to_string()).expect("valid title"),
                    status: WorkItemStatus::Assigned,
                    assignee: None,
                    priority: 0,
                    ledger_seq: cmd.expected_ledger_seq,
                    created_by: auth.principal_id,
                };
                UnassignWorkItem::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| TypeCacheCallError::Other(Self::map_decide_err(error_catalog, e, cid)))?;
                let row = tx
                    .query_one(
                        "SELECT desk.unassign_work_item($1, $2, $3)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.work_item_id,
                            &cmd.expected_ledger_seq,
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                Ok(receipt_to_json(receipt.0))
            }
            "desk.reserve_slot" => {
                let cmd: ReserveSlotCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;
                let slice = ReserveSlotSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                ReserveSlot::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| TypeCacheCallError::Other(Self::map_decide_err(error_catalog, e, cid)))?;
                let valid_during_wire = PgWire(cmd.valid_during);
                let row = tx
                    .query_one(
                        "SELECT desk.reserve_slot($1, $2, $3, $4)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.resource_id,
                            &valid_during_wire,
                            &cmd.holder,
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                Ok(receipt_to_json(receipt.0))
            }
            other => Err(TypeCacheCallError::Other(SurfaceError::not_found(
                format!("Unknown command contract '{other}'"),
                cid,
            ))),
        }
    }

    async fn execute_query(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        _auth: &AuthContext,
        req: &QueryRequest,
        _error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<Value, TypeCacheCallError<SurfaceError>> {
        match req.contract_id.as_str() {
            "desk.list_work_items" => {
                let rows = tx
                    .query(
                        "SELECT work_item_id, title, status, assignee, priority, ledger_seq \
                         FROM desk.list_work_items()",
                        &[],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    let mut obj = Map::new();
                    obj.insert(
                        "work_item_id".to_string(),
                        json!(r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?),
                    );
                    obj.insert(
                        "title".to_string(),
                        json!(
                            r.try_get::<_, PgDomainWire<WorkTitle>>(1)
                                .map_err(TypeCacheCallError::Pg)?
                                .0
                                .as_base()
                        ),
                    );
                    obj.insert(
                        "status".to_string(),
                        json!(
                            r.try_get::<_, PgEnumWire<WorkItemStatus>>(2)
                                .map_err(TypeCacheCallError::Pg)?
                                .0
                                .as_pg_label()
                        ),
                    );
                    if let Some(assignee) = r
                        .try_get::<_, Option<PgDomainWire<AssigneeName>>>(3)
                        .map_err(TypeCacheCallError::Pg)?
                    {
                        obj.insert("assignee".to_string(), json!(assignee.0.as_base()));
                    }
                    obj.insert(
                        "priority".to_string(),
                        json!(r.try_get::<_, i16>(4).map_err(TypeCacheCallError::Pg)?),
                    );
                    obj.insert(
                        "ledger_seq".to_string(),
                        json!(r.try_get::<_, i64>(5).map_err(TypeCacheCallError::Pg)?),
                    );
                    items.push(Value::Object(obj));
                }
                Ok(Value::Array(items))
            }
            "desk.get_work_item" => {
                let id_str = req
                    .resource_key
                    .as_deref()
                    .or_else(|| req.params.get("work_item_id").and_then(Value::as_str))
                    .or_else(|| req.params.get("public_id").and_then(Value::as_str))
                    .ok_or_else(|| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            "Missing work_item_id parameter",
                            cid,
                        ))
                    })?;
                let id = Uuid::parse_str(id_str).map_err(|_| {
                    TypeCacheCallError::Other(SurfaceError::bad_request(
                        "Invalid work_item_id UUID",
                        cid,
                    ))
                })?;
                let row = tx
                    .query_opt(
                        "SELECT work_item_id, title, status, assignee, priority, ledger_seq \
                         FROM desk.get_work_item($1)",
                        &[&id],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let Some(r) = row else {
                    return Err(TypeCacheCallError::Other(SurfaceError::not_found(
                        format!("Work item {id} not found"),
                        cid,
                    )));
                };
                let mut obj = Map::new();
                obj.insert(
                    "work_item_id".to_string(),
                    json!(r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?),
                );
                obj.insert(
                    "title".to_string(),
                    json!(
                        r.try_get::<_, PgDomainWire<WorkTitle>>(1)
                            .map_err(TypeCacheCallError::Pg)?
                            .0
                            .as_base()
                    ),
                );
                obj.insert(
                    "status".to_string(),
                    json!(
                        r.try_get::<_, PgEnumWire<WorkItemStatus>>(2)
                            .map_err(TypeCacheCallError::Pg)?
                            .0
                            .as_pg_label()
                    ),
                );
                if let Some(assignee) = r
                    .try_get::<_, Option<PgDomainWire<AssigneeName>>>(3)
                    .map_err(TypeCacheCallError::Pg)?
                {
                    obj.insert("assignee".to_string(), json!(assignee.0.as_base()));
                }
                obj.insert(
                    "priority".to_string(),
                    json!(r.try_get::<_, i16>(4).map_err(TypeCacheCallError::Pg)?),
                );
                obj.insert(
                    "ledger_seq".to_string(),
                    json!(r.try_get::<_, i64>(5).map_err(TypeCacheCallError::Pg)?),
                );
                Ok(Value::Object(obj))
            }
            other => Err(TypeCacheCallError::Other(SurfaceError::not_found(
                format!("Unknown query contract '{other}'"),
                cid,
            ))),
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
    version_label: VersionLabel,
    manifest_toml: String,
    models_toml: String,
    #[serde(default)]
    forma_ir_sha256: String,
}

/// Verified in-memory Forma compilation result for `atelier.register_revision` (`0522` q4, `0527` q1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedFormaRevision {
    pub forma_ir_sha256: String,
    pub compiled_sql_units: usize,
    pub ast_projection: AstProjectionBundle,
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
) -> Result<(FormaIR, FormaPackage, String), FormaPreviewResult> {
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

    Ok((ir, pkg, computed_sha))
}

/// Parses, 3VL-lints, and compiles `manifest_toml` + `models_toml` in memory via `pgaaf-forma`,
/// returning a structured [`FormaPreviewResult`] without committing.
pub(crate) fn preview_atelier_revision_forma(
    manifest_toml: &str,
    models_toml: &str,
    expected_sha256: &str,
) -> FormaPreviewResult {
    match compile_and_check(manifest_toml, models_toml, expected_sha256) {
        Ok((_ir, pkg, computed_sha)) => FormaPreviewResult {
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
    let (ir, pkg, computed_sha) =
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
        ast_projection: extract_ast_projection(&ir),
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
        "atelier.list_ast_entities",
        "atelier.list_ast_columns",
        "atelier.list_ast_types",
        "atelier.list_ast_operations",
        "atelier.find_type_references",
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
    ) -> Result<Value, TypeCacheCallError<SurfaceError>> {
        match req.contract_id.as_str() {
            "atelier.create_project" => {
                let cmd: CreateProjectCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;
                let slice = CreateProjectSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                CreateProject::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| TypeCacheCallError::Other(Self::map_decide_err(error_catalog, e, cid)))?;
                let slug_wire = PgDomainWire(cmd.slug);
                let title_wire = PgDomainWire(cmd.title);
                let schema_wire = PgDomainWire(cmd.target_schema);
                let row = tx
                    .query_one(
                        "SELECT atelier.create_project($1, $2, $3, $4)",
                        &[
                            &req.idempotency_key.0,
                            &slug_wire,
                            &title_wire,
                            &schema_wire,
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                Ok(receipt_to_json(receipt.0))
            }
            "atelier.update_project_status" => {
                let cmd: UpdateProjectStatusCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;
                let slice = ModelProjectSlice {
                    tenant_id: auth.tenant_id,
                    app_instance_id: auth.app_instance_id,
                    internal_id: 0,
                    public_id: cmd.model_project_id,
                    slug: ProjectSlug::try_from("placeholder".to_string()).expect("valid slug"),
                    title: ProjectTitle::try_from("placeholder".to_string()).expect("valid title"),
                    target_schema: SchemaIdent::try_from("placeholder".to_string())
                        .expect("valid schema"),
                    status: ProjectStatus::Draft,
                    latest_ir_sha256: None,
                    ledger_seq: cmd.expected_ledger_seq,
                    created_by: auth.principal_id,
                };
                UpdateProjectStatus::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| TypeCacheCallError::Other(Self::map_decide_err(error_catalog, e, cid)))?;
                let status_wire = PgEnumWire(cmd.status);
                let row = tx
                    .query_one(
                        "SELECT atelier.update_project_status($1, $2, $3, $4)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.model_project_id,
                            &status_wire,
                            &cmd.expected_ledger_seq,
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                Ok(receipt_to_json(receipt.0))
            }
            "atelier.register_revision" => {
                let raw: RegisterRevisionPayload = serde_json::from_value(req.payload.clone())
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;

                // CRITICAL (0522 q4): Verify Forma IR, 3VL lint, and deterministic digest in
                // memory BEFORE pure Decide and BEFORE any PostgreSQL 19 commit.
                let verified = verify_atelier_revision_forma(
                    &raw.manifest_toml,
                    &raw.models_toml,
                    &raw.forma_ir_sha256,
                    cid,
                )
                .map_err(TypeCacheCallError::Other)?;
                let digest = Sha256Digest::from_hex(&verified.forma_ir_sha256).map_err(|e| {
                    TypeCacheCallError::Other(SurfaceError::bad_request(
                        format!("Invalid digest: {e}"),
                        cid,
                    ))
                })?;

                let cmd = RegisterRevisionCommand {
                    project_id: raw.project_id,
                    version_label: raw.version_label,
                    manifest_toml: raw.manifest_toml,
                    models_toml: raw.models_toml,
                    forma_ir_sha256: digest,
                };
                let slice = RegisterRevisionSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                RegisterRevision::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| TypeCacheCallError::Other(Self::map_decide_err(error_catalog, e, cid)))?;

                let version_wire = PgDomainWire(cmd.version_label);
                let sha_wire = PgWire(cmd.forma_ir_sha256);
                let row = tx
                    .query_one(
                        "SELECT atelier.register_revision($1, $2, $3, $4, $5, $6)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.project_id,
                            &version_wire,
                            &cmd.manifest_toml,
                            &cmd.models_toml,
                            &sha_wire,
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt_wire: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;

                // Materialize derived read-only SQL AST projections atomically in the same tx (`0527` q1).
                if !receipt_wire.0.replayed {
                    let ent_json = serde_json::to_value(&verified.ast_projection.entities)
                        .expect("serialize ast entities");
                    let col_json = serde_json::to_value(&verified.ast_projection.columns)
                        .expect("serialize ast columns");
                    let typ_json = serde_json::to_value(&verified.ast_projection.types)
                        .expect("serialize ast types");
                    let op_json = serde_json::to_value(&verified.ast_projection.operations)
                        .expect("serialize ast operations");
                    tx.query_one(
                        "SELECT atelier.project_revision_ast($1, $2, $3, $4, $5)",
                        &[
                            &receipt_wire.0.public_id,
                            &ent_json,
                            &col_json,
                            &typ_json,
                            &op_json,
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                }

                let mut receipt = receipt_to_json(receipt_wire.0);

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
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;
                let slice = PublishReleaseSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                PublishRelease::decide(&slice, cmd.clone(), decision_ctx)
                    .map_err(|e| TypeCacheCallError::Other(Self::map_decide_err(error_catalog, e, cid)))?;
                let active_wire = PgWire(cmd.active_during);
                let channel_wire = PgEnumWire(cmd.channel);
                let row = tx
                    .query_one(
                        "SELECT atelier.publish_release($1, $2, $3, $4, $5)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.project_id,
                            &cmd.revision_id,
                            &active_wire,
                            &channel_wire,
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                Ok(receipt_to_json(receipt.0))
            }
            other => Err(TypeCacheCallError::Other(SurfaceError::not_found(
                format!("Unknown command contract '{other}'"),
                cid,
            ))),
        }
    }

    async fn execute_query(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        _auth: &AuthContext,
        req: &QueryRequest,
        _error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<Value, TypeCacheCallError<SurfaceError>> {
        match req.contract_id.as_str() {
            "atelier.list_projects" => {
                let rows = tx
                    .query(
                        "SELECT project_id, slug, title, target_schema, status, latest_ir_sha256, ledger_seq \
                         FROM atelier.list_projects()",
                        &[],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    let mut obj = Map::new();
                    obj.insert(
                        "project_id".to_string(),
                        json!(r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?),
                    );
                    obj.insert(
                        "slug".to_string(),
                        json!(
                            r.try_get::<_, PgDomainWire<ProjectSlug>>(1)
                                .map_err(TypeCacheCallError::Pg)?
                                .0
                                .as_base()
                        ),
                    );
                    obj.insert(
                        "title".to_string(),
                        json!(
                            r.try_get::<_, PgDomainWire<ProjectTitle>>(2)
                                .map_err(TypeCacheCallError::Pg)?
                                .0
                                .as_base()
                        ),
                    );
                    obj.insert(
                        "target_schema".to_string(),
                        json!(
                            r.try_get::<_, PgDomainWire<SchemaIdent>>(3)
                                .map_err(TypeCacheCallError::Pg)?
                                .0
                                .as_base()
                        ),
                    );
                    obj.insert(
                        "status".to_string(),
                        json!(
                            r.try_get::<_, PgEnumWire<ProjectStatus>>(4)
                                .map_err(TypeCacheCallError::Pg)?
                                .0
                                .as_pg_label()
                        ),
                    );
                    if let Some(sha) = r
                        .try_get::<_, Option<PgWire<Sha256Digest>>>(5)
                        .map_err(TypeCacheCallError::Pg)?
                    {
                        obj.insert("latest_ir_sha256".to_string(), json!(sha.0.to_hex()));
                    }
                    obj.insert(
                        "ledger_seq".to_string(),
                        json!(r.try_get::<_, i64>(6).map_err(TypeCacheCallError::Pg)?),
                    );
                    items.push(Value::Object(obj));
                }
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
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            "Missing project_id parameter",
                            cid,
                        ))
                    })?;
                let id = Uuid::parse_str(id_str).map_err(|_| {
                    TypeCacheCallError::Other(SurfaceError::bad_request(
                        "Invalid project_id UUID",
                        cid,
                    ))
                })?;
                let row = tx
                    .query_opt(
                        "SELECT project_id, slug, title, target_schema, status, latest_ir_sha256, ledger_seq \
                         FROM atelier.get_project($1)",
                        &[&id],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let Some(r) = row else {
                    return Err(TypeCacheCallError::Other(SurfaceError::not_found(
                        format!("Project {id} not found"),
                        cid,
                    )));
                };
                let mut obj = Map::new();
                obj.insert(
                    "project_id".to_string(),
                    json!(r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?),
                );
                obj.insert(
                    "slug".to_string(),
                    json!(
                        r.try_get::<_, PgDomainWire<ProjectSlug>>(1)
                            .map_err(TypeCacheCallError::Pg)?
                            .0
                            .as_base()
                    ),
                );
                obj.insert(
                    "title".to_string(),
                    json!(
                        r.try_get::<_, PgDomainWire<ProjectTitle>>(2)
                            .map_err(TypeCacheCallError::Pg)?
                            .0
                            .as_base()
                    ),
                );
                obj.insert(
                    "target_schema".to_string(),
                    json!(
                        r.try_get::<_, PgDomainWire<SchemaIdent>>(3)
                            .map_err(TypeCacheCallError::Pg)?
                            .0
                            .as_base()
                    ),
                );
                obj.insert(
                    "status".to_string(),
                    json!(
                        r.try_get::<_, PgEnumWire<ProjectStatus>>(4)
                            .map_err(TypeCacheCallError::Pg)?
                            .0
                            .as_pg_label()
                    ),
                );
                if let Some(sha) = r
                    .try_get::<_, Option<PgWire<Sha256Digest>>>(5)
                    .map_err(TypeCacheCallError::Pg)?
                {
                    obj.insert("latest_ir_sha256".to_string(), json!(sha.0.to_hex()));
                }
                obj.insert(
                    "ledger_seq".to_string(),
                    json!(r.try_get::<_, i64>(6).map_err(TypeCacheCallError::Pg)?),
                );
                Ok(Value::Object(obj))
            }
            "atelier.list_revisions" => {
                let id_str = req
                    .resource_key
                    .as_deref()
                    .or_else(|| req.params.get("project_id").and_then(Value::as_str))
                    .or_else(|| req.params.get("p_project_id").and_then(Value::as_str))
                    .ok_or_else(|| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            "Missing project_id parameter",
                            cid,
                        ))
                    })?;
                let id = Uuid::parse_str(id_str).map_err(|_| {
                    TypeCacheCallError::Other(SurfaceError::bad_request(
                        "Invalid project_id UUID",
                        cid,
                    ))
                })?;
                let rows = tx
                    .query(
                        "SELECT revision_id, project_id, version_label, forma_ir_sha256, manifest_toml, models_toml \
                         FROM atelier.list_revisions($1)",
                        &[&id],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    items.push(json!({
                        "revision_id": r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?,
                        "project_id": r.try_get::<_, Uuid>(1).map_err(TypeCacheCallError::Pg)?,
                        "version_label": r.try_get::<_, PgDomainWire<VersionLabel>>(2).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "forma_ir_sha256": r.try_get::<_, PgWire<Sha256Digest>>(3).map_err(TypeCacheCallError::Pg)?.0.to_hex(),
                        "manifest_toml": r.try_get::<_, String>(4).map_err(TypeCacheCallError::Pg)?,
                        "models_toml": r.try_get::<_, String>(5).map_err(TypeCacheCallError::Pg)?,
                    }));
                }
                Ok(Value::Array(items))
            }
            "atelier.list_releases" => {
                let rows = tx
                    .query(
                        "SELECT release_id, project_id, revision_id, active_during, channel \
                         FROM atelier.list_releases()",
                        &[],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    items.push(json!({
                        "release_id": r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?,
                        "project_id": r.try_get::<_, Uuid>(1).map_err(TypeCacheCallError::Pg)?,
                        "revision_id": r.try_get::<_, Uuid>(2).map_err(TypeCacheCallError::Pg)?,
                        "active_during": r.try_get::<_, PgWire<PgTstzRange>>(3).map_err(TypeCacheCallError::Pg)?.0,
                        "channel": r.try_get::<_, PgEnumWire<ReleaseChannel>>(4).map_err(TypeCacheCallError::Pg)?.0.as_pg_label(),
                    }));
                }
                Ok(Value::Array(items))
            }
            "atelier.list_ast_entities" => {
                let rows = tx
                    .query(
                        "SELECT project_id, project_slug, target_schema, revision_id, version_label, \
                                entity_name, aggregate_head, has_temporal_key, has_ledger, column_count \
                         FROM atelier.list_ast_entities()",
                        &[],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    items.push(json!({
                        "project_id": r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?,
                        "project_slug": r.try_get::<_, PgDomainWire<ProjectSlug>>(1).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "target_schema": r.try_get::<_, PgDomainWire<SchemaIdent>>(2).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "revision_id": r.try_get::<_, Uuid>(3).map_err(TypeCacheCallError::Pg)?,
                        "version_label": r.try_get::<_, PgDomainWire<VersionLabel>>(4).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "entity_name": r.try_get::<_, PgDomainWire<SchemaIdent>>(5).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "aggregate_head": r.try_get::<_, bool>(6).map_err(TypeCacheCallError::Pg)?,
                        "has_temporal_key": r.try_get::<_, bool>(7).map_err(TypeCacheCallError::Pg)?,
                        "has_ledger": r.try_get::<_, bool>(8).map_err(TypeCacheCallError::Pg)?,
                        "column_count": r.try_get::<_, i32>(9).map_err(TypeCacheCallError::Pg)?,
                    }));
                }
                Ok(Value::Array(items))
            }
            "atelier.list_ast_columns" => {
                let id_str = req
                    .resource_key
                    .as_deref()
                    .or_else(|| req.params.get("revision_id").and_then(Value::as_str))
                    .ok_or_else(|| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            "Missing revision_id parameter",
                            cid,
                        ))
                    })?;
                let id = Uuid::parse_str(id_str).map_err(|_| {
                    TypeCacheCallError::Other(SurfaceError::bad_request(
                        "Invalid revision_id UUID",
                        cid,
                    ))
                })?;
                let rows = tx
                    .query(
                        "SELECT project_slug, target_schema, entity_name, column_name, \
                                type_kind, type_ref, has_default \
                         FROM atelier.list_ast_columns($1)",
                        &[&id],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    items.push(json!({
                        "project_slug": r.try_get::<_, PgDomainWire<ProjectSlug>>(0).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "target_schema": r.try_get::<_, PgDomainWire<SchemaIdent>>(1).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "entity_name": r.try_get::<_, PgDomainWire<SchemaIdent>>(2).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "column_name": r.try_get::<_, PgDomainWire<SchemaIdent>>(3).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "type_kind": r.try_get::<_, PgEnumWire<AstTypeKind>>(4).map_err(TypeCacheCallError::Pg)?.0.as_pg_label(),
                        "type_ref": r.try_get::<_, String>(5).map_err(TypeCacheCallError::Pg)?,
                        "has_default": r.try_get::<_, bool>(6).map_err(TypeCacheCallError::Pg)?,
                    }));
                }
                Ok(Value::Array(items))
            }
            "atelier.list_ast_types" => {
                let rows = tx
                    .query(
                        "SELECT project_id, project_slug, target_schema, revision_id, \
                                type_name, type_kind, base_type, detail_summary \
                         FROM atelier.list_ast_types()",
                        &[],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    items.push(json!({
                        "project_id": r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?,
                        "project_slug": r.try_get::<_, PgDomainWire<ProjectSlug>>(1).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "target_schema": r.try_get::<_, PgDomainWire<SchemaIdent>>(2).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "revision_id": r.try_get::<_, Uuid>(3).map_err(TypeCacheCallError::Pg)?,
                        "type_name": r.try_get::<_, PgDomainWire<SchemaIdent>>(4).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "type_kind": r.try_get::<_, PgEnumWire<AstTypeKind>>(5).map_err(TypeCacheCallError::Pg)?.0.as_pg_label(),
                        "base_type": r.try_get::<_, String>(6).map_err(TypeCacheCallError::Pg)?,
                        "detail_summary": r.try_get::<_, String>(7).map_err(TypeCacheCallError::Pg)?,
                    }));
                }
                Ok(Value::Array(items))
            }
            "atelier.list_ast_operations" => {
                let rows = tx
                    .query(
                        "SELECT project_id, project_slug, target_schema, revision_id, \
                                operation_name, operation_kind, target_entity, mcp_tier \
                         FROM atelier.list_ast_operations()",
                        &[],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    items.push(json!({
                        "project_id": r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?,
                        "project_slug": r.try_get::<_, PgDomainWire<ProjectSlug>>(1).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "target_schema": r.try_get::<_, PgDomainWire<SchemaIdent>>(2).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "revision_id": r.try_get::<_, Uuid>(3).map_err(TypeCacheCallError::Pg)?,
                        "operation_name": r.try_get::<_, PgDomainWire<SchemaIdent>>(4).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "operation_kind": r.try_get::<_, PgEnumWire<AstOperationKind>>(5).map_err(TypeCacheCallError::Pg)?.0.as_pg_label(),
                        "target_entity": r.try_get::<_, String>(6).map_err(TypeCacheCallError::Pg)?,
                        "mcp_tier": r.try_get::<_, String>(7).map_err(TypeCacheCallError::Pg)?,
                    }));
                }
                Ok(Value::Array(items))
            }
            "atelier.find_type_references" => {
                let raw_ref = req
                    .params
                    .get("type_ref")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            "Missing type_ref parameter",
                            cid,
                        ))
                    })?;
                let type_ref_val = TypeRefQuery::try_from(raw_ref.to_string()).map_err(|e| {
                    TypeCacheCallError::Other(SurfaceError::bad_request(
                        format!("Invalid type_ref parameter: {e}"),
                        cid,
                    ))
                })?;
                let type_ref_wire = PgDomainWire(type_ref_val);
                let rows = tx
                    .query(
                        "SELECT project_id, project_slug, target_schema, revision_id, version_label, \
                                entity_name, column_name, type_kind \
                         FROM atelier.find_type_references($1)",
                        &[&type_ref_wire],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    items.push(json!({
                        "project_id": r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?,
                        "project_slug": r.try_get::<_, PgDomainWire<ProjectSlug>>(1).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "target_schema": r.try_get::<_, PgDomainWire<SchemaIdent>>(2).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "revision_id": r.try_get::<_, Uuid>(3).map_err(TypeCacheCallError::Pg)?,
                        "version_label": r.try_get::<_, PgDomainWire<VersionLabel>>(4).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "entity_name": r.try_get::<_, PgDomainWire<SchemaIdent>>(5).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "column_name": r.try_get::<_, PgDomainWire<SchemaIdent>>(6).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "type_kind": r.try_get::<_, PgEnumWire<AstTypeKind>>(7).map_err(TypeCacheCallError::Pg)?.0.as_pg_label(),
                    }));
                }
                Ok(Value::Array(items))
            }
            other => Err(TypeCacheCallError::Other(SurfaceError::not_found(
                format!("Unknown query contract '{other}'"),
                cid,
            ))),
        }
    }
}

// ---------------------------------------------------------------------------
// 3. B3ZL DomainModule (`b3zl`) lives in `registry/b3zl.rs`.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_decision_b3zl::generated::FORMA_IR_SHA256 as B3ZL_IR_SHA256;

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
            "ORDER BY b.created_at DESC",
            "LEFT JOIN b3zl.lattice_link l ON l.source_bead_id = b.public_id ORDER BY b.created_at DESC",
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
            "ORDER BY b.created_at DESC",
            "LEFT JOIN b3zl.lattice_link l ON l.source_bead_id = b.public_id ORDER BY b.created_at DESC",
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
