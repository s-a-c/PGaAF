#![forbid(unsafe_code)]

use crate::types::operation_to_mcp_tool;
use pgaaf_foundation::{DiscoveredOperation, DiscoveryEnvelope, estimate_mcp_tokens};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const MCP_BUDGET_META_KEY: &str = "pgaaf.mcpBudget";
pub const DEFAULT_DISCOVER_LIMIT: usize = 25;
pub const MAX_DISCOVER_LIMIT: usize = 100;

/// Metadata emitted under `_meta["pgaaf.mcpBudget"]` on `tools/list` responses.
///
/// `included_count` counts only packed operation tools (excluding `reserved_tools`),
/// so `total_core_candidates == included_count + overflow_count`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpBudgetSummary {
    pub cap: usize,
    pub used_tokens: usize,
    pub included_count: usize,
    pub overflow_count: usize,
    pub overflow_schemas: Vec<String>,
    pub total_core_candidates: usize,
}

#[derive(Debug, Clone)]
pub struct PackedCoreTools {
    pub tools: Vec<Value>,
    pub budget: McpBudgetSummary,
}

/// Returns the JSON schema for the built-in `pgaaf_discover_tools` meta-tool.
pub fn builtin_discover_tools_schema() -> Value {
    json!({
        "name": "pgaaf_discover_tools",
        "description": "Search authorized extended-tier and overflow PGaAF contracts by keyword or schema.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": { "type": "string" },
                "schema": { "type": "string" },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": MAX_DISCOVER_LIMIT
                }
            }
        },
        "annotations": {
            "readOnlyHint": true,
            "idempotentHint": true
        }
    })
}

/// Returns the JSON schema for the built-in `pgaaf_invoke_tool` meta-tool.
pub fn builtin_invoke_tool_schema() -> Value {
    json!({
        "name": "pgaaf_invoke_tool",
        "description": "Invoke an authorized extended-tier or overflow PGaAF contract by contract_id.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "contract_id": { "type": "string" },
                "arguments": { "type": "object" },
                "idempotency_key": { "type": "string" }
            },
            "required": ["contract_id"]
        },
        "annotations": {
            "readOnlyHint": false,
            "idempotentHint": false
        }
    })
}

/// Builds the `tools/list` JSON-RPC result object with budget metadata attached.
pub fn build_tools_list_result(packed: &PackedCoreTools) -> Value {
    let mut meta = Map::new();
    meta.insert(
        MCP_BUDGET_META_KEY.into(),
        serde_json::to_value(&packed.budget).unwrap_or(Value::Null),
    );
    json!({
        "tools": packed.tools,
        "_meta": Value::Object(meta)
    })
}

/// Packs authorized core `command`/`query` operations into `token_cap` using
/// schema-fair round-robin selection with `reserved_tools` always retained first.
///
/// Overflow operations are never treated as an error; they are recorded in
/// `budget.overflow_count` and `budget.overflow_schemas` for retrieval via
/// `pgaaf_discover_tools`.
pub fn pack_core_tools(
    envelope: &DiscoveryEnvelope,
    reserved_tools: Vec<Value>,
    token_cap: usize,
) -> PackedCoreTools {
    let candidates = round_robin_core_operations(envelope);
    let total_core_candidates = candidates.len();

    let base_packed = converge_packed(
        &reserved_tools,
        &[],
        Vec::new(),
        total_core_candidates,
        token_cap,
    );
    let mut running_bytes = serialized_len(&build_tools_list_result(&base_packed));

    let mut accepted: Vec<(&DiscoveredOperation, Value)> = Vec::new();
    let mut overflow: Vec<&DiscoveredOperation> = Vec::new();

    for op in candidates {
        let tool = operation_to_mcp_tool(op, &envelope.type_catalog);
        let tool_bytes = serialized_len(&tool);
        let sep = usize::from(!reserved_tools.is_empty() || !accepted.is_empty());
        let candidate_bytes = running_bytes.saturating_add(tool_bytes).saturating_add(sep);
        let candidate_tokens = candidate_bytes.saturating_mul(2).div_ceil(7);

        if candidate_tokens <= token_cap {
            running_bytes = candidate_bytes;
            accepted.push((op, tool));
        } else {
            overflow.push(op);
        }
    }

    loop {
        let overflow_schemas = sorted_overflow_schemas(&overflow);
        let accepted_tools: Vec<Value> = accepted.iter().map(|(_, v)| v.clone()).collect();
        let packed = converge_packed(
            &reserved_tools,
            &accepted_tools,
            overflow_schemas,
            total_core_candidates,
            token_cap,
        );
        if packed.budget.used_tokens <= token_cap {
            return packed;
        }
        if accepted.is_empty() {
            return trim_overflow_schemas_to_fit(
                &reserved_tools,
                packed,
                total_core_candidates,
                token_cap,
            );
        }
        if let Some((op, _)) = accepted.pop() {
            overflow.push(op);
        }
    }
}

/// Filters authorized `command`/`query` operations for `pgaaf_discover_tools`.
pub fn filter_discover_tools(
    envelope: &DiscoveryEnvelope,
    query: &str,
    schema_filter: Option<&str>,
    limit: Option<usize>,
) -> Value {
    let query_lower = query.trim().to_ascii_lowercase();
    let schema_lower = schema_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    let mut matches: Vec<&DiscoveredOperation> = envelope
        .operations
        .iter()
        .filter(|op| is_tool_primitive(op))
        .filter(|op| match schema_lower.as_deref() {
            Some(target) => op.schema.to_ascii_lowercase() == target,
            None => true,
        })
        .filter(|op| {
            query_lower.is_empty()
                || op.contract_id.to_ascii_lowercase().contains(&query_lower)
                || op.summary.to_ascii_lowercase().contains(&query_lower)
        })
        .collect();

    matches.sort_by(|a, b| a.contract_id.cmp(&b.contract_id));

    let total_matches = matches.len();
    let effective_limit = limit
        .unwrap_or(DEFAULT_DISCOVER_LIMIT)
        .clamp(1, MAX_DISCOVER_LIMIT);
    let truncated = total_matches > effective_limit;

    let tools: Vec<Value> = matches
        .into_iter()
        .take(effective_limit)
        .map(|op| operation_to_mcp_tool(op, &envelope.type_catalog))
        .collect();

    json!({
        "tools": tools,
        "totalMatches": total_matches,
        "truncated": truncated
    })
}

fn is_tool_primitive(op: &DiscoveredOperation) -> bool {
    op.primitive == "command" || op.primitive == "query"
}

fn serialized_len(value: &Value) -> usize {
    serde_json::to_string(value).map(|s| s.len()).unwrap_or(0)
}

fn round_robin_core_operations(envelope: &DiscoveryEnvelope) -> Vec<&DiscoveredOperation> {
    let mut by_schema: BTreeMap<&str, Vec<&DiscoveredOperation>> = BTreeMap::new();
    for op in &envelope.operations {
        if is_tool_primitive(op) && !op.schema.is_empty() {
            by_schema.entry(op.schema.as_str()).or_default().push(op);
        }
    }
    for ops in by_schema.values_mut() {
        ops.sort_by_key(|op| (!op.is_resource, op.contract_id.as_str()));
    }

    let ordered_schemas = envelope.discovered_schemas();
    let queues: Vec<Vec<&DiscoveredOperation>> = ordered_schemas
        .iter()
        .filter_map(|schema| by_schema.remove(schema.as_str()))
        .collect();

    let total: usize = queues.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity(total);
    let mut round = 0usize;
    loop {
        let mut pushed = false;
        for q in &queues {
            if let Some(op) = q.get(round) {
                out.push(*op);
                pushed = true;
            }
        }
        if !pushed {
            break;
        }
        round += 1;
    }
    out
}

fn sorted_overflow_schemas(overflow_ops: &[&DiscoveredOperation]) -> Vec<String> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    for op in overflow_ops {
        set.insert(op.schema.clone());
    }
    set.into_iter().collect()
}

fn trim_overflow_schemas_to_fit(
    reserved_tools: &[Value],
    initial: PackedCoreTools,
    total_core_candidates: usize,
    token_cap: usize,
) -> PackedCoreTools {
    if initial.budget.overflow_schemas.is_empty() {
        return initial;
    }
    let all_schemas = initial.budget.overflow_schemas;
    let empty_packed = converge_packed(
        reserved_tools,
        &[],
        Vec::new(),
        total_core_candidates,
        token_cap,
    );
    if empty_packed.budget.used_tokens > token_cap {
        return empty_packed;
    }

    let mut lo = 0usize;
    let mut hi = all_schemas.len();
    let mut best = empty_packed;
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let candidate = converge_packed(
            reserved_tools,
            &[],
            all_schemas[..mid].to_vec(),
            total_core_candidates,
            token_cap,
        );
        if candidate.budget.used_tokens <= token_cap {
            best = candidate;
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    best
}

fn converge_packed(
    reserved_tools: &[Value],
    accepted_tools: &[Value],
    overflow_schemas: Vec<String>,
    total_core_candidates: usize,
    token_cap: usize,
) -> PackedCoreTools {
    let mut tools = Vec::with_capacity(reserved_tools.len() + accepted_tools.len());
    tools.extend(reserved_tools.iter().cloned());
    tools.extend(accepted_tools.iter().cloned());

    let included_count = accepted_tools.len();
    let mut used_tokens = 0usize;
    let mut packed = PackedCoreTools {
        tools,
        budget: McpBudgetSummary {
            cap: token_cap,
            used_tokens,
            included_count,
            overflow_count: total_core_candidates.saturating_sub(included_count),
            overflow_schemas,
            total_core_candidates,
        },
    };

    for _ in 0..8 {
        let measured = estimate_mcp_tokens(&build_tools_list_result(&packed));
        if measured == used_tokens {
            break;
        }
        used_tokens = measured;
        packed.budget.used_tokens = measured;
    }
    packed
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_foundation::{OperationArgSpec, TypeCatalog};

    fn make_op(
        schema: &str,
        proc_name: &str,
        primitive: &str,
        is_resource: bool,
        summary: &str,
    ) -> DiscoveredOperation {
        DiscoveredOperation {
            contract_id: format!("{schema}.{proc_name}"),
            schema: schema.to_string(),
            proc: proc_name.to_string(),
            primitive: primitive.to_string(),
            summary: summary.to_string(),
            args: "p_name text".to_string(),
            arg_specs: vec![
                OperationArgSpec {
                    name: "name".to_string(),
                    type_ref: "text".to_string(),
                    required: true,
                },
                OperationArgSpec {
                    name: "note".to_string(),
                    type_ref: "text".to_string(),
                    required: false,
                },
            ],
            returns: "jsonb".to_string(),
            idempotent: primitive == "query",
            read_only: primitive == "query",
            is_resource,
            resource_key_columns: if is_resource {
                vec!["public_id".to_string()]
            } else {
                vec![]
            },
            is_task: false,
            mcp_tier: "core".to_string(),
        }
    }

    fn make_envelope(operations: Vec<DiscoveredOperation>) -> DiscoveryEnvelope {
        DiscoveryEnvelope {
            schema_version: "3.3".to_string(),
            surface: "mcp".to_string(),
            policy_epoch: 1,
            operations,
            type_catalog: TypeCatalog::default(),
            error_catalog: vec![],
        }
    }

    fn reserved_pair() -> Vec<Value> {
        vec![builtin_discover_tools_schema(), builtin_invoke_tool_schema()]
    }

    #[test]
    fn multi_app_packing_is_deterministic_fair_and_within_4000_tokens() {
        let schemas = ["alpha", "beta", "gamma", "delta", "epsilon", "desk"];
        let mut ops = Vec::new();
        let long_summary = "Executes a deterministic domain operation with structured validation and audit tracking across mounted schemas.";
        for schema in schemas {
            for idx in 0..8 {
                let is_resource = idx == 7;
                let primitive = if idx % 2 == 0 { "command" } else { "query" };
                ops.push(make_op(
                    schema,
                    &format!("op_{idx:02}"),
                    primitive,
                    is_resource,
                    &format!("{schema} operation {idx}: {long_summary}"),
                ));
            }
        }
        // Non-tool primitives must be ignored by packing.
        ops.push(make_op("alpha", "evt_created", "event", false, "ignored event"));

        let envelope = make_envelope(ops);
        let packed_a = pack_core_tools(&envelope, reserved_pair(), 4_000);
        let packed_b = pack_core_tools(&envelope, reserved_pair(), 4_000);
        let result_a = build_tools_list_result(&packed_a);
        let result_b = build_tools_list_result(&packed_b);

        assert_eq!(result_a, result_b, "packing must be deterministic");
        let exact_tokens = estimate_mcp_tokens(&result_a);
        assert!(
            exact_tokens <= 4_000,
            "expected <= 4000 tokens, got {exact_tokens}"
        );
        assert_eq!(packed_a.budget.cap, 4_000);
        assert_eq!(packed_a.budget.used_tokens, exact_tokens);
        assert_eq!(packed_a.budget.total_core_candidates, 48);
        assert_eq!(
            packed_a.budget.total_core_candidates,
            packed_a.budget.included_count + packed_a.budget.overflow_count
        );
        assert!(packed_a.budget.overflow_count > 0);
        assert_eq!(packed_a.budget.overflow_schemas.len(), 6);
        assert_eq!(
            packed_a.budget.overflow_schemas,
            vec!["alpha", "beta", "delta", "desk", "epsilon", "gamma"]
        );

        // Verify reserved tools sit first, followed by round-robin starting with desk resource op.
        assert_eq!(packed_a.tools[0]["name"], "pgaaf_discover_tools");
        assert_eq!(packed_a.tools[1]["name"], "pgaaf_invoke_tool");
        let round_zero: Vec<&str> = packed_a.tools[2..8]
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert_eq!(
            round_zero,
            vec![
                "desk.op_07",
                "alpha.op_07",
                "beta.op_07",
                "delta.op_07",
                "epsilon.op_07",
                "gamma.op_07",
            ]
        );

        // Every schema must appear equally or within 1 tool of every other schema.
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for tool in &packed_a.tools[2..] {
            let name = tool["name"].as_str().unwrap();
            let schema = name.split('.').next().unwrap();
            *counts.entry(schema).or_default() += 1;
        }
        assert_eq!(counts.len(), 6);
        let min_c = *counts.values().min().unwrap();
        let max_c = *counts.values().max().unwrap();
        assert!(
            max_c - min_c <= 1,
            "expected fair round-robin counts, got {counts:?}"
        );
        assert_eq!(
            result_a["_meta"][MCP_BUDGET_META_KEY],
            serde_json::to_value(&packed_a.budget).unwrap()
        );
    }

    #[test]
    fn overflow_metadata_is_exact_when_all_ops_fit() {
        let ops = vec![
            make_op("desk", "get_item", "query", true, "Get item"),
            make_op("alpha", "create_item", "command", false, "Create item"),
        ];
        let envelope = make_envelope(ops);
        let packed = pack_core_tools(&envelope, reserved_pair(), 4_000);
        let result = build_tools_list_result(&packed);

        assert_eq!(packed.budget.total_core_candidates, 2);
        assert_eq!(packed.budget.included_count, 2);
        assert_eq!(packed.budget.overflow_count, 0);
        assert!(packed.budget.overflow_schemas.is_empty());
        assert_eq!(packed.budget.used_tokens, estimate_mcp_tokens(&result));
        assert!(packed.budget.used_tokens <= 4_000);
        assert_eq!(packed.tools.len(), 4);
    }

    #[test]
    fn reserved_meta_tools_retained_under_tight_cap() {
        let ops = vec![
            make_op("desk", "create_item", "command", false, "Create item"),
            make_op("alpha", "list_items", "query", false, "List items"),
            make_op("beta", "delete_item", "command", false, "Delete item"),
        ];
        let envelope = make_envelope(ops);
        let packed = pack_core_tools(&envelope, reserved_pair(), 10);
        let result = build_tools_list_result(&packed);

        assert_eq!(packed.tools.len(), 2);
        assert_eq!(packed.tools[0]["name"], "pgaaf_discover_tools");
        assert_eq!(packed.tools[1]["name"], "pgaaf_invoke_tool");
        assert_eq!(packed.budget.included_count, 0);
        assert_eq!(packed.budget.overflow_count, 3);
        assert_eq!(packed.budget.total_core_candidates, 3);
        assert!(
            packed.budget.overflow_schemas.is_empty(),
            "overflowSchemas must be trimmed under a cap smaller than reserved meta-tools"
        );
        assert_eq!(packed.budget.used_tokens, estimate_mcp_tokens(&result));
    }

    #[test]
    fn filter_discover_tools_filters_sorts_and_clamps_limit() {
        let mut ops = vec![
            make_op("alpha", "evt_skip", "event", false, "Matching event ignored"),
            make_op("beta", "sync_records", "command", false, "Synchronize records"),
            make_op("ALPHA", "list_widgets", "query", false, "List widgets"),
            make_op("desk", "find_widget", "query", true, "Find single widget"),
        ];
        for idx in 0..120 {
            ops.push(make_op(
                "gamma",
                &format!("item_{idx:03}"),
                "query",
                false,
                "Bulk catalog item",
            ));
        }
        let envelope = make_envelope(ops);

        // Query + case-insensitive schema filter.
        let by_schema = filter_discover_tools(&envelope, "widget", Some("alpha"), None);
        assert_eq!(by_schema["totalMatches"], 1);
        assert_eq!(by_schema["truncated"], false);
        assert_eq!(by_schema["tools"][0]["name"], "ALPHA.list_widgets");

        // Query across schemas, sorted deterministically by contract_id.
        let by_query = filter_discover_tools(&envelope, "widget", None, None);
        assert_eq!(by_query["totalMatches"], 2);
        assert_eq!(by_query["truncated"], false);
        assert_eq!(by_query["tools"][0]["name"], "ALPHA.list_widgets");
        assert_eq!(by_query["tools"][1]["name"], "desk.find_widget");

        // Default limit (25).
        let default_lim = filter_discover_tools(&envelope, "bulk", Some("gamma"), None);
        assert_eq!(default_lim["totalMatches"], 120);
        assert_eq!(default_lim["truncated"], true);
        assert_eq!(default_lim["tools"].as_array().unwrap().len(), DEFAULT_DISCOVER_LIMIT);

        // Clamp 0 -> 1.
        let min_lim = filter_discover_tools(&envelope, "bulk", Some("gamma"), Some(0));
        assert_eq!(min_lim["totalMatches"], 120);
        assert_eq!(min_lim["truncated"], true);
        assert_eq!(min_lim["tools"].as_array().unwrap().len(), 1);

        // Clamp 500 -> MAX_DISCOVER_LIMIT (100).
        let max_lim = filter_discover_tools(&envelope, "bulk", Some("gamma"), Some(500));
        assert_eq!(max_lim["totalMatches"], 120);
        assert_eq!(max_lim["truncated"], true);
        assert_eq!(max_lim["tools"].as_array().unwrap().len(), MAX_DISCOVER_LIMIT);
    }

    #[test]
    fn overflow_schemas_are_trimmed_when_many_long_schemas_exceed_token_cap() {
        let ops: Vec<DiscoveredOperation> = (0..250)
            .map(|idx| {
                let schema = format!("s{idx:03}_{}", "x".repeat(58));
                assert_eq!(schema.len(), 63);
                make_op(&schema, "op", "command", false, "Overflowing schema op")
            })
            .collect();
        let envelope = make_envelope(ops);
        let reserved = vec![builtin_discover_tools_schema(), builtin_invoke_tool_schema()];
        let packed = pack_core_tools(&envelope, reserved, 4_000);
        let result = build_tools_list_result(&packed);
        let tokens = estimate_mcp_tokens(&result);

        assert!(
            tokens <= 4_000,
            "expected trimmed overflowSchemas listing <= 4,000 tokens, got {tokens}"
        );
        assert_eq!(packed.budget.used_tokens, tokens);
        assert_eq!(packed.budget.total_core_candidates, 250);
        assert_eq!(
            packed.budget.included_count + packed.budget.overflow_count,
            250
        );
        assert_eq!(packed.budget.included_count, 0);
        assert_eq!(packed.budget.overflow_count, 250);
        assert!(packed.budget.overflow_schemas.len() < 250);
    }
}
