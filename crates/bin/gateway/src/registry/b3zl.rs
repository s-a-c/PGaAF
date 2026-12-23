use super::{DomainModule, map_sqlstate, receipt_to_json};
use async_trait::async_trait;
use pgaaf_core_axioms::{
    CommandReceiptV1, DecisionContext, PgDomainValue, PgEnumLabel, PgTstzRange, PureDecide, Uuid,
};
use pgaaf_decision_b3zl::generated::{
    BeadLabel, BeadSlice, BeadState, ClearBeadOwnerCommand, CreateBeadCommand,
    FORMA_IR_SHA256 as B3ZL_IR_SHA256, FORMA_SCHEMA_NAME as B3ZL_SCHEMA_NAME, LinkBeadsCommand,
    OwnerName, RelationKind, ScheduleWarpCommand, ScheduleWarpLinkCommand, SearchQuery,
    TransitionBeadCommand,
};
use pgaaf_decision_b3zl::{
    B3zlError, ClearBeadOwner, CreateBead, CreateBeadSlice, LinkBeads, LinkBeadsSlice,
    ScheduleWarp, ScheduleWarpLink, ScheduleWarpLinkSlice, ScheduleWarpSlice, TransitionBead,
};
use pgaaf_foundation::{
    AuthContext, CommandRequest, ConflictContext, ErrorCatalogEntry, QueryRequest, SurfaceError,
    resolve_sqlstate,
};
use pgaaf_strata::tokio_postgres;
use pgaaf_strata::{PgDomainWire, PgEnumWire, PgWire, TypeCacheCallError};
use serde_json::{Map, Value, json};

pub struct B3zlDomainModule;

impl B3zlDomainModule {
    const SCOPES: &'static [&'static str] = &["b3zl_viewer", "b3zl_operator"];
    const COMMANDS: &'static [&'static str] = &[
        "b3zl.create_bead",
        "b3zl.transition_bead",
        "b3zl.clear_bead_owner",
        "b3zl.link_beads",
        "b3zl.schedule_warp",
        "b3zl.schedule_warp_link",
    ];
    const QUERIES: &'static [&'static str] = &[
        "b3zl.list_beads",
        "b3zl.get_bead",
        "b3zl.list_links",
        "b3zl.list_warp_links",
        "b3zl.search_beads",
        "b3zl.list_reachable_beads",
    ];
    const EVENTS: &'static [&'static str] = &[
        "b3zl.event_bead_created",
        "b3zl.event_bead_transitioned",
        "b3zl.event_beads_linked",
    ];

    pub(crate) fn map_decide_err(
        error_catalog: &[ErrorCatalogEntry],
        err: B3zlError,
        entity_key: Option<String>,
        server_head: Option<Value>,
        cid: &str,
    ) -> SurfaceError {
        match err {
            B3zlError::PreconditionMismatch { expected, actual } => {
                let mut problem = resolve_sqlstate(error_catalog, "P0009", cid);
                problem.conflict = Some(ConflictContext {
                    entity_key: entity_key.unwrap_or_default(),
                    expected_ledger_seq: expected,
                    actual_ledger_seq: actual,
                    server_head,
                });
                SurfaceError::from_problem(problem)
            }
            B3zlError::DuplicateLink { .. } => map_sqlstate(error_catalog, "23505", cid),
            _ => map_sqlstate(error_catalog, "P0001", cid),
        }
    }

    fn bead_row_to_json(r: &tokio_postgres::Row) -> Result<Value, tokio_postgres::Error> {
        let mut obj = Map::new();
        obj.insert("bead_id".to_string(), json!(r.try_get::<_, Uuid>(0)?));
        obj.insert(
            "label".to_string(),
            json!(r.try_get::<_, PgDomainWire<BeadLabel>>(1)?.0.as_base()),
        );
        obj.insert(
            "state".to_string(),
            json!(r.try_get::<_, PgEnumWire<BeadState>>(2)?.0.as_pg_label()),
        );
        if let Some(owner) = r.try_get::<_, Option<PgDomainWire<OwnerName>>>(3)? {
            obj.insert("owner".to_string(), json!(owner.0.as_base()));
        }
        obj.insert("ledger_seq".to_string(), json!(r.try_get::<_, i64>(4)?));
        Ok(Value::Object(obj))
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
    ) -> Result<Value, TypeCacheCallError<SurfaceError>> {
        match req.contract_id.as_str() {
            "b3zl.create_bead" => {
                let cmd: CreateBeadCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;
                let slice = CreateBeadSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                CreateBead::decide(&slice, cmd.clone(), decision_ctx).map_err(|e| {
                    TypeCacheCallError::Other(Self::map_decide_err(
                        error_catalog,
                        e,
                        None,
                        None,
                        cid,
                    ))
                })?;
                let label_wire = PgDomainWire(cmd.label);
                let owner_wire = PgDomainWire(cmd.owner);
                let row = tx
                    .query_one(
                        "SELECT b3zl.create_bead($1, $2, $3)",
                        &[&req.idempotency_key.0, &label_wire, &owner_wire],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                Ok(receipt_to_json(receipt.0))
            }
            "b3zl.transition_bead" => {
                let cmd: TransitionBeadCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;
                let slice = BeadSlice {
                    tenant_id: auth.tenant_id,
                    app_instance_id: auth.app_instance_id,
                    internal_id: 0,
                    public_id: cmd.bead_id,
                    label: BeadLabel::try_from("placeholder".to_string()).expect("valid label"),
                    state: BeadState::Open,
                    owner: None,
                    ledger_seq: cmd.expected_ledger_seq,
                    created_by: auth.principal_id,
                };
                TransitionBead::decide(&slice, cmd.clone(), decision_ctx).map_err(|e| {
                    TypeCacheCallError::Other(Self::map_decide_err(
                        error_catalog,
                        e,
                        Some(format!("b3zl.bead:{}", cmd.bead_id)),
                        None,
                        cid,
                    ))
                })?;
                let state_wire = PgEnumWire(cmd.state);
                let owner_wire = PgDomainWire(cmd.owner);
                let row = tx
                    .query_one(
                        "SELECT b3zl.transition_bead($1, $2, $3, $4, $5)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.bead_id,
                            &state_wire,
                            &owner_wire,
                            &cmd.expected_ledger_seq,
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                Ok(receipt_to_json(receipt.0))
            }
            "b3zl.clear_bead_owner" => {
                let cmd: ClearBeadOwnerCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;
                let slice = BeadSlice {
                    tenant_id: auth.tenant_id,
                    app_instance_id: auth.app_instance_id,
                    internal_id: 0,
                    public_id: cmd.bead_id,
                    label: BeadLabel::try_from("placeholder".to_string()).expect("valid label"),
                    state: BeadState::Open,
                    owner: None,
                    ledger_seq: cmd.expected_ledger_seq,
                    created_by: auth.principal_id,
                };
                ClearBeadOwner::decide(&slice, cmd.clone(), decision_ctx).map_err(|e| {
                    TypeCacheCallError::Other(Self::map_decide_err(
                        error_catalog,
                        e,
                        Some(format!("b3zl.bead:{}", cmd.bead_id)),
                        None,
                        cid,
                    ))
                })?;
                let row = tx
                    .query_one(
                        "SELECT b3zl.clear_bead_owner($1, $2, $3)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.bead_id,
                            &cmd.expected_ledger_seq,
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                Ok(receipt_to_json(receipt.0))
            }
            "b3zl.link_beads" => {
                let cmd: LinkBeadsCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;
                let edge_rows = tx
                    .query(
                        "SELECT source_bead_id, target_bead_id, relation FROM b3zl.list_links()",
                        &[],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut existing_edges = Vec::with_capacity(edge_rows.len());
                for r in edge_rows {
                    let src: Uuid = r.try_get(0).map_err(TypeCacheCallError::Pg)?;
                    let dst: Uuid = r.try_get(1).map_err(TypeCacheCallError::Pg)?;
                    let rel: PgEnumWire<RelationKind> =
                        r.try_get(2).map_err(TypeCacheCallError::Pg)?;
                    existing_edges.push((src, dst, rel.0));
                }
                let slice = LinkBeadsSlice {
                    proposed_public_id: Uuid::now_v7(),
                    existing_edges,
                    proofs: vec![],
                };
                match LinkBeads::decide(&slice, cmd.clone(), decision_ctx) {
                    Ok(_) | Err(B3zlError::DuplicateLink { .. }) => {}
                    Err(e) => {
                        return Err(TypeCacheCallError::Other(Self::map_decide_err(
                            error_catalog,
                            e,
                            None,
                            None,
                            cid,
                        )));
                    }
                }
                let rel_wire = PgEnumWire(cmd.relation);
                let row = tx
                    .query_one(
                        "SELECT b3zl.link_beads($1, $2, $3, $4)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.source_bead_id,
                            &cmd.target_bead_id,
                            &rel_wire,
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                Ok(receipt_to_json(receipt.0))
            }
            "b3zl.schedule_warp_link" => {
                let cmd: ScheduleWarpLinkCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;
                let slice = ScheduleWarpLinkSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                ScheduleWarpLink::decide(&slice, cmd.clone(), decision_ctx).map_err(|e| {
                    TypeCacheCallError::Other(Self::map_decide_err(
                        error_catalog,
                        e,
                        None,
                        None,
                        cid,
                    ))
                })?;
                let rel_wire = PgEnumWire(cmd.relation);
                let valid_wire = PgWire(cmd.valid_during);
                let row = tx
                    .query_one(
                        "SELECT b3zl.schedule_warp_link($1, $2, $3, $4, $5)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.source_bead_id,
                            &cmd.target_bead_id,
                            &rel_wire,
                            &valid_wire,
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                Ok(receipt_to_json(receipt.0))
            }
            "b3zl.schedule_warp" => {
                let cmd: ScheduleWarpCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            format!("Invalid payload: {e}"),
                            cid,
                        ))
                    })?;
                let slice = ScheduleWarpSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                ScheduleWarp::decide(&slice, cmd.clone(), decision_ctx).map_err(|e| {
                    TypeCacheCallError::Other(Self::map_decide_err(
                        error_catalog,
                        e,
                        None,
                        None,
                        cid,
                    ))
                })?;
                let sched_wire = PgWire(cmd.scheduled_during);
                let strand_wire = PgEnumWire(cmd.strand);
                let row = tx
                    .query_one(
                        "SELECT b3zl.schedule_warp($1, $2, $3, $4)",
                        &[
                            &req.idempotency_key.0,
                            &cmd.bead_id,
                            &sched_wire,
                            &strand_wire,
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
            "b3zl.list_beads" => {
                let rows = tx
                    .query(
                        "SELECT bead_id, label, state, owner, ledger_seq \
                         FROM b3zl.list_beads()",
                        &[],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    let mut obj = Map::new();
                    obj.insert(
                        "bead_id".to_string(),
                        json!(r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?),
                    );
                    obj.insert(
                        "label".to_string(),
                        json!(
                            r.try_get::<_, PgDomainWire<BeadLabel>>(1)
                                .map_err(TypeCacheCallError::Pg)?
                                .0
                                .as_base()
                        ),
                    );
                    obj.insert(
                        "state".to_string(),
                        json!(
                            r.try_get::<_, PgEnumWire<BeadState>>(2)
                                .map_err(TypeCacheCallError::Pg)?
                                .0
                                .as_pg_label()
                        ),
                    );
                    if let Some(owner) = r
                        .try_get::<_, Option<PgDomainWire<OwnerName>>>(3)
                        .map_err(TypeCacheCallError::Pg)?
                    {
                        obj.insert("owner".to_string(), json!(owner.0.as_base()));
                    }
                    obj.insert(
                        "ledger_seq".to_string(),
                        json!(r.try_get::<_, i64>(4).map_err(TypeCacheCallError::Pg)?),
                    );
                    items.push(Value::Object(obj));
                }
                Ok(Value::Array(items))
            }
            "b3zl.get_bead" => {
                let id_str = req
                    .resource_key
                    .as_deref()
                    .or_else(|| req.params.get("bead_id").and_then(Value::as_str))
                    .or_else(|| req.params.get("public_id").and_then(Value::as_str))
                    .ok_or_else(|| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            "Missing bead_id parameter",
                            cid,
                        ))
                    })?;
                let id = Uuid::parse_str(id_str).map_err(|_| {
                    TypeCacheCallError::Other(SurfaceError::bad_request(
                        "Invalid bead_id UUID",
                        cid,
                    ))
                })?;
                let row = tx
                    .query_opt(
                        "SELECT bead_id, label, state, owner, ledger_seq \
                         FROM b3zl.get_bead($1)",
                        &[&id],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let Some(r) = row else {
                    return Err(TypeCacheCallError::Other(SurfaceError::not_found(
                        format!("Bead {id} not found"),
                        cid,
                    )));
                };
                Self::bead_row_to_json(&r).map_err(TypeCacheCallError::Pg)
            }
            "b3zl.list_links" => {
                let rows = tx
                    .query(
                        "SELECT link_id, source_bead_id, target_bead_id, relation \
                         FROM b3zl.list_links()",
                        &[],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    items.push(json!({
                        "link_id": r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?,
                        "source_bead_id": r.try_get::<_, Uuid>(1).map_err(TypeCacheCallError::Pg)?,
                        "target_bead_id": r.try_get::<_, Uuid>(2).map_err(TypeCacheCallError::Pg)?,
                        "relation": r.try_get::<_, PgEnumWire<RelationKind>>(3).map_err(TypeCacheCallError::Pg)?.0.as_pg_label(),
                    }));
                }
                Ok(Value::Array(items))
            }
            "b3zl.list_warp_links" => {
                let rows = tx
                    .query(
                        "SELECT warp_link_id, source_bead_id, target_bead_id, relation, valid_during \
                         FROM b3zl.list_warp_links()",
                        &[],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    items.push(json!({
                        "warp_link_id": r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?,
                        "source_bead_id": r.try_get::<_, Uuid>(1).map_err(TypeCacheCallError::Pg)?,
                        "target_bead_id": r.try_get::<_, Uuid>(2).map_err(TypeCacheCallError::Pg)?,
                        "relation": r.try_get::<_, PgEnumWire<RelationKind>>(3).map_err(TypeCacheCallError::Pg)?.0.as_pg_label(),
                        "valid_during": r.try_get::<_, PgWire<PgTstzRange>>(4).map_err(TypeCacheCallError::Pg)?.0,
                    }));
                }
                Ok(Value::Array(items))
            }
            "b3zl.search_beads" => {
                let raw_q = req
                    .params
                    .get("query")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            "Missing query parameter",
                            cid,
                        ))
                    })?;
                let query_val = SearchQuery::try_from(raw_q.to_string()).map_err(|e| {
                    TypeCacheCallError::Other(SurfaceError::bad_request(
                        format!("Invalid query parameter: {e}"),
                        cid,
                    ))
                })?;
                let min_sim: f32 = req
                    .params
                    .get("min_similarity")
                    .and_then(|v| {
                        v.as_f64()
                            .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
                    })
                    .map(|f| f as f32)
                    .unwrap_or(0.15);
                let q_wire = PgDomainWire(query_val);
                let rows = tx
                    .query(
                        "SELECT bead_id, label, state, owner, similarity \
                         FROM b3zl.search_beads($1, $2)",
                        &[&q_wire, &min_sim],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    let mut obj = Map::new();
                    obj.insert(
                        "bead_id".to_string(),
                        json!(r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?),
                    );
                    obj.insert(
                        "label".to_string(),
                        json!(
                            r.try_get::<_, PgDomainWire<BeadLabel>>(1)
                                .map_err(TypeCacheCallError::Pg)?
                                .0
                                .as_base()
                        ),
                    );
                    obj.insert(
                        "state".to_string(),
                        json!(
                            r.try_get::<_, PgEnumWire<BeadState>>(2)
                                .map_err(TypeCacheCallError::Pg)?
                                .0
                                .as_pg_label()
                        ),
                    );
                    if let Some(owner) = r
                        .try_get::<_, Option<PgDomainWire<OwnerName>>>(3)
                        .map_err(TypeCacheCallError::Pg)?
                    {
                        obj.insert("owner".to_string(), json!(owner.0.as_base()));
                    }
                    obj.insert(
                        "similarity".to_string(),
                        json!(r.try_get::<_, f32>(4).map_err(TypeCacheCallError::Pg)?),
                    );
                    items.push(Value::Object(obj));
                }
                Ok(Value::Array(items))
            }
            "b3zl.list_reachable_beads" => {
                let id_str = req
                    .resource_key
                    .as_deref()
                    .or_else(|| req.params.get("bead_id").and_then(Value::as_str))
                    .ok_or_else(|| {
                        TypeCacheCallError::Other(SurfaceError::bad_request(
                            "Missing bead_id parameter",
                            cid,
                        ))
                    })?;
                let id = Uuid::parse_str(id_str).map_err(|_| {
                    TypeCacheCallError::Other(SurfaceError::bad_request(
                        "Invalid bead_id UUID",
                        cid,
                    ))
                })?;
                let rows = tx
                    .query(
                        "SELECT reachable_bead_id, label, state \
                         FROM b3zl.list_reachable_beads($1)",
                        &[&id],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let mut items = Vec::with_capacity(rows.len());
                for r in rows {
                    items.push(json!({
                        "reachable_bead_id": r.try_get::<_, Uuid>(0).map_err(TypeCacheCallError::Pg)?,
                        "label": r.try_get::<_, PgDomainWire<BeadLabel>>(1).map_err(TypeCacheCallError::Pg)?.0.as_base(),
                        "state": r.try_get::<_, PgEnumWire<BeadState>>(2).map_err(TypeCacheCallError::Pg)?.0.as_pg_label(),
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
        let Some(id_str) = entity_key.strip_prefix("b3zl.bead:") else {
            return Ok(None);
        };
        let Ok(id) = Uuid::parse_str(id_str) else {
            return Ok(None);
        };
        let row = tx
            .query_opt(
                "SELECT bead_id, label, state, owner, ledger_seq \
                 FROM b3zl.get_bead($1)",
                &[&id],
            )
            .await?;
        row.as_ref().map(Self::bead_row_to_json).transpose()
    }
}
