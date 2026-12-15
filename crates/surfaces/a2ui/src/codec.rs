use crate::optional::{A2uiOptional, assert_no_raw_null};
use crate::regex::PortableClientRegex;
use pgaaf_foundation::{CausalToken, IdempotencyKey};
use pgaaf_foundation::{
    DiscoveryEnvelope, SurfaceError, format_causal_token_header, parse_causal_token_header,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use uuid::{Uuid, Version};

/// A2UI wire protocol version (`0322` §3.1).
pub const A2UI_VERSION: &str = "1.0";

/// Default surface identifier for the LedgerDesk reference surface.
pub const LEDGERDESK_SURFACE_ID: &str = "ledgerdesk-work-item";

/// Standard A2UI v1.0 catalog identifier.
pub const LEDGERDESK_CATALOG_ID: &str = "https://a2ui.org/schemas/v1_0/catalog.json";

/// Top-level A2UI v1.0 `agent_to_renderer` wire envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentToRendererEnvelope {
    pub version: String,
    pub agent_to_renderer: AgentToRendererMessage,
}

impl AgentToRendererEnvelope {
    pub fn new(message: AgentToRendererMessage) -> Self {
        Self {
            version: A2UI_VERSION.to_string(),
            agent_to_renderer: message,
        }
    }

    pub fn create_surface(payload: CreateSurfacePayload) -> Self {
        Self::new(AgentToRendererMessage::CreateSurface(payload))
    }

    pub fn update_components(payload: UpdateComponentsPayload) -> Self {
        Self::new(AgentToRendererMessage::UpdateComponents(payload))
    }

    pub fn update_data_model(
        surface_id: impl Into<String>,
        op: DataModelOp,
    ) -> Result<Self, Box<SurfaceError>> {
        let payload = match op {
            DataModelOp::Set { path, value } => {
                assert_no_raw_null(&value)
                    .map_err(|msg| Box::new(SurfaceError::bad_request(msg, "a2ui-codec")))?;
                UpdateDataModelPayload {
                    surface_id: surface_id.into(),
                    path,
                    value,
                }
            }
            DataModelOp::DeleteKey { path } => UpdateDataModelPayload {
                surface_id: surface_id.into(),
                path,
                value: Value::Null,
            },
        };
        Ok(Self::new(AgentToRendererMessage::UpdateDataModel(payload)))
    }

    pub fn delete_surface(surface_id: impl Into<String>, reason: Option<String>) -> Self {
        Self::new(AgentToRendererMessage::DeleteSurface(
            DeleteSurfacePayload {
                surface_id: surface_id.into(),
                reason,
            },
        ))
    }

    pub fn call_renderer_function(payload: CallRendererFunctionPayload) -> Self {
        Self::new(AgentToRendererMessage::CallRendererFunction(payload))
    }
}

/// Discriminated `agent_to_renderer` message variants (`0322` §3.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentToRendererMessage {
    CreateSurface(CreateSurfacePayload),
    UpdateComponents(UpdateComponentsPayload),
    UpdateDataModel(UpdateDataModelPayload),
    DeleteSurface(DeleteSurfacePayload),
    CallRendererFunction(CallRendererFunctionPayload),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSurfacePayload {
    pub surface_id: String,
    pub catalog_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy_epoch: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub send_data_model: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateComponentsPayload {
    pub surface_id: String,
    pub components: Vec<ComponentNode>,
}

/// Explicit `updateDataModel` operation enforcing the A2UI v1.0 null-deletion rule (`0322` §3.1).
///
/// - `Set` forbids raw `null` anywhere in `value` (optional fields MUST use `A2uiOptional<T>`).
/// - `DeleteKey` is the ONLY operation that emits `"value": null`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataModelOp {
    Set { path: String, value: Value },
    DeleteKey { path: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDataModelPayload {
    pub surface_id: String,
    pub path: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteSurfacePayload {
    pub surface_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallRendererFunctionPayload {
    pub surface_id: String,
    pub function: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ComponentType {
    Column,
    Row,
    Card,
    Text,
    Button,
    Badge,
    List,
    TextField,
}

/// Reactive JSON-pointer binding `{ "@path": "/..." }` (`0322` §3.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathBinding {
    #[serde(rename = "@path")]
    pub path: String,
}

/// Either a static string literal or a reactive `@path` binding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StringOrPath {
    Literal(String),
    Path(PathBinding),
}

impl StringOrPath {
    pub fn literal(value: impl Into<String>) -> Self {
        Self::Literal(value.into())
    }

    pub fn path(pointer: impl Into<String>) -> Self {
        Self::Path(PathBinding {
            path: pointer.into(),
        })
    }
}

/// Action dispatch binding `{ "@call": "<contract_id>", "args"?: { ... } }` (`0322` §3.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallBinding {
    #[serde(rename = "@call")]
    pub call: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Map<String, Value>>,
}

impl CallBinding {
    pub fn new(contract_id: impl Into<String>) -> Self {
        Self {
            call: contract_id.into(),
            args: None,
        }
    }
}

/// Flat adjacency-list component node in `updateComponents`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentNode {
    pub id: String,
    pub component: ComponentType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<StringOrPath>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<StringOrPath>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_click: Option<CallBinding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<StringOrPath>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validation_pattern: Option<PortableClientRegex>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

impl ComponentNode {
    pub fn new(id: impl Into<String>, component: ComponentType) -> Self {
        Self {
            id: id.into(),
            component,
            children: None,
            text: None,
            label: None,
            on_click: None,
            items_path: None,
            placeholder: None,
            validation_pattern: None,
            variant: None,
        }
    }
}

/// Top-level A2UI v1.0 `renderer_to_agent` wire envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RendererToAgentEnvelope {
    pub version: String,
    pub renderer_to_agent: RendererToAgentMessage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RendererToAgentMessage {
    UserAction(UserActionPayload),
    CallAgentFunction(CallAgentFunctionPayload),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserActionPayload {
    pub surface_id: String,
    pub call: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_component_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub causal_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallAgentFunctionPayload {
    pub surface_id: String,
    pub function: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub causal_token: Option<String>,
}

/// Validated `renderer_to_agent` action ready to dispatch to `SurfaceBackend::execute_command`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedAction {
    pub surface_id: String,
    pub contract_id: String,
    pub args: Value,
    pub idempotency_key: IdempotencyKey,
    pub causal_token: Option<CausalToken>,
}

/// Validates a UUIDv7 string as an `IdempotencyKey`.
pub fn parse_uuid_v7_idempotency_key(raw: &str) -> Result<IdempotencyKey, Box<SurfaceError>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(Box::new(SurfaceError::bad_request(
            "Idempotency-Key must not be empty",
            "a2ui-action",
        )));
    }
    let parsed = Uuid::parse_str(trimmed).map_err(|_| {
        Box::new(SurfaceError::bad_request(
            "Idempotency-Key must be a valid UUIDv7",
            "a2ui-action",
        ))
    })?;
    if parsed.get_version() != Some(Version::SortRand) {
        return Err(Box::new(SurfaceError::bad_request(
            "Idempotency-Key must be UUID version 7",
            "a2ui-action",
        )));
    }
    Ok(IdempotencyKey(trimmed.to_string()))
}

/// Decodes and validates a `renderer_to_agent` envelope against the discovered A2UI catalog.
///
/// Enforces:
/// 1. `version == "1.0"`
/// 2. `contract_id` is present in `catalog.operations` (rejects uncataloged contracts with `404`)
/// 3. Valid UUIDv7 `Idempotency-Key` (header takes precedence over envelope field; rejects missing/invalid with `400`)
/// 4. Optional `(TLI, LSN)` `CausalToken` parsed strictly (header takes precedence over envelope field)
pub fn decode_and_validate_action(
    envelope: &RendererToAgentEnvelope,
    catalog: &DiscoveryEnvelope,
    header_idempotency_key: Option<&str>,
    header_causal_token: Option<&str>,
) -> Result<ValidatedAction, Box<SurfaceError>> {
    if envelope.version != A2UI_VERSION {
        return Err(Box::new(SurfaceError::bad_request(
            format!(
                "Unsupported A2UI protocol version '{}'; expected '{A2UI_VERSION}'",
                envelope.version
            ),
            "a2ui-action",
        )));
    }

    let (surface_id, contract_id, args, env_idem, env_token) = match &envelope.renderer_to_agent {
        RendererToAgentMessage::UserAction(act) => (
            act.surface_id.clone(),
            act.call.clone(),
            act.args.clone().unwrap_or_else(|| json!({})),
            act.idempotency_key.as_deref(),
            act.causal_token.as_deref(),
        ),
        RendererToAgentMessage::CallAgentFunction(func) => (
            func.surface_id.clone(),
            func.function.clone(),
            func.args.clone().unwrap_or_else(|| json!({})),
            func.idempotency_key.as_deref(),
            func.causal_token.as_deref(),
        ),
    };

    if surface_id.trim().is_empty() {
        return Err(Box::new(SurfaceError::bad_request(
            "surfaceId must not be empty",
            "a2ui-action",
        )));
    }

    let in_catalog = catalog
        .operations
        .iter()
        .any(|op| op.contract_id == contract_id);
    if !in_catalog {
        return Err(Box::new(SurfaceError::not_found(
            format!("Uncataloged A2UI contract_id '{contract_id}'"),
            "a2ui-action",
        )));
    }

    let raw_idem = header_idempotency_key.or(env_idem).ok_or_else(|| {
        Box::new(SurfaceError::bad_request(
            "Missing required UUIDv7 Idempotency-Key header or envelope field",
            "a2ui-action",
        ))
    })?;
    let idempotency_key = parse_uuid_v7_idempotency_key(raw_idem)?;

    let causal_token = match header_causal_token.or(env_token) {
        Some(raw) => {
            let parsed = parse_causal_token_header(raw)
                .map_err(|e| Box::new(SurfaceError::bad_request(e, "a2ui-action")))?;
            Some(parsed)
        }
        None => None,
    };

    if !args.is_object() {
        return Err(Box::new(SurfaceError::bad_request(
            "Action args must be a JSON object",
            "a2ui-action",
        )));
    }

    Ok(ValidatedAction {
        surface_id,
        contract_id,
        args,
        idempotency_key,
        causal_token,
    })
}

/// Deterministic canonical JSON serializer with lexicographically sorted object keys.
///
/// Immune to Cargo feature unification of `serde_json/preserve_order`.
pub fn to_canonical_json<T: Serialize>(value: &T) -> Result<String, serde_json::Error> {
    let json_val = serde_json::to_value(value)?;
    let mut out = String::new();
    write_canonical_value(&json_val, &mut out)?;
    Ok(out)
}

fn write_canonical_value(val: &Value, out: &mut String) -> Result<(), serde_json::Error> {
    match val {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::String(s) => out.push_str(&serde_json::to_string(s)?),
        Value::Array(arr) => {
            out.push('[');
            for (i, item) in arr.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical_value(item, out)?;
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            for (i, (k, v)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k)?);
                out.push(':');
                write_canonical_value(v, out)?;
            }
            out.push('}');
        }
    }
    Ok(())
}

/// Computes lowercase hex SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// Serializes `value` into deterministic canonical JSON and returns `(canonical_json, sha256_hex)`.
pub fn canonical_json_and_sha256<T: Serialize>(
    value: &T,
) -> Result<(String, String), serde_json::Error> {
    let canonical = to_canonical_json(value)?;
    let hash = sha256_hex(canonical.as_bytes());
    Ok((canonical, hash))
}

/// Typed LedgerDesk work-item view projected into A2UI v1.0 `updateDataModel`.
///
/// Uses `A2uiOptional<T>` for optional domain fields so `None` NEVER emits raw `null`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkItemDataModel {
    pub work_item_id: String,
    pub title: String,
    pub status: String,
    pub assignee: A2uiOptional<String>,
    pub optional_note: A2uiOptional<String>,
    pub priority: i64,
    pub ledger_seq: i64,
}

impl WorkItemDataModel {
    pub fn from_json_list(value: &Value) -> Vec<Self> {
        let Some(arr) = value.as_array() else {
            return Vec::new();
        };
        arr.iter()
            .filter_map(|item| {
                let obj = item.as_object()?;
                let work_item_id = obj.get("work_item_id")?.as_str()?.to_string();
                let title = obj
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("Untitled")
                    .to_string();
                let status = obj
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("open")
                    .to_string();
                let assignee = obj
                    .get("assignee")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty() && *s != "unassigned")
                    .map(str::to_string);
                let optional_note = obj
                    .get("note")
                    .or_else(|| obj.get("optional_note"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let priority = obj.get("priority").and_then(Value::as_i64).unwrap_or(2);
                let ledger_seq = obj.get("ledger_seq").and_then(Value::as_i64).unwrap_or(1);
                Some(Self {
                    work_item_id,
                    title,
                    status,
                    assignee: A2uiOptional::from_option(assignee),
                    optional_note: A2uiOptional::from_option(optional_note),
                    priority,
                    ledger_seq,
                })
            })
            .collect()
    }
}

/// Projects `discover_surface('a2ui', 3, 'all')` into an A2UI v1.0 `createSurface` frame.
pub fn project_create_surface(discovery: &DiscoveryEnvelope) -> AgentToRendererEnvelope {
    AgentToRendererEnvelope::create_surface(CreateSurfacePayload {
        surface_id: LEDGERDESK_SURFACE_ID.to_string(),
        catalog_id: LEDGERDESK_CATALOG_ID.to_string(),
        title: Some("LedgerDesk Work Items".to_string()),
        schema_version: Some(discovery.schema_version.clone()),
        policy_epoch: Some(discovery.policy_epoch),
        send_data_model: Some(true),
    })
}

/// Projects `discover_surface('a2ui', 3, 'all')` into a flat adjacency-list `updateComponents` frame
/// with `@path` data bindings and `@call` action bindings.
pub fn project_components(discovery: &DiscoveryEnvelope) -> AgentToRendererEnvelope {
    let mut action_ids = Vec::new();
    let mut action_nodes = Vec::new();

    // Sort command operations deterministically by contract_id for golden-byte stability.
    let mut commands: Vec<_> = discovery
        .operations
        .iter()
        .filter(|op| op.schema == "desk" && op.primitive == "command")
        .collect();
    commands.sort_by(|a, b| a.contract_id.cmp(&b.contract_id));

    for op in commands {
        let btn_id = format!("action_{}", op.contract_id.replace('.', "_"));
        action_ids.push(btn_id.clone());
        let mut btn = ComponentNode::new(btn_id, ComponentType::Button);
        btn.label = Some(StringOrPath::literal(op.summary.clone()));
        btn.on_click = Some(CallBinding::new(op.contract_id.clone()));
        action_nodes.push(btn);
    }

    let mut root = ComponentNode::new("root", ComponentType::Column);
    root.children = Some(vec![
        "header".to_string(),
        "titleInput".to_string(),
        "actionsRow".to_string(),
        "workItemList".to_string(),
    ]);

    let mut header = ComponentNode::new("header", ComponentType::Text);
    header.text = Some(StringOrPath::path("/meta/title"));
    header.variant = Some("heading".to_string());

    let mut title_input = ComponentNode::new("titleInput", ComponentType::TextField);
    title_input.label = Some(StringOrPath::literal("Work Item Title"));
    title_input.placeholder = Some(StringOrPath::literal("Enter work item title"));
    title_input.validation_pattern =
        PortableClientRegex::parse(r"^[A-Za-z0-9][A-Za-z0-9 _.:-]{0,119}$").ok();

    let mut actions_row = ComponentNode::new("actionsRow", ComponentType::Row);
    actions_row.children = Some(action_ids);

    let mut work_item_list = ComponentNode::new("workItemList", ComponentType::List);
    work_item_list.items_path = Some("/workItems".to_string());

    let mut components = vec![root, header, title_input, actions_row, work_item_list];
    components.extend(action_nodes);

    AgentToRendererEnvelope::update_components(UpdateComponentsPayload {
        surface_id: LEDGERDESK_SURFACE_ID.to_string(),
        components,
    })
}

/// Projects `desk.list_work_items` JSON into a schema-valid A2UI v1.0 `updateDataModel` frame
/// containing zero raw `null` values.
pub fn project_work_items_data_model(
    items_json: &Value,
    causal_token: Option<CausalToken>,
    policy_epoch: i64,
) -> Result<AgentToRendererEnvelope, Box<SurfaceError>> {
    let items = WorkItemDataModel::from_json_list(items_json);
    let token_opt = A2uiOptional::from_option(causal_token.map(format_causal_token_header));

    let data_model = json!({
        "meta": {
            "title": "LedgerDesk Work Items",
            "policyEpoch": policy_epoch,
            "causalToken": token_opt,
        },
        "workItems": items,
    });

    AgentToRendererEnvelope::update_data_model(
        LEDGERDESK_SURFACE_ID,
        DataModelOp::Set {
            path: "/".to_string(),
            value: data_model,
        },
    )
}

/// Projects a `deleteSurface` A2UI v1.0 frame (e.g. on `policy_epoch` revocation).
pub fn project_delete_surface(reason: impl Into<String>) -> AgentToRendererEnvelope {
    AgentToRendererEnvelope::delete_surface(LEDGERDESK_SURFACE_ID, Some(reason.into()))
}

/// Returns the deterministic A2UI `surfaceId` for a discovered application schema.
/// Preserves `LEDGERDESK_SURFACE_ID` (`"ledgerdesk-work-item"`) for `"desk"`.
pub fn surface_id_for_schema(schema: &str) -> String {
    if schema == "desk" {
        LEDGERDESK_SURFACE_ID.to_string()
    } else {
        format!("pgaaf-app-{schema}")
    }
}

/// Projects `discover_surface('a2ui', 3, 'all')` into a schema-scoped `createSurface` frame.
pub fn project_create_surface_for_schema(
    discovery: &DiscoveryEnvelope,
    schema: &str,
) -> AgentToRendererEnvelope {
    if schema == "desk" {
        return project_create_surface(discovery);
    }
    AgentToRendererEnvelope::create_surface(CreateSurfacePayload {
        surface_id: surface_id_for_schema(schema),
        catalog_id: LEDGERDESK_CATALOG_ID.to_string(),
        title: Some(format!("PGaAF App: {schema}")),
        schema_version: Some(discovery.schema_version.clone()),
        policy_epoch: Some(discovery.policy_epoch),
        send_data_model: Some(true),
    })
}

/// Projects `discover_surface('a2ui', 3, 'all')` into a schema-scoped flat adjacency-list
/// `updateComponents` frame with `@path` data bindings and `@call` action bindings.
pub fn project_components_for_schema(
    discovery: &DiscoveryEnvelope,
    schema: &str,
) -> AgentToRendererEnvelope {
    if schema == "desk" {
        return project_components(discovery);
    }

    let mut action_ids = Vec::new();
    let mut action_nodes = Vec::new();

    let mut commands: Vec<_> = discovery
        .operations
        .iter()
        .filter(|op| op.schema == schema && op.primitive == "command")
        .collect();
    commands.sort_by(|a, b| a.contract_id.cmp(&b.contract_id));

    for op in commands {
        let btn_id = format!("action_{}", op.contract_id.replace('.', "_"));
        action_ids.push(btn_id.clone());
        let mut btn = ComponentNode::new(btn_id, ComponentType::Button);
        btn.label = Some(StringOrPath::literal(op.summary.clone()));
        btn.on_click = Some(CallBinding::new(op.contract_id.clone()));
        action_nodes.push(btn);
    }

    let mut root = ComponentNode::new("root", ComponentType::Column);
    root.children = Some(vec![
        "header".to_string(),
        "actionsRow".to_string(),
        "recordsList".to_string(),
    ]);

    let mut header = ComponentNode::new("header", ComponentType::Text);
    header.text = Some(StringOrPath::path("/meta/title"));
    header.variant = Some("heading".to_string());

    let mut actions_row = ComponentNode::new("actionsRow", ComponentType::Row);
    actions_row.children = Some(action_ids);

    let mut records_list = ComponentNode::new("recordsList", ComponentType::List);
    records_list.items_path = Some("/records".to_string());

    let mut components = vec![root, header, actions_row, records_list];
    components.extend(action_nodes);

    AgentToRendererEnvelope::update_components(UpdateComponentsPayload {
        surface_id: surface_id_for_schema(schema),
        components,
    })
}

fn sanitize_no_raw_null(value: &Value) -> Value {
    match value {
        Value::Null => json!({ "is_some": false }),
        Value::Array(arr) => Value::Array(arr.iter().map(sanitize_no_raw_null).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), sanitize_no_raw_null(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Projects arbitrary JSON query records into a schema-valid A2UI v1.0 `updateDataModel` frame
/// containing zero raw `null` values (nullable values are encoded as `{ "is_some": false }`).
pub fn project_records_data_model(
    surface_id: &str,
    records: &Value,
    causal_token: Option<CausalToken>,
    policy_epoch: i64,
) -> Result<AgentToRendererEnvelope, Box<SurfaceError>> {
    let items_slice = match records {
        Value::Array(arr) => arr.clone(),
        Value::Object(map) => map
            .get("items")
            .or_else(|| map.get("rows"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let sanitized_records: Vec<Value> = items_slice.iter().map(sanitize_no_raw_null).collect();
    let token_opt = A2uiOptional::from_option(causal_token.map(format_causal_token_header));

    let data_model = json!({
        "meta": {
            "title": format!("Surface: {surface_id}"),
            "policyEpoch": policy_epoch,
            "causalToken": token_opt,
        },
        "records": sanitized_records,
    });

    AgentToRendererEnvelope::update_data_model(
        surface_id,
        DataModelOp::Set {
            path: "/".to_string(),
            value: data_model,
        },
    )
}

/// Projects a schema-scoped `deleteSurface` A2UI v1.0 frame.
pub fn project_delete_surface_for_schema(
    schema: &str,
    reason: impl Into<String>,
) -> AgentToRendererEnvelope {
    AgentToRendererEnvelope::delete_surface(surface_id_for_schema(schema), Some(reason.into()))
}
