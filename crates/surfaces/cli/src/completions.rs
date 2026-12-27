#![forbid(unsafe_code)]

use crate::{STATIC_RESERVED_SUBCOMMANDS, operation_arg_specs};
use pgaaf_foundation::{DiscoveredOperation, DiscoveryEnvelope, TypeCatalog};
use std::collections::BTreeSet;

/// Returns non-empty enum label values for a parameter `type_ref`, if cataloged as an enum.
pub(crate) fn enum_possible_values_for_arg(
    catalog: &TypeCatalog,
    type_ref: &str,
) -> Option<Vec<String>> {
    let labels = catalog.enum_labels(type_ref)?;
    if labels.is_empty() {
        None
    } else {
        Some(labels.to_vec())
    }
}

fn non_reserved_schemas(envelope: &DiscoveryEnvelope) -> Vec<String> {
    let mut schemas = BTreeSet::new();
    for op in &envelope.operations {
        if !is_callable_operation(op) {
            continue;
        }
        if STATIC_RESERVED_SUBCOMMANDS.contains(&op.schema.as_str()) {
            continue;
        }
        schemas.insert(op.schema.clone());
    }
    schemas.into_iter().collect()
}

fn is_callable_operation(op: &DiscoveredOperation) -> bool {
    op.primitive == "command" || op.primitive == "query"
}

fn ops_in_schema<'a>(
    envelope: &'a DiscoveryEnvelope,
    schema: &str,
) -> Vec<&'a DiscoveredOperation> {
    if STATIC_RESERVED_SUBCOMMANDS.contains(&schema) {
        return Vec::new();
    }
    envelope
        .operations
        .iter()
        .filter(|op| is_callable_operation(op) && op.schema == schema)
        .collect()
}

fn find_operation<'a>(
    envelope: &'a DiscoveryEnvelope,
    schema: &str,
    proc_or_alias: &str,
) -> Option<&'a DiscoveredOperation> {
    ops_in_schema(envelope, schema).into_iter().find(|op| {
        op.proc == proc_or_alias || op.proc.replace('_', "-") == proc_or_alias
    })
}

fn proc_candidates(ops: &[&DiscoveredOperation], prefix: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    for op in ops {
        if op.proc.starts_with(prefix) {
            out.insert(op.proc.clone());
        }
        let kebab = op.proc.replace('_', "-");
        if kebab != op.proc && kebab.starts_with(prefix) {
            out.insert(kebab);
        }
    }
    out.into_iter().collect()
}

fn operation_flags(op: &DiscoveredOperation) -> Vec<String> {
    let mut flags = BTreeSet::new();
    flags.insert("--input".to_string());
    if op.primitive == "command" {
        flags.insert("--idempotency-key".to_string());
    }
    if op.is_resource {
        flags.insert("--resource-key".to_string());
    }
    for (_param_name, flag) in operation_arg_specs(op) {
        flags.insert(format!("--{flag}"));
    }
    flags.into_iter().collect()
}

fn enum_values_for_flag(
    envelope: &DiscoveryEnvelope,
    op: &DiscoveredOperation,
    flag: &str,
) -> Option<Vec<String>> {
    let flag_name = flag.strip_prefix("--")?;
    let spec = op
        .arg_specs
        .iter()
        .find(|s| s.name != "idempotency_key" && s.name.replace('_', "-") == flag_name)?;
    enum_possible_values_for_arg(&envelope.type_catalog, &spec.type_ref)
}

fn complete_operation_args(
    envelope: &DiscoveryEnvelope,
    op: &DiscoveredOperation,
    rest: &[&str],
) -> Vec<String> {
    let last = rest.last().copied().unwrap_or("");
    if let Some((flag, val_prefix)) = last.split_once('=')
        && let Some(labels) = enum_values_for_flag(envelope, op, flag)
    {
        return labels
            .into_iter()
            .filter(|label| label.starts_with(val_prefix))
            .map(|label| format!("{flag}={label}"))
            .collect();
    }
    if let Some(labels) = enum_values_for_flag(envelope, op, last) {
        return labels;
    }
    if rest.len() >= 2
        && !last.starts_with('-')
        && let Some(labels) = enum_values_for_flag(envelope, op, rest[rest.len() - 2])
    {
        return labels
            .into_iter()
            .filter(|label| label.starts_with(last))
            .collect();
    }
    let prefix = if last.starts_with('-') { last } else { "" };
    operation_flags(op)
        .into_iter()
        .filter(|flag| flag.starts_with(prefix))
        .collect()
}

/// Computes deterministic dynamic shell completion candidates from a cached `DiscoveryEnvelope`.
///
/// Accepts `words` with or without a leading `"pgaaf"` binary token and returns sorted,
/// deduplicated candidates for:
/// - top-level non-reserved schema names
/// - `<schema> <proc>` subcommand names and kebab-case aliases
/// - `--<flag>` flags (`--input`, `--idempotency-key`, `--resource-key`, and parameter flags)
/// - enum value labels backed by `envelope.type_catalog`
pub fn dynamic_completion_candidates(envelope: &DiscoveryEnvelope, words: &[&str]) -> Vec<String> {
    let tokens = match words.first().copied() {
        Some("pgaaf") => &words[1..],
        _ => words,
    };
    match tokens {
        [] => non_reserved_schemas(envelope),
        [first] => {
            if STATIC_RESERVED_SUBCOMMANDS.contains(first) {
                return Vec::new();
            }
            let ops = ops_in_schema(envelope, first);
            if !ops.is_empty() {
                proc_candidates(&ops, "")
            } else {
                non_reserved_schemas(envelope)
                    .into_iter()
                    .filter(|s| s.starts_with(first))
                    .collect()
            }
        }
        [schema, proc_token] => {
            if let Some(op) = find_operation(envelope, schema, proc_token) {
                operation_flags(op)
            } else {
                let ops = ops_in_schema(envelope, schema);
                proc_candidates(&ops, proc_token)
            }
        }
        [schema, proc_token, rest @ ..] => match find_operation(envelope, schema, proc_token) {
            Some(op) => complete_operation_args(envelope, op, rest),
            None => Vec::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_foundation::{OperationArgSpec, TypeCatalogEntry};
    use serde_json::Map;

    fn sample_envelope() -> DiscoveryEnvelope {
        let mut catalog = TypeCatalog::new();
        catalog.insert(
            "desk.work_status",
            TypeCatalogEntry {
                kind: "enum".into(),
                base: None,
                enum_labels: Some(vec!["open".into(), "in_progress".into(), "closed".into()]),
                facets: Map::new(),
            },
        );
        catalog.insert(
            "desk.empty_enum",
            TypeCatalogEntry {
                kind: "enum".into(),
                base: None,
                enum_labels: Some(vec![]),
                facets: Map::new(),
            },
        );
        catalog.insert(
            "desk.positive_int",
            TypeCatalogEntry {
                kind: "domain".into(),
                base: Some("integer".into()),
                enum_labels: None,
                facets: Map::new(),
            },
        );

        DiscoveryEnvelope {
            schema_version: "3.3".into(),
            surface: "cli".into(),
            policy_epoch: 1,
            operations: vec![
                DiscoveredOperation {
                    contract_id: "desk.create_work_item".into(),
                    schema: "desk".into(),
                    proc: "create_work_item".into(),
                    primitive: "command".into(),
                    summary: "Create work item".into(),
                    args: "".into(),
                    arg_specs: vec![
                        OperationArgSpec {
                            name: "idempotency_key".into(),
                            type_ref: "text".into(),
                            required: true,
                        },
                        OperationArgSpec {
                            name: "title".into(),
                            type_ref: "text".into(),
                            required: true,
                        },
                        OperationArgSpec {
                            name: "item_status".into(),
                            type_ref: "desk.work_status".into(),
                            required: false,
                        },
                    ],
                    returns: "runtime.strict_command_receipt_v1".into(),
                    idempotent: true,
                    read_only: false,
                    is_resource: true,
                    resource_key_columns: vec!["id".into()],
                    is_task: false,
                    mcp_tier: "core".into(),
                },
                DiscoveredOperation {
                    contract_id: "alpha.list_items".into(),
                    schema: "alpha".into(),
                    proc: "list_items".into(),
                    primitive: "query".into(),
                    summary: "List items".into(),
                    args: "".into(),
                    arg_specs: vec![OperationArgSpec {
                        name: "limit_count".into(),
                        type_ref: "desk.positive_int".into(),
                        required: false,
                    }],
                    returns: "jsonb".into(),
                    idempotent: true,
                    read_only: true,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".into(),
                },
                DiscoveredOperation {
                    contract_id: "alpha.item_event".into(),
                    schema: "alpha".into(),
                    proc: "item_event".into(),
                    primitive: "event".into(),
                    summary: "Non-callable event".into(),
                    args: "".into(),
                    arg_specs: vec![],
                    returns: "jsonb".into(),
                    idempotent: true,
                    read_only: true,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".into(),
                },
                DiscoveredOperation {
                    contract_id: "completions.shadow".into(),
                    schema: "completions".into(),
                    proc: "shadow".into(),
                    primitive: "command".into(),
                    summary: "Reserved name must be excluded".into(),
                    args: "".into(),
                    arg_specs: vec![],
                    returns: "jsonb".into(),
                    idempotent: true,
                    read_only: false,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".into(),
                },
                DiscoveredOperation {
                    contract_id: "auth.shadow".into(),
                    schema: "auth".into(),
                    proc: "shadow".into(),
                    primitive: "command".into(),
                    summary: "Reserved name must be excluded".into(),
                    args: "".into(),
                    arg_specs: vec![],
                    returns: "jsonb".into(),
                    idempotent: true,
                    read_only: false,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".into(),
                },
            ],
            type_catalog: catalog,
            error_catalog: vec![],
        }
    }

    #[test]
    fn top_level_schemas_are_sorted_deduped_and_exclude_reserved() {
        let env = sample_envelope();
        assert_eq!(dynamic_completion_candidates(&env, &[]), vec!["alpha", "desk"]);
        assert_eq!(
            dynamic_completion_candidates(&env, &["pgaaf"]),
            vec!["alpha", "desk"]
        );
        assert_eq!(dynamic_completion_candidates(&env, &["de"]), vec!["desk"]);
        assert!(dynamic_completion_candidates(&env, &["completions"]).is_empty());
        assert!(dynamic_completion_candidates(&env, &["auth"]).is_empty());
    }

    #[test]
    fn proc_candidates_include_snake_and_kebab_aliases() {
        let env = sample_envelope();
        assert_eq!(
            dynamic_completion_candidates(&env, &["desk"]),
            vec!["create-work-item", "create_work_item"]
        );
        assert_eq!(
            dynamic_completion_candidates(&env, &["pgaaf", "alpha", "list"]),
            vec!["list-items", "list_items"]
        );
        assert!(dynamic_completion_candidates(&env, &["alpha", "item_event"]).is_empty());
    }

    #[test]
    fn flag_candidates_respect_command_resource_and_idempotency_exclusion() {
        let env = sample_envelope();
        assert_eq!(
            dynamic_completion_candidates(&env, &["desk", "create-work-item"]),
            vec![
                "--idempotency-key",
                "--input",
                "--item-status",
                "--resource-key",
                "--title",
            ]
        );
        assert_eq!(
            dynamic_completion_candidates(&env, &["alpha", "list_items"]),
            vec!["--input", "--limit-count"]
        );
        assert_eq!(
            dynamic_completion_candidates(&env, &["desk", "create_work_item", "--it"]),
            vec!["--item-status"]
        );
    }

    #[test]
    fn enum_values_are_suggested_and_attached_via_possible_values_parser() {
        let env = sample_envelope();
        assert_eq!(
            enum_possible_values_for_arg(&env.type_catalog, "desk.work_status"),
            Some(vec!["open".into(), "in_progress".into(), "closed".into()])
        );
        assert_eq!(
            enum_possible_values_for_arg(&env.type_catalog, "desk.empty_enum"),
            None
        );
        assert_eq!(
            enum_possible_values_for_arg(&env.type_catalog, "desk.positive_int"),
            None
        );

        assert_eq!(
            dynamic_completion_candidates(&env, &["desk", "create-work-item", "--item-status"]),
            vec!["open", "in_progress", "closed"]
        );
        assert_eq!(
            dynamic_completion_candidates(
                &env,
                &["desk", "create-work-item", "--item-status", "in"]
            ),
            vec!["in_progress"]
        );
        assert_eq!(
            dynamic_completion_candidates(&env, &["desk", "create-work-item", "--item-status=op"]),
            vec!["--item-status=open"]
        );

        let cmd = crate::augment_with_dynamic_subcommands_for_completion(
            clap::Command::new("pgaaf"),
            &env,
            crate::STATIC_RESERVED_SUBCOMMANDS,
        );
        assert!(cmd.find_subcommand("completions").is_none());
        let desk = cmd.find_subcommand("desk").expect("desk subcommand");
        let proc_cmd = desk
            .find_subcommand("create_work_item")
            .expect("create_work_item subcommand");
        let status_arg = proc_cmd
            .get_arguments()
            .find(|a| a.get_id() == "item-status")
            .expect("item-status arg");
        let values: Vec<String> = status_arg
            .get_possible_values()
            .iter()
            .map(|v| v.get_name().to_string())
            .collect();
        assert_eq!(values, vec!["open", "in_progress", "closed"]);
    }
}
