use super::{DomainModule, map_sqlstate, receipt_to_json};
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
use pgaaf_forma::{AstProjectionBundle, FormaIR, FormaPackage, extract_ast_projection};
use pgaaf_foundation::{
    AuthContext, CommandRequest, ConflictContext, ErrorCatalogEntry, FormaPreviewResult,
    QueryRequest, SurfaceError, resolve_sqlstate,
};
use pgaaf_strata::tokio_postgres;
use pgaaf_strata::{PgDomainWire, PgEnumWire, PgWire, TypeCacheCallError};
use serde::Deserialize;
use serde_json::{Map, Value, json};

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

    pub(crate) fn map_decide_err(
        error_catalog: &[ErrorCatalogEntry],
        err: AtelierError,
        entity_key: Option<String>,
        server_head: Option<Value>,
        cid: &str,
    ) -> SurfaceError {
        match err {
            AtelierError::PreconditionMismatch { expected, actual } => {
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

    fn project_row_to_json(r: &tokio_postgres::Row) -> Result<Value, tokio_postgres::Error> {
        let mut obj = Map::new();
        obj.insert("project_id".to_string(), json!(r.try_get::<_, Uuid>(0)?));
        obj.insert(
            "slug".to_string(),
            json!(r.try_get::<_, PgDomainWire<ProjectSlug>>(1)?.0.as_base()),
        );
        obj.insert(
            "title".to_string(),
            json!(r.try_get::<_, PgDomainWire<ProjectTitle>>(2)?.0.as_base()),
        );
        obj.insert(
            "target_schema".to_string(),
            json!(r.try_get::<_, PgDomainWire<SchemaIdent>>(3)?.0.as_base()),
        );
        obj.insert(
            "status".to_string(),
            json!(r.try_get::<_, PgEnumWire<ProjectStatus>>(4)?.0.as_pg_label()),
        );
        if let Some(sha) = r.try_get::<_, Option<PgWire<Sha256Digest>>>(5)? {
            obj.insert("latest_ir_sha256".to_string(), json!(sha.0.to_hex()));
        }
        obj.insert("ledger_seq".to_string(), json!(r.try_get::<_, i64>(6)?));
        Ok(Value::Object(obj))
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
                CreateProject::decide(&slice, cmd.clone(), decision_ctx).map_err(|e| {
                    TypeCacheCallError::Other(Self::map_decide_err(
                        error_catalog,
                        e,
                        None,
                        None,
                        cid,
                    ))
                })?;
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
                UpdateProjectStatus::decide(&slice, cmd.clone(), decision_ctx).map_err(|e| {
                    TypeCacheCallError::Other(Self::map_decide_err(
                        error_catalog,
                        e,
                        Some(format!("atelier.model_project:{}", cmd.model_project_id)),
                        None,
                        cid,
                    ))
                })?;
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
                RegisterRevision::decide(&slice, cmd.clone(), decision_ctx).map_err(|e| {
                    TypeCacheCallError::Other(Self::map_decide_err(
                        error_catalog,
                        e,
                        None,
                        None,
                        cid,
                    ))
                })?;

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
                PublishRelease::decide(&slice, cmd.clone(), decision_ctx).map_err(|e| {
                    TypeCacheCallError::Other(Self::map_decide_err(
                        error_catalog,
                        e,
                        None,
                        None,
                        cid,
                    ))
                })?;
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
                Self::project_row_to_json(&r).map_err(TypeCacheCallError::Pg)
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

    async fn fetch_server_head(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        entity_key: &str,
    ) -> Result<Option<Value>, tokio_postgres::Error> {
        let Some(id_str) = entity_key.strip_prefix("atelier.model_project:") else {
            return Ok(None);
        };
        let Ok(id) = Uuid::parse_str(id_str) else {
            return Ok(None);
        };
        let row = tx
            .query_opt(
                "SELECT project_id, slug, title, target_schema, status, latest_ir_sha256, ledger_seq \
                 FROM atelier.get_project($1)",
                &[&id],
            )
            .await?;
        row.as_ref().map(Self::project_row_to_json).transpose()
    }
}
