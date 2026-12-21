use pgaaf_forma::compat::{
    CompatibilityReport, CompatibilityVerdict, RollbackCompatibility, diff_ir,
};
use pgaaf_forma::ir::{ColumnDef, FormaIR, PolicyDef, SidecarConvergence, SidecarDef};
use std::path::Path;

fn load_atelier_ir() -> FormaIR {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../forma/atelier/forma.toml");
    FormaIR::load_from_manifest(&manifest).expect("load atelier IR")
}

#[test]
fn identical_ir_produces_compatible_empty_report() {
    let ir = load_atelier_ir();
    let r1 = diff_ir(&ir, &ir).expect("diff identical");
    let r2 = diff_ir(&ir, &ir).expect("diff identical 2");
    assert_eq!(r1, r2);
    assert_eq!(r1.verdict, CompatibilityVerdict::Compatible);
    assert_eq!(r1.rollback_compatibility, RollbackCompatibility::Safe);
    assert!(r1.changes.is_empty());
    assert_eq!(r1.from_sha256, r1.to_sha256);
}

#[test]
fn enum_append_and_sidecar_require_expand_contract_with_facet_hidden_rollback() {
    let from = load_atelier_ir();
    let mut to = from.clone();
    to.enums
        .get_mut("release_channel")
        .unwrap()
        .labels
        .push("nightly".to_string());
    to.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "owner_team".to_string(),
            pg_type: "text".to_string(),
            default: "'platform'".to_string(),
            check: Some("pg_catalog.char_length(owner_team) > 0".to_string()),
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });

    let report = diff_ir(&from, &to).expect("diff expand-contract");
    assert_eq!(report.verdict, CompatibilityVerdict::ExpandContractRequired);
    assert_eq!(
        report.rollback_compatibility,
        RollbackCompatibility::FacetHiddenEnumLabels
    );
    assert_eq!(report.breaking_count, 0);
    assert_eq!(report.expand_contract_count, 2);
    assert!(report.changes.iter().any(|c| c.code == "enum_labels_added"));
    assert!(report.changes.iter().any(|c| c.code == "sidecar_added"));

    let json = report.to_pretty_json().expect("serialize json");
    let parsed: CompatibilityReport = serde_json::from_str(&json).expect("roundtrip json");
    assert_eq!(parsed, report);
}

#[test]
fn breaking_changes_detected_across_domains_enums_columns_and_views() {
    let from = load_atelier_ir();
    let mut to = from.clone();

    to.domains.get_mut("project_title").unwrap().max_len = Some(80);
    to.enums.get_mut("release_channel").unwrap().labels.pop();
    to.views.remove("v_project_ast_entities");
    to.entities
        .get_mut("model_project")
        .unwrap()
        .columns
        .push(ColumnDef {
            name: "mandatory_no_default".to_string(),
            pg_type: Some("text".to_string()),
            domain: None,
            enum_ref: None,
            default: None,
            check: None,
            generated_virtual: None,
            nullable: false,
        });

    let report = diff_ir(&from, &to).expect("diff breaking");
    assert!(report.is_breaking());
    assert_eq!(
        report.rollback_compatibility,
        RollbackCompatibility::DataLossOrBreaking
    );
    assert!(
        report
            .changes
            .iter()
            .any(|c| c.code == "domain_constraint_tightened")
    );
    assert!(
        report
            .changes
            .iter()
            .any(|c| c.code == "enum_labels_removed")
    );
    assert!(report.changes.iter().any(|c| c.code == "view_removed"));
    assert!(
        report
            .changes
            .iter()
            .any(|c| c.code == "column_added_without_default_or_sidecar")
    );
}

#[test]
fn domain_widening_is_non_breaking_forward_but_data_loss_on_rollback() {
    let from = load_atelier_ir();
    let mut to = from.clone();
    to.domains.get_mut("project_title").unwrap().max_len = Some(320);

    let report = diff_ir(&from, &to).expect("diff widened");
    assert_eq!(report.verdict, CompatibilityVerdict::Compatible);
    assert_eq!(
        report.rollback_compatibility,
        RollbackCompatibility::DataLossOrBreaking
    );
    assert!(
        report
            .changes
            .iter()
            .any(|c| c.code == "domain_constraint_widened")
    );
}

#[test]
fn query_resource_keys_removal_is_breaking_and_addition_is_non_breaking() {
    let mut from = load_atelier_ir();
    from.queries
        .get_mut("list_projects")
        .unwrap()
        .resource_key_columns = vec!["public_id".to_string()];

    let mut to_removed = from.clone();
    to_removed
        .queries
        .get_mut("list_projects")
        .unwrap()
        .resource_key_columns
        .clear();
    let r_rem = diff_ir(&from, &to_removed).expect("diff resource removed");
    assert!(r_rem.is_breaking());
    assert!(
        r_rem
            .changes
            .iter()
            .any(|c| c.code == "query_resource_keys_changed")
    );

    let base = load_atelier_ir();
    let mut to_added = base.clone();
    to_added
        .queries
        .get_mut("list_projects")
        .unwrap()
        .resource_key_columns = vec!["public_id".to_string()];
    let r_add = diff_ir(&base, &to_added).expect("diff resource added");
    assert!(!r_add.is_breaking());
    assert!(
        r_add
            .changes
            .iter()
            .any(|c| c.code == "query_resource_keys_added")
    );
}

#[test]
fn event_and_policy_role_tightening_are_breaking_while_widening_is_compatible() {
    let mut from = load_atelier_ir();
    let ev_name = from.events.keys().next().expect("atelier event").clone();
    from.events.get_mut(&ev_name).unwrap().required_roles =
        vec!["atelier_author".to_string(), "atelier_viewer".to_string()];
    from.policies.insert(
        "project_access".to_string(),
        PolicyDef {
            summary: "Project access policy".to_string(),
            required_roles: vec!["atelier_author".to_string(), "atelier_viewer".to_string()],
            surface_visibility: vec!["mcp".to_string()],
            mcp_tier: "core".to_string(),
        },
    );

    // Tightening: removing a role breaks subscribers/callers holding only that role
    let mut to_tight = from.clone();
    to_tight.events.get_mut(&ev_name).unwrap().required_roles = vec!["atelier_author".to_string()];
    to_tight
        .policies
        .get_mut("project_access")
        .unwrap()
        .required_roles = vec!["atelier_author".to_string()];
    let r_tight = diff_ir(&from, &to_tight).expect("diff roles tightened");
    assert!(r_tight.is_breaking());
    assert!(
        r_tight
            .changes
            .iter()
            .any(|c| c.code == "event_roles_tightened")
    );
    assert!(
        r_tight
            .changes
            .iter()
            .any(|c| c.code == "policy_roles_tightened")
    );

    // Widening: adding another allowed role is NonBreaking
    let mut to_wide = from.clone();
    to_wide
        .events
        .get_mut(&ev_name)
        .unwrap()
        .required_roles
        .push("atelier_auditor".to_string());
    to_wide
        .policies
        .get_mut("project_access")
        .unwrap()
        .required_roles
        .push("atelier_auditor".to_string());
    let r_wide = diff_ir(&from, &to_wide).expect("diff roles widened");
    assert!(!r_wide.is_breaking());
    assert!(r_wide.changes.iter().any(|c| c.code == "event_updated"));
    assert!(r_wide.changes.iter().any(|c| c.code == "policy_updated"));
}

#[test]
fn column_default_change_and_param_default_update_report_accurate_details() {
    let from = load_atelier_ir();
    let mut to = from.clone();

    // Change column default
    to.entities
        .get_mut("model_project")
        .unwrap()
        .columns
        .iter_mut()
        .find(|c| c.name == "status")
        .unwrap()
        .default = Some("'verified'::atelier.project_status".to_string());

    // Add default to an existing query parameter without appending a new parameter
    let q_name = to
        .queries
        .iter()
        .find(|(_, q)| !q.params.is_empty())
        .map(|(k, _)| k.clone())
        .expect("query with params");
    to.queries.get_mut(&q_name).unwrap().params[0].default = Some("'00000000-0000-0000-0000-000000000000'::uuid".to_string());

    // Add default to an existing command parameter without appending a new parameter
    let c_name = to
        .commands
        .iter()
        .find(|(_, c)| !c.params.is_empty())
        .map(|(k, _)| k.clone())
        .expect("command with params");
    to.commands.get_mut(&c_name).unwrap().params[0].default = Some("'default'".to_string());

    let report = diff_ir(&from, &to).expect("diff default updates");
    assert!(!report.is_breaking());
    assert!(
        report
            .changes
            .iter()
            .any(|c| c.code == "column_default_changed")
    );
    let q_change = report
        .changes
        .iter()
        .find(|c| c.code == "query_params_extended" && c.target == q_name)
        .expect("query_params_extended");
    assert!(
        q_change.detail.contains("updated parameter default(s)"),
        "expected updated parameter default(s), got: {}",
        q_change.detail
    );
    let c_change = report
        .changes
        .iter()
        .find(|c| c.code == "command_params_extended" && c.target == c_name)
        .expect("command_params_extended");
    assert!(
        c_change.detail.contains("updated parameter default(s)"),
        "expected updated parameter default(s), got: {}",
        c_change.detail
    );
}

#[test]
fn view_body_compat_allows_preserved_prefix_and_rejects_removed_or_renamed_columns() {
    let from = load_atelier_ir();
    let view_name = "v_project_ast_entities";

    // Appending a trailing column or adding a WHERE clause preserves the output prefix (NonBreaking)
    let mut to_compat = from.clone();
    let old_sql = to_compat.views.get(view_name).unwrap().sql_body.clone();
    to_compat.views.get_mut(view_name).unwrap().sql_body = format!("{old_sql} -- comment");
    let r_ok = diff_ir(&from, &to_compat).expect("diff compatible view body");
    assert!(!r_ok.is_breaking(), "expected non-breaking view body update: {r_ok:#?}");
    assert!(r_ok.changes.iter().any(|c| c.code == "view_body_changed"));

    // Dropping/renaming an output column breaks CREATE OR REPLACE VIEW (Breaking)
    let mut to_break = from.clone();
    to_break.views.get_mut(view_name).unwrap().sql_body =
        "SELECT tenant_id FROM atelier.ast_entity".to_string();
    let r_bad = diff_ir(&from, &to_break).expect("diff breaking view body");
    assert!(r_bad.is_breaking(), "expected breaking view output column removal");
    assert!(
        r_bad
            .changes
            .iter()
            .any(|c| c.code == "view_output_columns_changed")
    );
}

#[test]
fn sidecar_contraction_requires_matching_shadow_swap_and_rejects_vertical_extension_or_mismatch() {
    let base = load_atelier_ir();

    // 1. VerticalExtension contraction -> Breaking
    let mut from_ve = base.clone();
    from_ve
        .entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "billing_tag".to_string(),
            pg_type: "text".to_string(),
            default: "'std'".to_string(),
            check: None,
            convergence: SidecarConvergence::VerticalExtension,
            live_in_base: false,
        });
    let mut to_ve = base.clone();
    to_ve
        .entities
        .get_mut("model_project")
        .unwrap()
        .columns
        .push(ColumnDef {
            name: "billing_tag".to_string(),
            pg_type: Some("text".to_string()),
            domain: None,
            enum_ref: None,
            default: Some("'std'".to_string()),
            check: None,
            generated_virtual: None,
            nullable: false,
        });
    let r_ve = diff_ir(&from_ve, &to_ve).expect("diff VE contraction");
    assert!(r_ve.is_breaking());
    assert!(
        r_ve.changes
            .iter()
            .any(|c| c.code == "vertical_extension_contraction_unsupported")
    );

    // 2. ShadowSwap contraction with mismatched type -> Breaking
    let mut from_ss = base.clone();
    from_ss
        .entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "owner_team".to_string(),
            pg_type: "text".to_string(),
            default: "'platform'".to_string(),
            check: None,
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });
    let mut to_bad = base.clone();
    to_bad
        .entities
        .get_mut("model_project")
        .unwrap()
        .columns
        .push(ColumnDef {
            name: "owner_team".to_string(),
            pg_type: Some("bigint".to_string()),
            domain: None,
            enum_ref: None,
            default: Some("0".to_string()),
            check: None,
            generated_virtual: None,
            nullable: false,
        });
    let r_bad = diff_ir(&from_ss, &to_bad).expect("diff mismatched SS contraction");
    assert!(r_bad.is_breaking());
    assert!(
        r_bad
            .changes
            .iter()
            .any(|c| c.code == "sidecar_contraction_mismatch")
    );

    // 3. ShadowSwap contraction with exact matching type/default/check -> NonBreaking
    let mut to_ok = base.clone();
    to_ok
        .entities
        .get_mut("model_project")
        .unwrap()
        .columns
        .push(ColumnDef {
            name: "owner_team".to_string(),
            pg_type: Some("text".to_string()),
            domain: None,
            enum_ref: None,
            default: Some("'platform'".to_string()),
            check: None,
            generated_virtual: None,
            nullable: false,
        });
    let r_ok = diff_ir(&from_ss, &to_ok).expect("diff matching SS contraction");
    assert!(!r_ok.is_breaking());
    assert!(r_ok.changes.iter().any(|c| c.code == "sidecar_contracted"));
}

#[test]
fn view_compat_rejects_uncast_column_swaps_and_union_right_branch_type_changes() {
    use pgaaf_forma::ir::ViewDef;

    // 1. Uncast column swap keeping same alias (`SELECT id AS value` -> `SELECT title AS value`)
    let mut from = load_atelier_ir();
    from.views.insert(
        "v_sample".to_string(),
        ViewDef {
            summary: "Sample view".to_string(),
            sql_body: "SELECT id AS val FROM atelier.model_project".to_string(),
        },
    );
    let mut to_swap = from.clone();
    to_swap.views.get_mut("v_sample").unwrap().sql_body =
        "SELECT title AS val FROM atelier.model_project".to_string();
    let r_swap = diff_ir(&from, &to_swap).expect("diff uncast column swap");
    assert!(r_swap.is_breaking());
    assert!(
        r_swap
            .changes
            .iter()
            .any(|c| c.code == "view_output_columns_changed")
    );

    // 2. UNION right-branch type change (`SELECT 1::integer AS n UNION SELECT 2::integer` -> `::numeric`)
    let mut from_u = load_atelier_ir();
    from_u.views.insert(
        "v_union".to_string(),
        ViewDef {
            summary: "Union view".to_string(),
            sql_body: "SELECT 1::integer AS n UNION SELECT 2::integer AS n".to_string(),
        },
    );
    let mut to_u = from_u.clone();
    to_u.views.get_mut("v_union").unwrap().sql_body =
        "SELECT 1::integer AS n UNION SELECT 2::numeric AS n".to_string();
    let r_u = diff_ir(&from_u, &to_u).expect("diff union right-branch cast change");
    assert!(r_u.is_breaking());
    assert!(
        r_u.changes
            .iter()
            .any(|c| c.code == "view_output_columns_changed")
    );
}

#[test]
fn new_sidecar_colliding_with_existing_base_column_is_breaking() {
    let from = load_atelier_ir();
    let mut to = from.clone();
    to.entities
        .get_mut("model_revision")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "manifest_toml".to_string(),
            pg_type: "text".to_string(),
            default: "''".to_string(),
            check: None,
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });
    let report = diff_ir(&from, &to).expect("diff sidecar collision");
    assert!(report.is_breaking());
    assert!(
        report
            .changes
            .iter()
            .any(|c| c.code == "sidecar_collides_with_existing_column")
    );
}
