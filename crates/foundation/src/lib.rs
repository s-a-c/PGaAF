#![forbid(unsafe_code)]

pub mod gateway_client;

#[cfg(feature = "http-client")]
pub use gateway_client::GatewayHttpClient;
pub use gateway_client::{
    CommandCallResult, DEFAULT_SSE_CONTRACT_ID, HttpError, RawQueryResult, SseLineParser,
    SseMessage,
};

use async_trait::async_trait;
use futures_util::Stream;
pub use pgaaf_core_axioms::{
    AppInstanceId, CausalToken, IdempotencyKey, LsnError, PgLsn, PgTstzRange, PrincipalId,
    ReadRoute, Sha256Digest, TenantId, Uuid,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

pub const COMMIT_TOKEN_HEADER: &str = "x-pg-commit-token";
pub const AFTER_TOKEN_HEADER: &str = "x-pg-after-token";
pub const OBSERVED_TOKEN_HEADER: &str = "x-pg-observed-token";
pub const IDEMPOTENCY_KEY_HEADER: &str = "idempotency-key";
pub const MCP_SESSION_ID_HEADER: &str = "mcp-session-id";
pub const POLICY_EPOCH_HEADER: &str = "x-pg-policy-epoch";
pub const READ_ROUTE_HEADER: &str = "x-pgaaf-read-route";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceEnvelope {
    pub surface: String,
    pub contract_version: String,
    pub causal_token: Option<CausalToken>,
    pub payload: Value,
}

impl SurfaceEnvelope {
    pub fn targets(&self, surface_id: &str) -> bool {
        self.surface == surface_id
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemDetails {
    pub r#type: String,
    pub title: String,
    pub status: u16,
    pub instance: String,
    pub cli_exit_code: i32,
    pub mcp_is_error: bool,
    pub retryable: bool,
    pub detail: String,
    pub correlation_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_dimension: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_secs: Option<u64>,
}

impl ProblemDetails {
    /// Returns the `Retry-After` delay in seconds for HTTP 429/503 responses, if applicable.
    pub fn effective_retry_after_secs(&self) -> Option<u64> {
        if let Some(secs) = self.retry_after_secs {
            Some(secs.max(1))
        } else if self.status == 429 || self.status == 503 {
            Some(1)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorCatalogEntry {
    pub sqlstate: String,
    pub error_code: String,
    pub http_status: u16,
    pub cli_exit_code: i32,
    pub mcp_is_error: bool,
    pub retryable: bool,
    pub problem_type_uri: String,
    pub title: String,
}

impl ErrorCatalogEntry {
    pub fn to_problem_details(&self, correlation_id: impl Into<String>) -> ProblemDetails {
        let cid = correlation_id.into();
        ProblemDetails {
            r#type: self.problem_type_uri.clone(),
            title: self.title.clone(),
            status: self.http_status,
            instance: cid.clone(),
            cli_exit_code: self.cli_exit_code,
            mcp_is_error: self.mcp_is_error,
            retryable: self.retryable,
            detail: self.error_code.clone(),
            correlation_id: cid,
            quota_dimension: None,
            limit: None,
            current: None,
            retry_after_secs: None,
        }
    }
}

/// Structured parameter specification emitted by `runtime.discover_surface()` v3.3 (`0526` §7.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationArgSpec {
    pub name: String,
    pub type_ref: String,
    #[serde(default = "default_arg_required")]
    pub required: bool,
}

fn default_arg_required() -> bool {
    true
}

/// Catalog entry for a single custom domain, enum, or range type emitted by `discover_surface()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeCatalogEntry {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default, rename = "enum", skip_serializing_if = "Option::is_none")]
    pub enum_labels: Option<Vec<String>>,
    #[serde(default)]
    pub facets: Map<String, Value>,
}

/// Scoped `pg_type` catalog emitted under `DiscoveryEnvelope.types` (`0526` §7.6).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TypeCatalog(pub BTreeMap<String, TypeCatalogEntry>);

impl TypeCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn contains(&self, type_ref: &str) -> bool {
        let base = type_ref.trim().strip_suffix("[]").unwrap_or(type_ref.trim());
        self.0.contains_key(base)
    }

    pub fn get(&self, type_ref: &str) -> Option<&TypeCatalogEntry> {
        self.0.get(type_ref.trim())
    }

    pub fn insert(&mut self, type_ref: impl Into<String>, entry: TypeCatalogEntry) {
        self.0.insert(type_ref.into(), entry);
    }

    /// Returns the active enum labels for `type_ref`, if cataloged as an enum.
    pub fn enum_labels(&self, type_ref: &str) -> Option<&[String]> {
        let entry = self.0.get(type_ref.trim())?;
        if entry.kind == "enum" {
            entry.enum_labels.as_deref()
        } else {
            None
        }
    }

    /// Projects a PostgreSQL `type_ref` (builtin, cataloged domain, enum, or array) into JSON Schema.
    pub fn to_json_schema(&self, type_ref: &str) -> Value {
        let trimmed = type_ref.trim();
        if let Some(elem) = trimmed.strip_suffix("[]") {
            return json!({
                "type": "array",
                "items": self.to_json_schema(elem)
            });
        }

        if let Some(entry) = self.0.get(trimmed) {
            if entry.kind == "enum" {
                let labels: Vec<Value> = entry
                    .enum_labels
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .map(|l| Value::String(l.clone()))
                    .collect();
                return json!({
                    "type": "string",
                    "enum": labels
                });
            }

            if trimmed == "runtime.sha256_bytes" {
                return json!({
                    "type": "string",
                    "pattern": "^[0-9a-f]{64}$"
                });
            }

            if trimmed == "runtime.bounded_tstzrange" {
                return json!({
                    "type": "object",
                    "properties": {
                        "start": { "type": "string", "format": "date-time" },
                        "end": { "type": "string", "format": "date-time" }
                    },
                    "required": ["start", "end"],
                    "additionalProperties": false
                });
            }

            if trimmed == "runtime.no_null_jsonb_object" {
                return json!({ "type": "object" });
            }

            let mut schema = match entry.base.as_deref() {
                Some(base) => builtin_pg_type_to_json_schema(base),
                None => json!({ "type": "string" }),
            };
            if let Value::Object(ref mut map) = schema {
                for (k, v) in &entry.facets {
                    map.insert(k.clone(), v.clone());
                }
            }
            return schema;
        }

        builtin_pg_type_to_json_schema(trimmed)
    }

    /// Builds a deduplicated `$defs` / `components.schemas` map for all cataloged types referenced
    /// by `ops`'s `arg_specs` (`0526` §7.6).
    pub fn defs_for_operations(&self, ops: &[DiscoveredOperation]) -> Map<String, Value> {
        let mut referenced = BTreeSet::new();
        for op in ops {
            for spec in &op.arg_specs {
                let key = spec
                    .type_ref
                    .trim()
                    .strip_suffix("[]")
                    .unwrap_or(spec.type_ref.trim());
                if self.0.contains_key(key) {
                    referenced.insert(key.to_string());
                }
            }
        }
        let mut defs = Map::new();
        for key in referenced {
            defs.insert(key.clone(), self.to_json_schema(&key));
        }
        defs
    }

    /// Coerces a raw CLI/Web/TUI string argument into JSON according to `type_ref` and cataloged
    /// domain/enum metadata, failing closed with `SurfaceError::bad_request` on invalid input.
    #[allow(clippy::result_large_err)]
    pub fn coerce_arg(&self, type_ref: &str, raw: &str) -> Result<Value, SurfaceError> {
        let trimmed_ref = type_ref.trim();
        let bad = |msg: String| SurfaceError::bad_request(msg, "type-catalog-coerce");

        if trimmed_ref == "runtime.bounded_tstzrange" {
            let trimmed = raw.trim();
            let range = if trimmed.starts_with('{') {
                serde_json::from_str::<PgTstzRange>(trimmed)
                    .map_err(|e| bad(format!("invalid bounded_tstzrange JSON: {e}")))?
            } else {
                PgTstzRange::parse_pg_literal(trimmed)
                    .map_err(|e| bad(format!("invalid bounded_tstzrange literal: {e}")))?
            };
            return serde_json::to_value(range)
                .map_err(|e| bad(format!("failed to serialize bounded_tstzrange: {e}")));
        }

        if trimmed_ref == "runtime.sha256_bytes" {
            let digest = Sha256Digest::from_hex(raw.trim())
                .map_err(|e| bad(format!("invalid sha256_bytes hex: {e}")))?;
            return Ok(Value::String(digest.to_hex()));
        }

        if trimmed_ref == "runtime.no_null_jsonb_object" {
            let val = serde_json::from_str::<Value>(raw.trim())
                .map_err(|_| bad("expected JSON object".to_string()))?;
            pgaaf_core_axioms::validate_jsonb_payload(&val)
                .map_err(|e| bad(format!("invalid JSONB object: {e}")))?;
            return Ok(val);
        }

        if let Some(entry) = self.0.get(trimmed_ref) {
            if entry.kind == "enum" {
                let trimmed = raw.trim();
                if let Some(labels) = &entry.enum_labels
                    && !labels.iter().any(|l| l == trimmed)
                {
                    return Err(bad(format!(
                        "invalid value '{trimmed}' for enum {trimmed_ref}; expected one of: {}",
                        labels.join(", ")
                    )));
                }
                return Ok(Value::String(trimmed.to_string()));
            }
            if let Some(base) = &entry.base {
                return coerce_builtin_pg_arg(base, raw).map_err(bad);
            }
        }

        coerce_builtin_pg_arg(trimmed_ref, raw).map_err(bad)
    }
}

fn builtin_pg_type_to_json_schema(pg_type: &str) -> Value {
    let lower = pg_type.trim().to_ascii_lowercase();
    let base = lower
        .split_once('(')
        .map(|(b, _)| b.trim())
        .unwrap_or(lower.as_str());
    match base {
        "smallint" | "int2" | "integer" | "int4" | "bigint" | "int8" => {
            json!({ "type": "integer" })
        }
        "numeric" | "real" | "double precision" | "float4" | "float8" => {
            json!({ "type": "number" })
        }
        "boolean" | "bool" => json!({ "type": "boolean" }),
        "uuid" => json!({ "type": "string", "format": "uuid" }),
        "json" | "jsonb" => json!({ "type": "object" }),
        _ => json!({ "type": "string" }),
    }
}

fn coerce_builtin_pg_arg(pg_type: &str, raw: &str) -> Result<Value, String> {
    let lower = pg_type.trim().to_ascii_lowercase();
    let base = lower
        .split_once('(')
        .map(|(b, _)| b.trim())
        .unwrap_or(lower.as_str());
    match base {
        "smallint" | "int2" | "integer" | "int4" | "bigint" | "int8" => raw
            .trim()
            .parse::<i64>()
            .map(|n| Value::Number(n.into()))
            .map_err(|_| "expected an integer".to_string()),
        "numeric" | "real" | "double precision" | "float4" | "float8" => {
            let trimmed = raw.trim();
            if let Ok(n) = trimmed.parse::<i64>() {
                return Ok(Value::Number(n.into()));
            }
            if let Ok(n) = trimmed.parse::<u64>() {
                return Ok(Value::Number(n.into()));
            }
            let parsed = trimmed
                .parse::<f64>()
                .map_err(|_| "expected a finite number".to_string())?;
            let num = serde_json::Number::from_f64(parsed)
                .ok_or_else(|| "expected a finite number".to_string())?;
            Ok(Value::Number(num))
        }
        "boolean" | "bool" => match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "on" | "yes" => Ok(Value::Bool(true)),
            "false" | "0" | "off" | "no" => Ok(Value::Bool(false)),
            _ => Err("expected a boolean".to_string()),
        },
        "json" | "jsonb" => {
            serde_json::from_str::<Value>(raw.trim()).map_err(|_| "expected JSON".to_string())
        }
        _ => Ok(Value::String(raw.to_string())),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredOperation {
    pub contract_id: String,
    pub schema: String,
    pub proc: String,
    pub primitive: String,
    pub summary: String,
    pub args: String,
    #[serde(default)]
    pub arg_specs: Vec<OperationArgSpec>,
    pub returns: String,
    pub idempotent: bool,
    pub read_only: bool,
    pub is_resource: bool,
    pub resource_key_columns: Vec<String>,
    pub is_task: bool,
    pub mcp_tier: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryEnvelope {
    pub schema_version: String,
    pub surface: String,
    pub policy_epoch: i64,
    pub operations: Vec<DiscoveredOperation>,
    #[serde(default, rename = "types")]
    pub type_catalog: TypeCatalog,
    pub error_catalog: Vec<ErrorCatalogEntry>,
}

impl DiscoveryEnvelope {
    /// Selects the default list query for `schema`, preferring core-tier zero-argument
    /// non-resource queries first, then any zero-argument non-resource query, then any
    /// zero-argument query, then any non-resource query.
    pub fn default_list_query(&self, schema: &str) -> Option<&DiscoveredOperation> {
        let has_no_args = |args: &str| {
            let trimmed = args.trim();
            let inner = trimmed.strip_prefix('(').unwrap_or(trimmed);
            let inner = inner.strip_suffix(')').unwrap_or(inner).trim();
            inner.is_empty()
        };

        self.operations
            .iter()
            .find(|op| {
                op.schema == schema
                    && op.primitive == "query"
                    && op.mcp_tier == "core"
                    && (!op.is_resource || op.resource_key_columns.is_empty())
                    && has_no_args(&op.args)
            })
            .or_else(|| {
                self.operations.iter().find(|op| {
                    op.schema == schema
                        && op.primitive == "query"
                        && (!op.is_resource || op.resource_key_columns.is_empty())
                        && has_no_args(&op.args)
                })
            })
            .or_else(|| {
                self.operations.iter().find(|op| {
                    op.schema == schema && op.primitive == "query" && has_no_args(&op.args)
                })
            })
            .or_else(|| {
                self.operations.iter().find(|op| {
                    op.schema == schema
                        && op.primitive == "query"
                        && (!op.is_resource || op.resource_key_columns.is_empty())
                })
            })
    }

    /// Returns the deduplicated, sorted list of discovered schemas, prioritizing `"desk"` first if present.
    pub fn discovered_schemas(&self) -> Vec<String> {
        let mut set: BTreeSet<String> = self
            .operations
            .iter()
            .map(|op| op.schema.clone())
            .filter(|s| !s.is_empty())
            .collect();
        let mut out = Vec::with_capacity(set.len());
        if set.remove("desk") {
            out.push("desk".to_string());
        }
        out.extend(set);
        out
    }
}

/// Returns `true` iff `payload["events"]` contains at least one event whose `contract_id`
/// starts with `"{active_schema}."`.
pub fn sse_payload_matches_schema(payload: &Value, active_schema: &str) -> bool {
    if active_schema.is_empty() {
        return false;
    }
    let Some(events) = payload.get("events").and_then(Value::as_array) else {
        return false;
    };
    let prefix = format!("{active_schema}.");
    events.iter().any(|ev| {
        ev.get("contract_id")
            .and_then(Value::as_str)
            .is_some_and(|cid| cid.starts_with(&prefix))
    })
}

/// Projects a JSON array or `{"items"|"rows": [...]}` into lexicographically ordered
/// headers and string cells, rendering missing or `null` values as `"-"`.
pub fn json_to_generic_table(payload: &Value) -> (Vec<String>, Vec<Vec<String>>) {
    let items = match payload {
        Value::Array(arr) => arr.as_slice(),
        Value::Object(map) => map
            .get("items")
            .or_else(|| map.get("rows"))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]),
        _ => &[],
    };

    let mut header_set: BTreeSet<String> = BTreeSet::new();
    for item in items {
        if let Some(obj) = item.as_object() {
            for key in obj.keys() {
                header_set.insert(key.clone());
            }
        }
    }
    let headers: Vec<String> = header_set.into_iter().collect();

    let rows = items
        .iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            let cells = headers
                .iter()
                .map(|col| match obj.get(col) {
                    None | Some(Value::Null) => "-".to_string(),
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Bool(b)) => b.to_string(),
                    Some(Value::Number(n)) => n.to_string(),
                    Some(other) => other.to_string(),
                })
                .collect();
            Some(cells)
        })
        .collect();

    (headers, rows)
}

/// Fail-closed redacted fallback error when a SQLSTATE is absent from `runtime.error_catalog` (`0507` §4.6).
pub fn fallback_redacted_error(correlation_id: impl Into<String>) -> ProblemDetails {
    let cid = correlation_id.into();
    ProblemDetails {
        r#type: "urn:pgaaf:error:internal".to_string(),
        title: "Internal Error".to_string(),
        status: 500,
        instance: cid.clone(),
        cli_exit_code: 70,
        mcp_is_error: true,
        retryable: false,
        detail: "An unmapped database error occurred and has been redacted.".to_string(),
        correlation_id: cid,
        quota_dimension: None,
        limit: None,
        current: None,
        retry_after_secs: None,
    }
}

/// Resolves a PostgreSQL `SQLSTATE` against the discovered error catalog, failing closed to
/// `fallback_redacted_error` whenever the code is absent.
pub fn resolve_sqlstate(
    catalog: &[ErrorCatalogEntry],
    sqlstate: &str,
    correlation_id: impl Into<String>,
) -> ProblemDetails {
    let cid = correlation_id.into();
    catalog
        .iter()
        .find(|entry| entry.sqlstate == sqlstate)
        .map(|entry| entry.to_problem_details(cid.clone()))
        .unwrap_or_else(|| fallback_redacted_error(cid))
}

/// Parses an HTTP/MCP causal token string formatted as `<timeline_id>:<HEX>/<HEX>` (e.g. `1:0/1A2B3C40`).
pub fn parse_causal_token_header(raw: &str) -> Result<CausalToken, String> {
    let trimmed = raw.trim();
    let (tli_raw, lsn_raw) = trimmed
        .split_once(':')
        .ok_or_else(|| "causal token must be formatted as <timeline_id>:<HEX>/<HEX>".to_string())?;
    let timeline_id = tli_raw
        .parse::<u32>()
        .map_err(|_| "causal token timeline_id must be a positive 32-bit unsigned integer".to_string())?;
    if timeline_id == 0 {
        return Err("causal token timeline_id must be >= 1".to_string());
    }
    let lsn = PgLsn::parse(lsn_raw).map_err(|e| format!("invalid causal token LSN: {e}"))?;
    Ok(CausalToken { timeline_id, lsn })
}

/// Formats a `CausalToken` into its wire representation `<timeline_id>:<HEX>/<HEX>`.
pub fn format_causal_token_header(token: CausalToken) -> String {
    format!("{}:{}", token.timeline_id, token.lsn)
}

/// Estimates token count of an MCP JSON payload using `ceil(utf8_bytes / 3.5)` (`0511` §6.3).
pub fn estimate_mcp_tokens(value: &Value) -> usize {
    serde_json::to_string(value)
        .map(|s| (s.len() * 2).div_ceil(7))
        .unwrap_or(0)
}

/// Verified caller identity propagated from the gateway authenticator into every surface call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthContext {
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub principal_id: PrincipalId,
    pub roles: Vec<String>,
    pub policy_epoch: i64,
    #[serde(default)]
    pub traceparent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandRequest {
    pub contract_id: String,
    pub idempotency_key: IdempotencyKey,
    pub payload: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandResponse {
    pub payload: Value,
    pub causal_token: CausalToken,
    pub replayed: bool,
    pub policy_epoch: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryRequest {
    pub contract_id: String,
    pub params: Value,
    pub causal_token: Option<CausalToken>,
    pub resource_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryResponse {
    pub payload: Value,
    pub causal_token: Option<CausalToken>,
    pub policy_epoch: i64,
    pub read_route: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventNotification {
    pub channel: String,
    pub contract_id: String,
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub payload: Value,
    pub causal_token: Option<CausalToken>,
}

/// Request DTO for in-memory Forma IR validation and 3VL lint preview (`0523` q3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormaPreviewRequest {
    pub manifest_toml: String,
    pub models_toml: String,
    #[serde(default)]
    pub expected_sha256: String,
}

/// Structured result of an in-memory Forma IR validation and 3VL lint preview (`0523` q3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormaPreviewResult {
    pub valid: bool,
    pub forma_ir_sha256: Option<String>,
    pub compiled_sql_units: usize,
    pub diagnostics: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceError {
    pub problem: ProblemDetails,
}

impl SurfaceError {
    pub fn from_problem(problem: ProblemDetails) -> Self {
        Self { problem }
    }

    pub fn unauthorized(detail: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        let cid = correlation_id.into();
        Self {
            problem: ProblemDetails {
                r#type: "urn:pgaaf:error:unauthorized".to_string(),
                title: "Unauthorized".to_string(),
                status: 401,
                instance: cid.clone(),
                cli_exit_code: 77,
                mcp_is_error: true,
                retryable: false,
                detail: detail.into(),
                correlation_id: cid,
                quota_dimension: None,
                limit: None,
                current: None,
                retry_after_secs: None,
            },
        }
    }

    pub fn policy_epoch_stale(detail: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        let cid = correlation_id.into();
        Self {
            problem: ProblemDetails {
                r#type: "urn:pgaaf:error:policy-epoch-stale".to_string(),
                title: "Policy Epoch Stale".to_string(),
                status: 409,
                instance: cid.clone(),
                cli_exit_code: 75,
                mcp_is_error: true,
                retryable: true,
                detail: detail.into(),
                correlation_id: cid,
                quota_dimension: None,
                limit: None,
                current: None,
                retry_after_secs: None,
            },
        }
    }

    pub fn forbidden(detail: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        let cid = correlation_id.into();
        Self {
            problem: ProblemDetails {
                r#type: "urn:pgaaf:error:forbidden".to_string(),
                title: "Forbidden".to_string(),
                status: 403,
                instance: cid.clone(),
                cli_exit_code: 77,
                mcp_is_error: true,
                retryable: false,
                detail: detail.into(),
                correlation_id: cid,
                quota_dimension: None,
                limit: None,
                current: None,
                retry_after_secs: None,
            },
        }
    }

    pub fn bad_request(detail: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        let cid = correlation_id.into();
        Self {
            problem: ProblemDetails {
                r#type: "urn:pgaaf:error:invalid_request".to_string(),
                title: "Bad Request".to_string(),
                status: 400,
                instance: cid.clone(),
                cli_exit_code: 64,
                mcp_is_error: true,
                retryable: false,
                detail: detail.into(),
                correlation_id: cid,
                quota_dimension: None,
                limit: None,
                current: None,
                retry_after_secs: None,
            },
        }
    }

    pub fn not_found(detail: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        let cid = correlation_id.into();
        Self {
            problem: ProblemDetails {
                r#type: "urn:pgaaf:error:not_found".to_string(),
                title: "Not Found".to_string(),
                status: 404,
                instance: cid.clone(),
                cli_exit_code: 66,
                mcp_is_error: true,
                retryable: false,
                detail: detail.into(),
                correlation_id: cid,
                quota_dimension: None,
                limit: None,
                current: None,
                retry_after_secs: None,
            },
        }
    }

    pub fn service_unavailable(
        detail: impl Into<String>,
        correlation_id: impl Into<String>,
    ) -> Self {
        let cid = correlation_id.into();
        Self {
            problem: ProblemDetails {
                r#type: "urn:pgaaf:error:service_unavailable".to_string(),
                title: "Service Unavailable".to_string(),
                status: 503,
                instance: cid.clone(),
                cli_exit_code: 75,
                mcp_is_error: true,
                retryable: true,
                detail: detail.into(),
                correlation_id: cid,
                quota_dimension: None,
                limit: None,
                current: None,
                retry_after_secs: None,
            },
        }
    }
}

impl fmt::Display for SurfaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} ({}): {}",
            self.problem.title, self.problem.status, self.problem.detail
        )
    }
}

impl std::error::Error for SurfaceError {}

/// Shared async surface backend seam (`0517` q3).
/// Surfaces (`http`, `mcp`, `cli`) depend only on this trait and never on PostgreSQL drivers.
#[async_trait]
pub trait SurfaceBackend: Send + Sync {
    async fn discover(
        &self,
        auth: &AuthContext,
        surface: &str,
        major_version: i32,
        tier: &str,
    ) -> Result<DiscoveryEnvelope, SurfaceError>;

    async fn execute_command(
        &self,
        auth: &AuthContext,
        req: CommandRequest,
    ) -> Result<CommandResponse, SurfaceError>;

    async fn execute_query(
        &self,
        auth: &AuthContext,
        req: QueryRequest,
    ) -> Result<QueryResponse, SurfaceError>;

    async fn subscribe_events(
        &self,
        auth: &AuthContext,
        contract_id: &str,
    ) -> Result<tokio::sync::broadcast::Receiver<EventNotification>, SurfaceError>;

    /// Broadcast channel emitting `(principal_id, new_policy_epoch)` on `pgaaf_policy_epoch` bumps.
    fn subscribe_policy_evictions(&self) -> tokio::sync::broadcast::Receiver<(PrincipalId, i64)> {
        let (_tx, rx) = tokio::sync::broadcast::channel(1);
        rx
    }

    /// RFC 9728 OAuth 2.0 Protected Resource Metadata document.
    fn protected_resource_metadata(&self, resource_url: &str) -> Value {
        json!({
            "resource": resource_url,
            "authorization_servers": [],
            "bearer_methods_supported": ["header"],
            "scopes_supported": ["pgaaf:read", "pgaaf:write"]
        })
    }

    /// Validates and 3VL-lints a Forma TOML revision in memory without committing.
    async fn preview_forma_revision(
        &self,
        _auth: &AuthContext,
        _req: FormaPreviewRequest,
    ) -> Result<FormaPreviewResult, SurfaceError> {
        Err(SurfaceError::not_found(
            "Forma preview is not enabled on this backend",
            "forma-preview",
        ))
    }
}

/// Framework-agnostic bearer token verifier (`0518` q4).
/// Leaf surfaces (such as `crates/surfaces/web`) verify JWT strings extracted from cookies or
/// `Authorization: Bearer` headers through this trait without pulling `axum` or `http` into
/// `crates/foundation`.
pub trait BearerTokenVerifier: Send + Sync {
    fn verify_bearer_token<'a>(
        &'a self,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<AuthContext, SurfaceError>> + Send + 'a>>;
}

/// Output item yielded by [`coalesce_event_stream`] (`0518` q3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoalescedEvent {
    Delta(Vec<EventNotification>),
    Revoked { policy_epoch: i64 },
}

struct CoalesceStreamState {
    principal_id: PrincipalId,
    initial_policy_epoch: i64,
    events: tokio::sync::broadcast::Receiver<EventNotification>,
    evictions: tokio::sync::broadcast::Receiver<(PrincipalId, i64)>,
    evictions_closed: bool,
    window: Duration,
    terminated: bool,
}

/// Shared coalesced SSE and instant revocation stream (`0518` q3).
///
/// Buffers burst `EventNotification` wakeups for `window` (50ms in production) and yields
/// [`CoalescedEvent::Delta`]. On receiving a `policy_epoch` eviction for `principal_id` with
/// `new_epoch > initial_policy_epoch`, immediately short-circuits any pending coalescing timer,
/// drops buffered deltas, yields [`CoalescedEvent::Revoked`], and terminates the stream.
pub fn coalesce_event_stream(
    principal_id: PrincipalId,
    initial_policy_epoch: i64,
    events: tokio::sync::broadcast::Receiver<EventNotification>,
    evictions: tokio::sync::broadcast::Receiver<(PrincipalId, i64)>,
    window: Duration,
) -> impl Stream<Item = CoalescedEvent> + Send + 'static {
    let state = CoalesceStreamState {
        principal_id,
        initial_policy_epoch,
        events,
        evictions,
        evictions_closed: false,
        window,
        terminated: false,
    };

    futures_util::stream::unfold(state, |mut state| async move {
        if state.terminated {
            return None;
        }

        // Phase 1: wait for the first domain notification or a policy eviction.
        let mut batch = loop {
            tokio::select! {
                biased;
                ev = state.evictions.recv(), if !state.evictions_closed => {
                    match ev {
                        Ok((ev_principal, new_epoch))
                            if ev_principal == state.principal_id
                                && new_epoch > state.initial_policy_epoch =>
                        {
                            state.terminated = true;
                            return Some((CoalescedEvent::Revoked { policy_epoch: new_epoch }, state));
                        }
                        Ok(_) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            state.evictions_closed = true;
                        }
                    }
                }
                msg = state.events.recv() => {
                    match msg {
                        Ok(notification) => break vec![notification],
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            return None;
                        }
                    }
                }
            }
        };

        // Phase 2: buffer burst wakeups for `window`, short-circuiting immediately on revocation.
        let deadline = tokio::time::Instant::now() + state.window;
        let sleep = tokio::time::sleep_until(deadline);
        tokio::pin!(sleep);

        loop {
            tokio::select! {
                biased;
                ev = state.evictions.recv(), if !state.evictions_closed => {
                    match ev {
                        Ok((ev_principal, new_epoch))
                            if ev_principal == state.principal_id
                                && new_epoch > state.initial_policy_epoch =>
                        {
                            state.terminated = true;
                            return Some((CoalescedEvent::Revoked { policy_epoch: new_epoch }, state));
                        }
                        Ok(_) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            state.evictions_closed = true;
                        }
                    }
                }
                () = &mut sleep => {
                    return Some((CoalescedEvent::Delta(batch), state));
                }
                msg = state.events.recv() => {
                    match msg {
                        Ok(notification) => batch.push(notification),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            state.terminated = true;
                            return Some((CoalescedEvent::Delta(batch), state));
                        }
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;

    fn sample_notification(seq: u64) -> EventNotification {
        EventNotification {
            channel: "pgaaf_work_item_created".to_string(),
            contract_id: "desk.create_work_item".to_string(),
            tenant_id: TenantId(pgaaf_core_axioms::Uuid::from_u128(1)),
            app_instance_id: AppInstanceId(pgaaf_core_axioms::Uuid::from_u128(2)),
            payload: json!({ "seq": seq }),
            causal_token: None,
        }
    }

    #[test]
    fn causal_token_header_round_trips_and_rejects_malformed() {
        let token = parse_causal_token_header("1:0/1A2B3C40").expect("valid causal token");
        assert_eq!(token.timeline_id, 1);
        assert_eq!(format_causal_token_header(token), "1:0/1A2B3C40");

        assert!(parse_causal_token_header("0:0/10").is_err());
        assert!(parse_causal_token_header("bad").is_err());
        assert!(parse_causal_token_header("1:0/ZZZZ;DROP").is_err());
    }

    #[test]
    fn estimate_mcp_tokens_uses_ceil_div_3_5() {
        assert_eq!(estimate_mcp_tokens(&json!({})), 1);
        // {"a":"12345678"} is 16 bytes -> ceil(16 / 3.5) = ceil(32 / 7) = 5
        assert_eq!(estimate_mcp_tokens(&json!({"a": "12345678"})), 5);
    }

    #[test]
    fn resolve_sqlstate_fails_closed_for_unknown_codes() {
        let problem = resolve_sqlstate(&[], "XX999", "corr-1");
        assert_eq!(problem.status, 500);
        assert_eq!(problem.cli_exit_code, 70);
        assert_eq!(problem.r#type, "urn:pgaaf:error:internal");
        assert_eq!(problem.correlation_id, "corr-1");
    }

    #[tokio::test]
    async fn coalesce_event_stream_batches_burst_within_50ms_window() {
        let (ev_tx, ev_rx) = tokio::sync::broadcast::channel(16);
        let (_rev_tx, rev_rx) = tokio::sync::broadcast::channel(16);
        let principal = PrincipalId(pgaaf_core_axioms::Uuid::from_u128(10));

        let stream = coalesce_event_stream(principal, 1, ev_rx, rev_rx, Duration::from_millis(50));
        tokio::pin!(stream);

        let start = tokio::time::Instant::now();
        ev_tx.send(sample_notification(1)).unwrap();
        ev_tx.send(sample_notification(2)).unwrap();
        ev_tx.send(sample_notification(3)).unwrap();

        let item = stream.next().await.expect("coalesced delta");
        let elapsed = start.elapsed();

        match item {
            CoalescedEvent::Delta(batch) => {
                assert_eq!(batch.len(), 3);
                assert_eq!(batch[0].payload["seq"], 1);
                assert_eq!(batch[1].payload["seq"], 2);
                assert_eq!(batch[2].payload["seq"], 3);
            }
            other => panic!("expected CoalescedEvent::Delta, got {other:?}"),
        }
        assert!(
            elapsed >= Duration::from_millis(40),
            "expected ~50ms coalescing window, elapsed={elapsed:?}"
        );
    }

    #[tokio::test]
    async fn coalesce_event_stream_short_circuits_pending_window_on_revocation() {
        let (ev_tx, ev_rx) = tokio::sync::broadcast::channel(16);
        let (rev_tx, rev_rx) = tokio::sync::broadcast::channel(16);
        let principal = PrincipalId(pgaaf_core_axioms::Uuid::from_u128(10));
        let other_principal = PrincipalId(pgaaf_core_axioms::Uuid::from_u128(11));

        // Long 5s window proves revocation short-circuits the pending timer immediately.
        let stream = coalesce_event_stream(
            principal,
            2,
            ev_rx,
            rev_rx,
            Duration::from_secs(5),
        );
        tokio::pin!(stream);

        let start = tokio::time::Instant::now();
        ev_tx.send(sample_notification(1)).unwrap();
        // Unrelated principal and stale epoch must be ignored.
        rev_tx.send((other_principal, 99)).unwrap();
        rev_tx.send((principal, 2)).unwrap();
        // Spawn revocation shortly after the first event enters the coalescing window.
        let rev_tx_clone = rev_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(15)).await;
            let _ = rev_tx_clone.send((principal, 3));
        });

        let first = stream.next().await.expect("revoked event");
        let elapsed = start.elapsed();
        assert_eq!(first, CoalescedEvent::Revoked { policy_epoch: 3 });
        assert!(
            elapsed < Duration::from_millis(500),
            "revocation must short-circuit 5s window immediately, elapsed={elapsed:?}"
        );
        // Stream must terminate right after Revoked.
        assert!(stream.next().await.is_none());
    }

    #[tokio::test]
    async fn coalesce_event_stream_ignores_non_increasing_epoch_and_other_principals() {
        let (ev_tx, ev_rx) = tokio::sync::broadcast::channel(8);
        let (evict_tx, evict_rx) = tokio::sync::broadcast::channel(8);
        let principal = PrincipalId(Uuid::from_u128(10));
        let other_principal = PrincipalId(Uuid::from_u128(11));

        let mut stream = Box::pin(coalesce_event_stream(
            principal,
            5,
            ev_rx,
            evict_rx,
            Duration::from_millis(20),
        ));

        // Same or lower epoch for this principal, and higher epoch for a different principal,
        // must NOT evict the stream.
        let _ = evict_tx.send((principal, 5));
        let _ = evict_tx.send((principal, 4));
        let _ = evict_tx.send((other_principal, 99));
        let _ = ev_tx.send(EventNotification {
            channel: "desk".to_string(),
            contract_id: "desk.event_work_item_created".to_string(),
            tenant_id: TenantId(Uuid::from_u128(1)),
            app_instance_id: AppInstanceId(Uuid::from_u128(2)),
            payload: json!({ "ok": true }),
            causal_token: None,
        });

        let first = stream.next().await.expect("delta should arrive");
        assert!(matches!(first, CoalescedEvent::Delta(ref batch) if batch.len() == 1));

        // Strictly higher epoch for this principal immediately revokes and closes the stream.
        let _ = evict_tx.send((principal, 6));
        assert_eq!(
            stream.next().await,
            Some(CoalescedEvent::Revoked { policy_epoch: 6 })
        );
        assert!(stream.next().await.is_none());
    }

    #[test]
    fn default_list_query_prefers_zero_arg_non_resource_over_alphabetically_earlier_param_query() {
        let make_op = |contract_id: &str, args: &str, is_resource: bool| DiscoveredOperation {
            contract_id: contract_id.to_string(),
            schema: "catalog".to_string(),
            proc: contract_id.split('.').nth(1).unwrap_or(contract_id).to_string(),
            primitive: "query".to_string(),
            summary: String::new(),
            args: args.to_string(),
            arg_specs: vec![],
            returns: "table".to_string(),
            idempotent: true,
            read_only: true,
            is_resource,
            resource_key_columns: if is_resource { vec!["id".to_string()] } else { vec![] },
            is_task: false,
            mcp_tier: "core".to_string(),
        };

        let env = DiscoveryEnvelope {
            schema_version: "3.3".to_string(),
            surface: "web".to_string(),
            policy_epoch: 1,
            operations: vec![
                make_op("catalog.get_by_filter", "(tag text)", false),
                make_op("catalog.get_item", "(item_id uuid)", true),
                make_op("catalog.list_items", "()", false),
            ],
            type_catalog: TypeCatalog::default(),
            error_catalog: vec![],
        };

        assert_eq!(
            env.default_list_query("catalog").map(|op| op.contract_id.as_str()),
            Some("catalog.list_items")
        );
        assert!(env.default_list_query("missing").is_none());

        let mut ext_op = make_op("catalog.list_ast_entities", "()", false);
        ext_op.mcp_tier = "extended".to_string();
        let tiered_env = DiscoveryEnvelope {
            schema_version: "3.3".to_string(),
            surface: "web".to_string(),
            policy_epoch: 1,
            operations: vec![ext_op, make_op("catalog.list_items", "()", false)],
            type_catalog: TypeCatalog::default(),
            error_catalog: vec![],
        };
        assert_eq!(
            tiered_env.default_list_query("catalog").map(|op| op.contract_id.as_str()),
            Some("catalog.list_items")
        );
    }

    struct MinimalBackendStub;

    #[async_trait]
    impl SurfaceBackend for MinimalBackendStub {
        async fn discover(
            &self,
            _auth: &AuthContext,
            _surface: &str,
            _major_version: i32,
            _tier: &str,
        ) -> Result<DiscoveryEnvelope, SurfaceError> {
            Err(SurfaceError::not_found("stub", "stub"))
        }

        async fn execute_command(
            &self,
            _auth: &AuthContext,
            _req: CommandRequest,
        ) -> Result<CommandResponse, SurfaceError> {
            Err(SurfaceError::not_found("stub", "stub"))
        }

        async fn execute_query(
            &self,
            _auth: &AuthContext,
            _req: QueryRequest,
        ) -> Result<QueryResponse, SurfaceError> {
            Err(SurfaceError::not_found("stub", "stub"))
        }

        async fn subscribe_events(
            &self,
            _auth: &AuthContext,
            _contract_id: &str,
        ) -> Result<tokio::sync::broadcast::Receiver<EventNotification>, SurfaceError> {
            Err(SurfaceError::not_found("stub", "stub"))
        }
    }

    #[tokio::test]
    async fn surface_backend_default_preview_forma_revision_returns_404() {
        let stub = MinimalBackendStub;
        let auth = AuthContext {
            tenant_id: TenantId(Uuid::from_u128(1)),
            app_instance_id: AppInstanceId(Uuid::from_u128(2)),
            principal_id: PrincipalId(Uuid::from_u128(3)),
            roles: vec!["catalog_viewer".to_string()],
            policy_epoch: 1,
            traceparent: None,
        };
        let req: FormaPreviewRequest = serde_json::from_value(json!({
            "manifest_toml": "",
            "models_toml": ""
        }))
        .expect("expected_sha256 defaults to empty string");
        assert!(req.expected_sha256.is_empty());

        let err = stub
            .preview_forma_revision(&auth, req)
            .await
            .expect_err("default preview_forma_revision must return 404");
        assert_eq!(err.problem.status, 404);
    }

    #[test]
    fn foundation_shared_surface_helpers_cover_schemas_args_coercion_sse_and_tables() {
        let make_op = |schema: &str, contract_id: &str| DiscoveredOperation {
            contract_id: contract_id.to_string(),
            schema: schema.to_string(),
            proc: contract_id.split('.').nth(1).unwrap_or(contract_id).to_string(),
            primitive: "query".to_string(),
            summary: String::new(),
            args: "()".to_string(),
            arg_specs: vec![],
            returns: "table".to_string(),
            idempotent: true,
            read_only: true,
            is_resource: false,
            resource_key_columns: vec![],
            is_task: false,
            mcp_tier: "core".to_string(),
        };

        let env = DiscoveryEnvelope {
            schema_version: "3.3".to_string(),
            surface: "tui".to_string(),
            policy_epoch: 1,
            operations: vec![
                make_op("inventory", "inventory.list_bins"),
                make_op("catalog", "catalog.list_items"),
                make_op("desk", "desk.list_work_items"),
                make_op("catalog", "catalog.get_item"),
                make_op("atelier", "atelier.list_projects"),
            ],
            type_catalog: TypeCatalog::default(),
            error_catalog: vec![],
        };
        assert_eq!(
            env.discovered_schemas(),
            vec![
                "desk".to_string(),
                "atelier".to_string(),
                "catalog".to_string(),
                "inventory".to_string(),
            ]
        );

        let mut catalog = TypeCatalog::new();
        let mut prio_facets = Map::new();
        prio_facets.insert("minimum".into(), json!(0));
        prio_facets.insert("maximum".into(), json!(4));
        catalog.insert(
            "desk.work_priority",
            TypeCatalogEntry {
                kind: "domain".into(),
                base: Some("smallint".into()),
                enum_labels: None,
                facets: prio_facets,
            },
        );
        catalog.insert(
            "desk.work_item_status",
            TypeCatalogEntry {
                kind: "enum".into(),
                base: None,
                enum_labels: Some(vec!["open".into(), "assigned".into(), "done".into()]),
                facets: Map::new(),
            },
        );
        catalog.insert(
            "runtime.bounded_tstzrange",
            TypeCatalogEntry {
                kind: "domain".into(),
                base: Some("tstzrange".into()),
                enum_labels: None,
                facets: Map::new(),
            },
        );
        catalog.insert(
            "runtime.sha256_bytes",
            TypeCatalogEntry {
                kind: "domain".into(),
                base: Some("bytea".into()),
                enum_labels: None,
                facets: Map::new(),
            },
        );

        assert_eq!(
            catalog.to_json_schema("desk.work_priority"),
            json!({"type": "integer", "minimum": 0, "maximum": 4})
        );
        assert_eq!(
            catalog.enum_labels("desk.work_item_status"),
            Some(&["open".to_string(), "assigned".to_string(), "done".to_string()][..])
        );
        assert_eq!(
            catalog.coerce_arg("desk.work_priority", "2").unwrap(),
            json!(2)
        );
        assert_eq!(
            catalog.coerce_arg("desk.work_item_status", "open").unwrap(),
            json!("open")
        );
        assert!(catalog.coerce_arg("desk.work_item_status", "bogus").is_err());
        assert_eq!(
            catalog
                .coerce_arg(
                    "runtime.bounded_tstzrange",
                    "[2026-06-01T10:00:00Z,2026-06-01T11:00:00Z)"
                )
                .unwrap(),
            json!({"start": "2026-06-01T10:00:00Z", "end": "2026-06-01T11:00:00Z"})
        );
        let hex64 = "a".repeat(64);
        assert_eq!(
            catalog
                .coerce_arg("runtime.sha256_bytes", &hex64.to_ascii_uppercase())
                .unwrap(),
            json!(hex64)
        );
        assert!(catalog.coerce_arg("runtime.sha256_bytes", "deadbeef").is_err());
        assert_eq!(catalog.coerce_arg("integer", "42").unwrap(), json!(42));
        assert_eq!(catalog.coerce_arg("bigint", "-9001").unwrap(), json!(-9001));
        assert_eq!(catalog.coerce_arg("numeric(12,2)", "12.34").unwrap(), json!(12.34));
        assert_eq!(catalog.coerce_arg("boolean", "on").unwrap(), json!(true));
        assert_eq!(catalog.coerce_arg("text", "00123").unwrap(), json!("00123"));
        assert!(catalog.coerce_arg("integer", "abc").is_err());

        let op_with_specs = DiscoveredOperation {
            contract_id: "desk.create_work_item".into(),
            schema: "desk".into(),
            proc: "create_work_item".into(),
            primitive: "command".into(),
            summary: String::new(),
            args: String::new(),
            arg_specs: vec![OperationArgSpec {
                name: "priority".into(),
                type_ref: "desk.work_priority".into(),
                required: false,
            }],
            returns: "runtime.strict_command_receipt_v1".into(),
            idempotent: true,
            read_only: false,
            is_resource: false,
            resource_key_columns: vec![],
            is_task: true,
            mcp_tier: "core".into(),
        };
        let defs = catalog.defs_for_operations(&[op_with_specs]);
        assert_eq!(defs.len(), 1);
        assert!(defs.contains_key("desk.work_priority"));

        let desk_sse = json!({
            "events": [{ "contract_id": "desk.event_work_item_created" }]
        });
        assert!(!sse_payload_matches_schema(&desk_sse, "catalog"));
        assert!(sse_payload_matches_schema(&desk_sse, "desk"));
        assert!(!sse_payload_matches_schema(&json!({"events": []}), "desk"));
        assert!(!sse_payload_matches_schema(
            &json!({"events": [{"channel": "x"}]}),
            "desk"
        ));

        let (h1, r1) = json_to_generic_table(&json!([
            {"sku": "A1", "note": null},
            {"sku": "B2", "note": "ok"}
        ]));
        assert_eq!(h1, vec!["note", "sku"]);
        assert_eq!(r1, vec![vec!["-", "A1"], vec!["ok", "B2"]]);

        let (h2, r2) = json_to_generic_table(&json!({
            "items": [{"sku": "C3", "qty": null}]
        }));
        assert_eq!(h2, vec!["qty", "sku"]);
        assert_eq!(r2, vec![vec!["-", "C3"]]);

        let (h3, r3) = json_to_generic_table(&json!([{"b": 1}, {"a": 2}]));
        assert_eq!(h3, vec!["a", "b"]);
        assert_eq!(r3, vec![vec!["-", "1"], vec!["2", "-"]]);

        let (h4, r4) = json_to_generic_table(&json!([]));
        assert!(h4.is_empty());
        assert!(r4.is_empty());
    }

    #[test]
    fn problem_details_effective_retry_after_secs_covers_429_503_and_overrides() {
        let mut p = ProblemDetails {
            r#type: "urn:pgaaf:error:quota-exceeded".into(),
            title: "Quota Exceeded".into(),
            status: 429,
            instance: "c1".into(),
            cli_exit_code: 75,
            mcp_is_error: true,
            retryable: true,
            detail: "limit".into(),
            correlation_id: "c1".into(),
            quota_dimension: None,
            limit: None,
            current: None,
            retry_after_secs: None,
        };
        assert_eq!(p.effective_retry_after_secs(), Some(1));
        p.retry_after_secs = Some(7);
        assert_eq!(p.effective_retry_after_secs(), Some(7));
        p.retry_after_secs = Some(0);
        assert_eq!(p.effective_retry_after_secs(), Some(1));
        p.retry_after_secs = None;
        p.status = 503;
        assert_eq!(p.effective_retry_after_secs(), Some(1));
        p.status = 400;
        assert_eq!(p.effective_retry_after_secs(), None);
    }
}
