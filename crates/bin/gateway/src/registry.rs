mod atelier;
mod b3zl;

pub use atelier::{AtelierDomainModule, VerifiedFormaRevision, verify_atelier_revision_forma};
pub(crate) use atelier::preview_atelier_revision_forma;
pub use b3zl::B3zlDomainModule;

use async_trait::async_trait;
use pgaaf_core_axioms::{
    CommandReceiptV1, DecisionContext, PgDomainValue, PgEnumLabel, PureDecide, Uuid,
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
use pgaaf_foundation::{
    AuthContext, CommandRequest, ConflictContext, ErrorCatalogEntry, QueryRequest, SurfaceError,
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

    async fn fetch_server_head(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        entity_key: &str,
    ) -> Result<Option<Value>, tokio_postgres::Error>;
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

    pub(crate) fn map_decide_err(
        error_catalog: &[ErrorCatalogEntry],
        err: LedgerDeskError,
        entity_key: Option<String>,
        server_head: Option<Value>,
        cid: &str,
    ) -> SurfaceError {
        match err {
            LedgerDeskError::PreconditionMismatch { expected, actual } => {
                let mut problem = resolve_sqlstate(error_catalog, "P0009", cid);
                problem.conflict = Some(ConflictContext {
                    entity_key: entity_key.unwrap_or_default(),
                    expected_ledger_seq: expected,
                    actual_ledger_seq: actual,
                    server_head,
                });
                SurfaceError::from_problem(problem)
            }
            _ => map_sqlstate(error_catalog, "P0001", cid),
        }
    }

    fn work_item_row_to_json(r: &tokio_postgres::Row) -> Result<Value, tokio_postgres::Error> {
        let mut obj = Map::new();
        obj.insert("work_item_id".to_string(), json!(r.try_get::<_, Uuid>(0)?));
        obj.insert(
            "title".to_string(),
            json!(r.try_get::<_, PgDomainWire<WorkTitle>>(1)?.0.as_base()),
        );
        obj.insert(
            "status".to_string(),
            json!(r.try_get::<_, PgEnumWire<WorkItemStatus>>(2)?.0.as_pg_label()),
        );
        if let Some(assignee) = r.try_get::<_, Option<PgDomainWire<AssigneeName>>>(3)? {
            obj.insert("assignee".to_string(), json!(assignee.0.as_base()));
        }
        obj.insert("priority".to_string(), json!(r.try_get::<_, i16>(4)?));
        obj.insert("ledger_seq".to_string(), json!(r.try_get::<_, i64>(5)?));
        Ok(Value::Object(obj))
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
                CreateWorkItem::decide(&slice, cmd.clone(), decision_ctx).map_err(|e| {
                    TypeCacheCallError::Other(Self::map_decide_err(
                        error_catalog,
                        e,
                        None,
                        None,
                        cid,
                    ))
                })?;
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
                AssignWorkItem::decide(&slice, cmd.clone(), decision_ctx).map_err(|e| {
                    TypeCacheCallError::Other(Self::map_decide_err(
                        error_catalog,
                        e,
                        Some(format!("desk.work_item:{}", cmd.work_item_id)),
                        None,
                        cid,
                    ))
                })?;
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
                UnassignWorkItem::decide(&slice, cmd.clone(), decision_ctx).map_err(|e| {
                    TypeCacheCallError::Other(Self::map_decide_err(
                        error_catalog,
                        e,
                        Some(format!("desk.work_item:{}", cmd.work_item_id)),
                        None,
                        cid,
                    ))
                })?;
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
                ReserveSlot::decide(&slice, cmd.clone(), decision_ctx).map_err(|e| {
                    TypeCacheCallError::Other(Self::map_decide_err(
                        error_catalog,
                        e,
                        None,
                        None,
                        cid,
                    ))
                })?;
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
                Self::work_item_row_to_json(&r).map_err(TypeCacheCallError::Pg)
            }
            other => Err(TypeCacheCallError::Other(SurfaceError::not_found(
                format!("Unknown query contract '{other}'"),
                cid,
            ))),
        }
    }

    async fn fetch_server_head(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        entity_key: &str,
    ) -> Result<Option<Value>, tokio_postgres::Error> {
        let Some(id_str) = entity_key.strip_prefix("desk.work_item:") else {
            return Ok(None);
        };
        let Ok(id) = Uuid::parse_str(id_str) else {
            return Ok(None);
        };
        let row = tx
            .query_opt(
                "SELECT work_item_id, title, status, assignee, priority, ledger_seq \
                 FROM desk.get_work_item($1)",
                &[&id],
            )
            .await?;
        row.as_ref().map(Self::work_item_row_to_json).transpose()
    }
}

/// Role-matching predicate shared by `PgGatewayBackend::verify_contract_roles` and
/// `PgGatewayBackend::subscribe_events`.
pub(crate) fn roles_allow(required_roles: &[String], caller_roles: &[String]) -> bool {
    required_roles.is_empty() || required_roles.iter().any(|r| caller_roles.contains(r))
}

// ---------------------------------------------------------------------------
// 2. Atelier DomainModule (`atelier`) lives in `registry/atelier.rs`.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// 3. B3ZL DomainModule (`b3zl`) lives in `registry/b3zl.rs`.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_decision_atelier::AtelierError;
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

    #[test]
    fn map_decide_err_populates_conflict_context_across_all_modules() {
        use pgaaf_decision_b3zl::B3zlError;
        use pgaaf_decision_b3zl::generated::RelationKind;

        let catalog = vec![
            ErrorCatalogEntry {
                sqlstate: "P0009".to_string(),
                error_code: "PRECONDITION_CONFLICT".to_string(),
                http_status: 409,
                cli_exit_code: 75,
                mcp_is_error: true,
                retryable: true,
                problem_type_uri: "urn:pgaaf:error:precondition-conflict".to_string(),
                title: "Precondition Conflict".to_string(),
            },
            ErrorCatalogEntry {
                sqlstate: "P0001".to_string(),
                error_code: "DOMAIN_VIOLATION".to_string(),
                http_status: 422,
                cli_exit_code: 65,
                mcp_is_error: true,
                retryable: false,
                problem_type_uri: "urn:pgaaf:error:domain-violation".to_string(),
                title: "Domain Violation".to_string(),
            },
            ErrorCatalogEntry {
                sqlstate: "23505".to_string(),
                error_code: "UNIQUE_VIOLATION".to_string(),
                http_status: 409,
                cli_exit_code: 75,
                mcp_is_error: true,
                retryable: false,
                problem_type_uri: "urn:pgaaf:error:unique-violation".to_string(),
                title: "Unique Violation".to_string(),
            },
        ];

        let head = json!({ "work_item_id": "00000000-0000-0000-0000-000000000001", "ledger_seq": 5 });
        let desk_err = LedgerDeskDomainModule::map_decide_err(
            &catalog,
            LedgerDeskError::PreconditionMismatch {
                expected: 3,
                actual: 5,
            },
            Some("desk.work_item:00000000-0000-0000-0000-000000000001".to_string()),
            Some(head.clone()),
            "cid-desk",
        );
        assert_eq!(desk_err.problem.status, 409);
        assert_eq!(
            desk_err.problem.r#type,
            "urn:pgaaf:error:precondition-conflict"
        );
        assert_eq!(
            desk_err.problem.conflict,
            Some(ConflictContext {
                entity_key: "desk.work_item:00000000-0000-0000-0000-000000000001".to_string(),
                expected_ledger_seq: 3,
                actual_ledger_seq: 5,
                server_head: Some(head),
            })
        );

        let desk_non_conflict = LedgerDeskDomainModule::map_decide_err(
            &catalog,
            LedgerDeskError::EmptyHolder,
            None,
            None,
            "cid-desk-2",
        );
        assert_eq!(desk_non_conflict.problem.status, 422);
        assert!(desk_non_conflict.problem.conflict.is_none());

        let atelier_head = json!({ "project_id": "00000000-0000-0000-0000-000000000002", "ledger_seq": 4 });
        let atelier_err = AtelierDomainModule::map_decide_err(
            &catalog,
            AtelierError::PreconditionMismatch {
                expected: 2,
                actual: 4,
            },
            Some("atelier.model_project:00000000-0000-0000-0000-000000000002".to_string()),
            Some(atelier_head.clone()),
            "cid-atelier",
        );
        assert_eq!(
            atelier_err.problem.conflict,
            Some(ConflictContext {
                entity_key: "atelier.model_project:00000000-0000-0000-0000-000000000002"
                    .to_string(),
                expected_ledger_seq: 2,
                actual_ledger_seq: 4,
                server_head: Some(atelier_head),
            })
        );

        let b3zl_err = B3zlDomainModule::map_decide_err(
            &catalog,
            B3zlError::PreconditionMismatch {
                expected: 1,
                actual: 2,
            },
            Some("b3zl.bead:00000000-0000-0000-0000-000000000003".to_string()),
            None,
            "cid-b3zl",
        );
        assert_eq!(
            b3zl_err.problem.conflict,
            Some(ConflictContext {
                entity_key: "b3zl.bead:00000000-0000-0000-0000-000000000003".to_string(),
                expected_ledger_seq: 1,
                actual_ledger_seq: 2,
                server_head: None,
            })
        );

        let b3zl_dup = B3zlDomainModule::map_decide_err(
            &catalog,
            B3zlError::DuplicateLink {
                source_bead_id: Uuid::nil(),
                target_bead_id: Uuid::nil(),
                relation: RelationKind::DependsOn,
            },
            None,
            None,
            "cid-b3zl-dup",
        );
        assert_eq!(b3zl_dup.problem.r#type, "urn:pgaaf:error:unique-violation");
        assert!(b3zl_dup.problem.conflict.is_none());
    }
}
