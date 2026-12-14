#![forbid(unsafe_code)]

use pgaaf_core_axioms::{
    DecisionContext, IdempotencyKey, PreconditionProof, PrincipalId, PureDecide, TenantId,
};
use pgaaf_decision_ledgerdesk::{
    AssignWorkItem, AssignWorkItemInput, CreateWorkItem, CreateWorkItemInput,
};
use pgaaf_forma::SchemaArtifact;
use pgaaf_foundation::fallback_redacted_error;
use pgaaf_strata::{clean_recycling_method, format_application_name};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::process::Command;
use uuid::Uuid;

const FORBIDDEN_PG_DRIVERS: &[&str] = &[
    "tokio-postgres",
    "deadpool-postgres",
    "postgres",
    "sqlx",
    "diesel",
    "libpq-sys",
    "pq-sys",
];

const FORBIDDEN_DECISION_IO_CRATES: &[&str] = &[
    "tokio",
    "tokio-postgres",
    "deadpool-postgres",
    "reqwest",
    "hyper",
    "async-std",
    "smol",
];

struct WorkspaceGraph {
    id_to_name: BTreeMap<String, String>,
    name_to_id: BTreeMap<String, String>,
    edges: BTreeMap<String, Vec<String>>,
    members: BTreeSet<String>,
    default_members: BTreeSet<String>,
}

impl WorkspaceGraph {
    fn load() -> Self {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let workspace_root = manifest_dir
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root");

        let output = Command::new("cargo")
            .arg("metadata")
            .arg("--format-version")
            .arg("1")
            .current_dir(workspace_root)
            .output()
            .expect("run cargo metadata");
        assert!(
            output.status.success(),
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let meta: Value = serde_json::from_slice(&output.stdout).expect("parse cargo metadata");
        let mut id_to_name = BTreeMap::new();
        let mut name_to_id = BTreeMap::new();
        for pkg in meta["packages"].as_array().expect("packages array") {
            let id = pkg["id"].as_str().expect("pkg id").to_string();
            let name = pkg["name"].as_str().expect("pkg name").to_string();
            id_to_name.insert(id.clone(), name.clone());
            name_to_id.insert(name, id);
        }

        let mut edges = BTreeMap::new();
        for node in meta["resolve"]["nodes"]
            .as_array()
            .expect("resolve.nodes array")
        {
            let id = node["id"].as_str().expect("node id").to_string();
            let deps = node["dependencies"]
                .as_array()
                .expect("node deps")
                .iter()
                .map(|v| v.as_str().expect("dep id").to_string())
                .collect::<Vec<_>>();
            edges.insert(id, deps);
        }

        let members = meta["workspace_members"]
            .as_array()
            .expect("workspace_members")
            .iter()
            .map(|v| id_to_name[v.as_str().expect("member id")].clone())
            .collect();

        let default_members = meta["workspace_default_members"]
            .as_array()
            .expect("workspace_default_members")
            .iter()
            .map(|v| id_to_name[v.as_str().expect("default member id")].clone())
            .collect();

        Self {
            id_to_name,
            name_to_id,
            edges,
            members,
            default_members,
        }
    }

    fn transitive_deps(&self, crate_name: &str) -> BTreeSet<String> {
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        let start_id = self
            .name_to_id
            .get(crate_name)
            .unwrap_or_else(|| panic!("crate {crate_name} not found in metadata"));
        queue.push_back(start_id.clone());

        while let Some(curr) = queue.pop_front() {
            if let Some(neighbors) = self.edges.get(&curr) {
                for next in neighbors {
                    let next_name = self
                        .id_to_name
                        .get(next)
                        .cloned()
                        .unwrap_or_else(|| next.clone());
                    if visited.insert(next_name) {
                        queue.push_back(next.clone());
                    }
                }
            }
        }
        visited
    }
}

fn check_a7_zero_pg_drivers(graph: &WorkspaceGraph) -> Result<(), String> {
    let protected_crates = [
        "pgaaf-core-axioms",
        "pgaaf-decision-ledgerdesk",
        "pgaaf-forma",
        "pgaaf-foundation",
        "pgaaf-surface-cli",
        "pgaaf-surface-http",
        "pgaaf-surface-mcp",
        "pgaaf-surface-tui",
        "pgaaf-surface-web",
        "pgaaf-surface-a2ui",
        "pgaaf-surface-rex",
        "pgaaf-surface-desktop-slint",
        "pgaaf-bin-cli",
    ];

    for crate_name in protected_crates {
        let deps = graph.transitive_deps(crate_name);
        for forbidden in FORBIDDEN_PG_DRIVERS {
            if deps.contains(*forbidden) {
                return Err(format!(
                    "A7 violation: {crate_name} transitively depends on forbidden PG driver `{forbidden}`"
                ));
            }
        }
    }
    Ok(())
}

fn check_a4_decision_purity(graph: &WorkspaceGraph) -> Result<(), String> {
    let deps = graph.transitive_deps("pgaaf-decision-ledgerdesk");
    for forbidden in FORBIDDEN_DECISION_IO_CRATES {
        if deps.contains(*forbidden) {
            return Err(format!(
                "A4 purity violation: pgaaf-decision-ledgerdesk depends on `{forbidden}`"
            ));
        }
    }
    Ok(())
}

fn check_a8_headless_partition(graph: &WorkspaceGraph) -> Result<(), String> {
    if !graph.members.contains("pgaaf-surface-desktop-slint") {
        return Err("A8 violation: pgaaf-surface-desktop-slint missing from workspace members".into());
    }
    if graph.default_members.contains("pgaaf-surface-desktop-slint") {
        return Err(
            "A8 violation: pgaaf-surface-desktop-slint must be excluded from workspace default-members"
                .into(),
        );
    }
    Ok(())
}

#[test]
fn a7_surfaces_and_cli_have_zero_pg_driver_dependencies() {
    let graph = WorkspaceGraph::load();
    check_a7_zero_pg_drivers(&graph).expect("A7 DAG must hold");
}

#[test]
fn a4_decision_crate_is_pure_and_deterministic() {
    let graph = WorkspaceGraph::load();
    check_a4_decision_purity(&graph).expect("A4 decision purity must hold");

    let ctx = DecisionContext {
        tenant_id: TenantId(Uuid::new_v4()),
        principal_id: PrincipalId("alice".to_string()),
        idempotency_key: IdempotencyKey("idem-1".to_string()),
        policy_epoch: 1,
    };
    let input = CreateWorkItemInput {
        title: "  Verify PG 19 Harness  ".to_string(),
        priority: 1,
        proofs: vec![
            PreconditionProof {
                entity: "z_entity".to_string(),
                key: "k2".to_string(),
                expected_version: 2,
            },
            PreconditionProof {
                entity: "a_entity".to_string(),
                key: "k1".to_string(),
                expected_version: 1,
            },
        ],
    };

    let out1 = CreateWorkItem::decide(&ctx, &input).expect("decide 1");
    let out2 = CreateWorkItem::decide(&ctx, &input).expect("decide 2");
    assert_eq!(out1, out2, "pure decision must be deterministic");
    assert_eq!(
        out1.proofs[0].entity, "a_entity",
        "proofs must be canonically sorted"
    );

    let assign = AssignWorkItem::decide(
        &ctx,
        &AssignWorkItemInput {
            work_item_id: Uuid::new_v4().to_string(),
            assignee: "bob".to_string(),
            expected_version: 1,
        },
    )
    .expect("assign decide");
    assert_eq!(assign.command_name, "desk.assign_work_item");
}

#[test]
fn a8_default_members_excludes_gui_slint_surface() {
    let graph = WorkspaceGraph::load();
    check_a8_headless_partition(&graph).expect("A8 headless partition must hold");
}

#[test]
fn negative_controls_catch_mutated_dag_purity_and_partition_violations() {
    let mut mutated_a7 = WorkspaceGraph::load();
    let http_id = mutated_a7.name_to_id["pgaaf-surface-http"].clone();
    mutated_a7
        .edges
        .entry(http_id)
        .or_default()
        .push("tokio-postgres".to_string());
    assert!(
        check_a7_zero_pg_drivers(&mutated_a7).is_err(),
        "negative control: mutated PG driver edge in surface crate MUST fail A7 check"
    );

    let mut mutated_a4 = WorkspaceGraph::load();
    let decision_id = mutated_a4.name_to_id["pgaaf-decision-ledgerdesk"].clone();
    mutated_a4
        .edges
        .entry(decision_id)
        .or_default()
        .push("tokio".to_string());
    assert!(
        check_a4_decision_purity(&mutated_a4).is_err(),
        "negative control: mutated tokio edge in decision crate MUST fail A4 check"
    );

    let mut mutated_a8 = WorkspaceGraph::load();
    mutated_a8
        .default_members
        .insert("pgaaf-surface-desktop-slint".to_string());
    assert!(
        check_a8_headless_partition(&mutated_a8).is_err(),
        "negative control: GUI crate in default-members MUST fail A8 check"
    );
}

#[test]
fn foundation_strata_and_forma_helpers_match_ratified_contracts() {
    let err = fallback_redacted_error("corr-123");
    assert_eq!(err.status, 500);
    assert_eq!(err.cli_exit_code, 70);
    assert!(err.mcp_is_error);

    let app_name = format_application_name(
        "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-extra-long-suffix-to-truncate",
    );
    assert!(
        app_name.len() <= 61,
        "application_name must fit within 61 bytes, got {}",
        app_name.len()
    );

    let _ = clean_recycling_method();
    let artifact = SchemaArtifact::pg19_tenant_schema("desk");
    assert_eq!(artifact.target_pg_major, 19);
    assert!(artifact.tenant_scoped);
}
