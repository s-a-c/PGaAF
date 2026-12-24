#![forbid(unsafe_code)]

use pgaaf_core_axioms::{
    AggregateKey, AppInstanceId, DecisionContext, IdempotencyKey, OutboxOrdering,
    PreconditionProof, PrincipalId, PureDecide, TenantId,
};
use pgaaf_decision_atelier::generated::FORMA_IR_SHA256 as ATELIER_FORMA_IR_SHA256;
use pgaaf_decision_b3zl::generated::FORMA_IR_SHA256 as B3ZL_FORMA_IR_SHA256;
use pgaaf_decision_ledgerdesk::generated::{
    AssignWorkItemCommand, AssigneeName, CreateWorkItemCommand, FORMA_IR_SHA256, WorkItemSlice,
    WorkItemStatus, WorkPriority, WorkTitle,
};
use pgaaf_decision_ledgerdesk::{
    AssignWorkItem, CreateWorkItem, CreateWorkItemSlice, LedgerDeskError,
};
use pgaaf_forma::{FormaPackage, LintViolationKind, SchemaArtifact, lint_sql};
use pgaaf_foundation::{ErrorCatalogEntry, fallback_redacted_error, resolve_sqlstate};
use pgaaf_strata::{clean_recycling_method, format_application_name};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

const FORBIDDEN_PG_DRIVERS: &[&str] = &[
    "tokio-postgres",
    "deadpool-postgres",
    "postgres",
    "postgres-types",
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

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

struct WorkspaceGraph {
    id_to_name: BTreeMap<String, String>,
    name_to_id: BTreeMap<String, String>,
    edges: BTreeMap<String, Vec<String>>,
    members: BTreeSet<String>,
    default_members: BTreeSet<String>,
}

impl WorkspaceGraph {
    fn load() -> Self {
        let output = Command::new("cargo")
            .arg("metadata")
            .arg("--format-version")
            .arg("1")
            .current_dir(workspace_root())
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

    fn direct_workspace_deps(&self, crate_name: &str) -> BTreeSet<String> {
        let start_id = self
            .name_to_id
            .get(crate_name)
            .unwrap_or_else(|| panic!("crate {crate_name} not found in metadata"));
        self.edges
            .get(start_id)
            .into_iter()
            .flatten()
            .filter_map(|dep_id| self.id_to_name.get(dep_id))
            .filter(|name| self.members.contains(*name))
            .cloned()
            .collect()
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

fn decision_crates(graph: &WorkspaceGraph) -> Result<BTreeSet<String>, String> {
    let mut found: BTreeSet<String> = graph
        .members
        .iter()
        .filter(|name| name.starts_with("pgaaf-decision-"))
        .cloned()
        .collect();
    for required in [
        "pgaaf-decision-ledgerdesk",
        "pgaaf-decision-atelier",
        "pgaaf-decision-b3zl",
    ] {
        if !found.contains(required) {
            return Err(format!(
                "workspace violation: expected decision crate `{required}` to be a workspace member"
            ));
        }
        found.insert(required.to_string());
    }
    Ok(found)
}

fn check_a7_zero_pg_drivers(graph: &WorkspaceGraph) -> Result<(), String> {
    let mut protected_crates: Vec<String> = [
        "pgaaf-core-axioms",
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
    ]
    .into_iter()
    .map(String::from)
    .collect();
    protected_crates.extend(decision_crates(graph)?);

    for crate_name in protected_crates {
        let deps = graph.transitive_deps(&crate_name);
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
    for decision_crate in decision_crates(graph)? {
        let deps = graph.transitive_deps(&decision_crate);
        for forbidden in FORBIDDEN_DECISION_IO_CRATES {
            if deps.contains(*forbidden) {
                return Err(format!(
                    "A4 purity violation: {decision_crate} depends on `{forbidden}`"
                ));
            }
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
    for headless_surface in ["pgaaf-surface-a2ui", "pgaaf-surface-rex"] {
        if !graph.default_members.contains(headless_surface) {
            return Err(format!(
                "A8 violation: headless surface `{headless_surface}` must remain in workspace default-members"
            ));
        }
    }
    for decision_crate in decision_crates(graph)? {
        if !graph.default_members.contains(&decision_crate) {
            return Err(format!(
                "A8 violation: decision crate `{decision_crate}` must remain in workspace default-members"
            ));
        }
    }
    Ok(())
}

fn check_a7_surface_exact_edges(graph: &WorkspaceGraph) -> Result<(), String> {
    let surface_crates = [
        "pgaaf-surface-cli",
        "pgaaf-surface-http",
        "pgaaf-surface-mcp",
        "pgaaf-surface-tui",
        "pgaaf-surface-web",
        "pgaaf-surface-a2ui",
        "pgaaf-surface-rex",
        "pgaaf-surface-desktop-slint",
    ];
    let expected_surface: BTreeSet<String> = ["pgaaf-foundation".to_string()].into_iter().collect();
    for crate_name in surface_crates {
        let actual = graph.direct_workspace_deps(crate_name);
        if actual != expected_surface {
            return Err(format!(
                "A7 exact-edge violation: {crate_name} direct workspace deps = {actual:?}, expected {expected_surface:?}"
            ));
        }
    }

    let expected_foundation: BTreeSet<String> =
        ["pgaaf-core-axioms".to_string()].into_iter().collect();
    let actual_foundation = graph.direct_workspace_deps("pgaaf-foundation");
    if actual_foundation != expected_foundation {
        return Err(format!(
            "A7 exact-edge violation: pgaaf-foundation direct workspace deps = {actual_foundation:?}, expected {expected_foundation:?}"
        ));
    }
    Ok(())
}

#[test]
fn a7_surfaces_forma_and_cli_have_zero_pg_driver_dependencies() {
    let graph = WorkspaceGraph::load();
    check_a7_zero_pg_drivers(&graph).expect("A7 DAG must hold");
    check_a7_surface_exact_edges(&graph).expect("A7 exact surface workspace edges must hold");
}

#[test]
fn a4_decision_crate_is_pure_deterministic_and_matches_0504_abi() {
    let graph = WorkspaceGraph::load();
    check_a4_decision_purity(&graph).expect("A4 decision purity must hold");

    let tenant = TenantId(Uuid::now_v7());
    let instance = AppInstanceId(Uuid::now_v7());
    let principal = PrincipalId(Uuid::now_v7());
    let item_id = Uuid::now_v7();

    let ctx = DecisionContext {
        tenant_id: tenant,
        app_instance_id: instance,
        principal_id: principal,
        idempotency_key: IdempotencyKey("idem-1".to_string()),
        request_sha256: [0xAB; 32],
        logical_clock_ms: 1_765_735_000_000,
        policy_epoch: 1,
    };
    let slice = CreateWorkItemSlice {
        proposed_public_id: item_id,
        proofs: vec![
            PreconditionProof {
                aggregate_key: AggregateKey("z_entity:2".to_string()),
                expected_ledger_seq: 2,
            },
            PreconditionProof {
                aggregate_key: AggregateKey("a_entity:1".to_string()),
                expected_ledger_seq: 1,
            },
        ],
    };
    let cmd = CreateWorkItemCommand {
        title: WorkTitle::try_from("Verify PG 19 Harness".to_string()).expect("valid title"),
        priority: WorkPriority::try_from(1).expect("valid priority"),
    };

    let out1 = CreateWorkItem::decide(&slice, cmd.clone(), &ctx).expect("decide 1");
    let out2 = CreateWorkItem::decide(&slice, cmd, &ctx).expect("decide 2");
    assert_eq!(out1, out2, "pure decision must be deterministic");
    assert_eq!(
        out1.proofs[0].aggregate_key.0, "a_entity:1",
        "proofs must be canonically sorted by aggregate_key"
    );
    assert_eq!(out1.facts.len(), 1);
    assert_eq!(out1.facts[0].logical_clock_ms, ctx.logical_clock_ms);
    assert_eq!(out1.intents[0].ordering, OutboxOrdering::StrictFifo);

    let wi_slice = WorkItemSlice {
        tenant_id: tenant,
        app_instance_id: instance,
        internal_id: 42,
        public_id: item_id,
        title: WorkTitle::try_from("Verify PG 19 Harness".to_string()).expect("valid title"),
        status: WorkItemStatus::Open,
        assignee: None,
        priority: 1,
        ledger_seq: 1,
        created_by: principal,
    };

    let assign_out = AssignWorkItem::decide(
        &wi_slice,
        AssignWorkItemCommand {
            work_item_id: item_id,
            assignee: AssigneeName::try_from("bob".to_string()).expect("valid assignee"),
            expected_ledger_seq: 1,
        },
        &ctx,
    )
    .expect("assign decide");
    assert_eq!(assign_out.facts[0].ledger_seq, 2);
    assert_eq!(assign_out.proofs[0].expected_ledger_seq, 1);

    let conflict = AssignWorkItem::decide(
        &wi_slice,
        AssignWorkItemCommand {
            work_item_id: item_id,
            assignee: AssigneeName::try_from("bob".to_string()).expect("valid assignee"),
            expected_ledger_seq: 99,
        },
        &ctx,
    )
    .expect_err("stale ledger_seq must fail");
    assert_eq!(
        conflict,
        LedgerDeskError::PreconditionMismatch {
            expected: 99,
            actual: 1
        }
    );
}

#[test]
fn forma_dual_projection_drift_and_3vl_linter_gates() {
    let root = workspace_root();
    let dist = root.join("forma/dist");

    let apps = [
        (
            "LedgerDesk",
            root.join("forma/ledgerdesk/forma.toml"),
            root.join("crates/decisions/ledgerdesk/src/generated/mod.rs"),
            root.join("sql/kernel/03_ledgerdesk_reference.sql"),
            FORMA_IR_SHA256,
        ),
        (
            "Atelier",
            root.join("forma/atelier/forma.toml"),
            root.join("crates/decisions/atelier/src/generated/mod.rs"),
            root.join("sql/kernel/04_atelier_app.sql"),
            ATELIER_FORMA_IR_SHA256,
        ),
        (
            "B3ZL",
            root.join("forma/b3zl/forma.toml"),
            root.join("crates/decisions/b3zl/src/generated/mod.rs"),
            root.join("sql/kernel/05_b3zl_app.sql"),
            B3ZL_FORMA_IR_SHA256,
        ),
    ];

    for (label, manifest, rust_out, sql_bundle, expected_sha) in apps {
        let pkg = FormaPackage::compile_from_manifest(&manifest)
            .unwrap_or_else(|e| panic!("compile {label} FormaIR failed: {e}"));
        assert_eq!(
            pkg.manifest.package_sha256, expected_sha,
            "{label}: committed FORMA_IR_SHA256 must match compiled FormaPackage"
        );
        pkg.check_drift(&dist, &rust_out, Some(&sql_bundle))
            .unwrap_or_else(|e| panic!("{label}: Forma dual projection drift detected: {e}"));
    }

    let bad_3vl = lint_sql(
        "neg",
        "SELECT id FROM desk.work_item WHERE status NOT IN ('closed')",
    );
    assert!(
        bad_3vl
            .iter()
            .any(|v| v.kind == LintViolationKind::NotInForbidden),
        "3VL linter must reject NOT IN"
    );
}

const FORBIDDEN_JS_TOOLCHAIN_ARTIFACTS: &[&str] = &[
    "package.json",
    "pnpm-lock.yaml",
    "bun.lock",
    "node_modules",
];

fn check_a8_zero_js_toolchain_in_dir(dir: &std::path::Path) -> Result<(), String> {
    if !dir.exists() {
        return Err(format!(
            "A8 violation: expected web surface directory {} to exist",
            dir.display()
        ));
    }
    let mut stack = vec![dir.to_path_buf()];
    while let Some(curr) = stack.pop() {
        let entries = std::fs::read_dir(&curr)
            .map_err(|e| format!("failed to read {}: {e}", curr.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("dir entry error in {}: {e}", curr.display()))?;
            let path = entry.path();
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if FORBIDDEN_JS_TOOLCHAIN_ARTIFACTS.contains(&name.as_ref()) {
                return Err(format!(
                    "A8 violation: forbidden JS toolchain artifact `{}` found under {}",
                    name,
                    path.display()
                ));
            }
            if path.is_dir() {
                stack.push(path);
            }
        }
    }
    Ok(())
}

#[test]
fn a8_default_members_excludes_gui_slint_surface() {
    let graph = WorkspaceGraph::load();
    check_a8_headless_partition(&graph).expect("A8 headless partition must hold");
}

#[test]
fn a8_web_surface_has_zero_js_toolchain_artifacts() {
    let web_dir = workspace_root().join("crates/surfaces/web");
    check_a8_zero_js_toolchain_in_dir(&web_dir)
        .expect("A8 zero-JS-toolchain check under crates/surfaces/web must hold");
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

    let mut mutated_a7_pg_types = WorkspaceGraph::load();
    let http_id_pg_types = mutated_a7_pg_types.name_to_id["pgaaf-surface-http"].clone();
    mutated_a7_pg_types
        .edges
        .entry(http_id_pg_types)
        .or_default()
        .push("postgres-types".to_string());
    assert!(
        check_a7_zero_pg_drivers(&mutated_a7_pg_types).is_err(),
        "negative control: mutated postgres-types edge in surface crate MUST fail A7 check"
    );

    let mut mutated_a7_edge = WorkspaceGraph::load();
    let http_id_edge = mutated_a7_edge.name_to_id["pgaaf-surface-http"].clone();
    let axioms_id = mutated_a7_edge.name_to_id["pgaaf-core-axioms"].clone();
    mutated_a7_edge
        .edges
        .entry(http_id_edge)
        .or_default()
        .push(axioms_id);
    assert!(
        check_a7_surface_exact_edges(&mutated_a7_edge).is_err(),
        "negative control: direct pgaaf-core-axioms edge in surface crate MUST fail A7 exact-edge check"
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
    assert_eq!(err.r#type, "urn:pgaaf:error:internal");

    let catalog = vec![ErrorCatalogEntry {
        sqlstate: "P0009".to_string(),
        error_code: "PRECONDITION_CONFLICT".to_string(),
        http_status: 409,
        cli_exit_code: 75,
        mcp_is_error: true,
        retryable: true,
        problem_type_uri: "urn:pgaaf:error:precondition-conflict".to_string(),
        title: "Precondition Conflict".to_string(),
    }];
    let mapped = resolve_sqlstate(&catalog, "P0009", "corr-1");
    assert_eq!(mapped.status, 409);
    assert!(mapped.retryable);
    let fallback = resolve_sqlstate(&catalog, "99999", "corr-2");
    assert_eq!(fallback.status, 500);
    assert_eq!(fallback.cli_exit_code, 70);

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

#[test]
fn uuid_v4_feature_is_banned_in_workspace_manifests() {
    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(workspace_root())
        .output()
        .expect("run cargo metadata --no-deps");
    assert!(
        output.status.success(),
        "cargo metadata --no-deps failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let meta: Value = serde_json::from_slice(&output.stdout).expect("parse metadata");
    let mut violations = Vec::new();
    for pkg in meta["packages"].as_array().expect("packages") {
        let pkg_name = pkg["name"].as_str().unwrap_or("<unknown>");
        for dep in pkg["dependencies"].as_array().into_iter().flatten() {
            if dep["name"].as_str() == Some("uuid") {
                let has_v4 = dep["features"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|f| f.as_str() == Some("v4"));
                if has_v4 {
                    violations.push(pkg_name.to_string());
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "0515 §4.6 violation: workspace crates must not enable uuid/v4 feature, found in: {violations:?}"
    );
}

fn scan_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if !dir.exists() {
        return;
    }
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", dir.display()));
    for entry in entries {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("target") {
                continue;
            }
            scan_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn contains_forbidden_b3zl_term(content: &str) -> Vec<(usize, &'static str)> {
    const FORBIDDEN_EXACT_SUBSTRINGS: &[&str] = &["b3zl", "lattice_link", "warp_window"];
    let mut hits = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let lower = line.to_ascii_lowercase();
        for &term in FORBIDDEN_EXACT_SUBSTRINGS {
            if lower.contains(term) {
                hits.push((idx + 1, term));
            }
        }
        // Word/identifier-segment match for "bead" / "beads"
        for token in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
            if token == "bead" || token == "beads" {
                hits.push((idx + 1, "bead"));
            }
        }
    }
    hits
}

#[test]
fn b3zl_vocabulary_isolation_from_core() {
    let neg = contains_forbidden_b3zl_term("enum AppDb { B3zl }\n// bead ref");
    assert!(
        neg.iter().any(|(_, term)| *term == "b3zl")
            && neg.iter().any(|(_, term)| *term == "bead"),
        "negative control: forbidden terms must be detected, got {neg:?}"
    );

    let root = workspace_root();
    let mut files_to_scan = vec![root.join("GLOSSARY.md")];
    for rel_dir in [
        "crates/core-axioms",
        "crates/forma",
        "crates/strata",
        "crates/foundation",
        "crates/surfaces",
    ] {
        scan_rs_files(&root.join(rel_dir), &mut files_to_scan);
    }

    assert!(
        files_to_scan.len() > 10,
        "expected to scan GLOSSARY.md and core/surface .rs files, found only {}",
        files_to_scan.len()
    );

    let mut violations = Vec::new();
    for file in files_to_scan {
        let content = std::fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", file.display()));
        for (line_no, term) in contains_forbidden_b3zl_term(&content) {
            violations.push(format!(
                "{}:{}: forbidden B3ZL term `{}`",
                file.strip_prefix(&root).unwrap_or(&file).display(),
                line_no,
                term
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "B3ZL vocabulary leaked into core GLOSSARY.md or core/surface crates:\n{}",
        violations.join("\n")
    );
}

fn check_multi_bin_default_run(meta: &Value) -> Result<(), String> {
    let mut violations = Vec::new();
    for pkg in meta["packages"].as_array().into_iter().flatten() {
        let pkg_name = pkg["name"].as_str().unwrap_or("<unknown>");
        let bin_names: Vec<&str> = pkg["targets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|target| {
                target["kind"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|k| k.as_str() == Some("bin"))
            })
            .filter_map(|target| target["name"].as_str())
            .collect();

        if bin_names.len() > 1 {
            let default_run = pkg["default_run"].as_str();
            let valid = default_run.is_some_and(|name| bin_names.contains(&name));
            if !valid {
                violations.push(format!(
                    "{pkg_name} declares multiple bin targets {bin_names:?} without a valid `default-run` (got {default_run:?})"
                ));
            }
        }
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations.join("\n"))
    }
}

#[test]
fn multi_bin_workspace_packages_declare_default_run() {
    let missing_default = json!({
        "packages": [{
            "name": "example-multi-bin",
            "default_run": null,
            "targets": [
                {"name": "alpha", "kind": ["bin"]},
                {"name": "beta", "kind": ["bin"]}
            ]
        }]
    });
    assert!(
        check_multi_bin_default_run(&missing_default).is_err(),
        "negative control: multi-bin package without default-run must fail"
    );

    let bogus_default = json!({
        "packages": [{
            "name": "example-multi-bin",
            "default_run": "gamma",
            "targets": [
                {"name": "alpha", "kind": ["bin"]},
                {"name": "beta", "kind": ["bin"]}
            ]
        }]
    });
    assert!(
        check_multi_bin_default_run(&bogus_default).is_err(),
        "negative control: multi-bin package with unknown default-run must fail"
    );

    let valid_default = json!({
        "packages": [{
            "name": "example-multi-bin",
            "default_run": "alpha",
            "targets": [
                {"name": "alpha", "kind": ["bin"]},
                {"name": "beta", "kind": ["bin"]}
            ]
        }]
    });
    assert!(check_multi_bin_default_run(&valid_default).is_ok());

    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(workspace_root())
        .output()
        .expect("run cargo metadata --no-deps");
    assert!(
        output.status.success(),
        "cargo metadata --no-deps failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let meta: Value = serde_json::from_slice(&output.stdout).expect("parse metadata");
    check_multi_bin_default_run(&meta)
        .expect("every multi-bin workspace package must declare a valid default-run");
}

fn check_kernel_migration_lock_safety(sql: &str) -> Vec<String> {
    let mut violations = Vec::new();
    let mut in_tx = false;
    let mut saw_lock_timeout_in_tx = false;
    let mut tx_start_line = 0usize;

    for (idx, raw_line) in sql.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.split("--").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let upper = line.to_ascii_uppercase();

        if upper == "BEGIN;" {
            in_tx = true;
            saw_lock_timeout_in_tx = false;
            tx_start_line = line_no;
            continue;
        }
        if upper == "COMMIT;" {
            if in_tx && !saw_lock_timeout_in_tx {
                violations.push(format!(
                    "line {tx_start_line}: BEGIN;..COMMIT; block missing `SET LOCAL lock_timeout`"
                ));
            }
            in_tx = false;
            continue;
        }

        if in_tx && upper.contains("SET LOCAL LOCK_TIMEOUT") {
            saw_lock_timeout_in_tx = true;
        }

        if upper.contains("CREATE INDEX")
            && !upper.contains("CONCURRENTLY")
            && (upper.contains("RUNTIME.")
                || sql
                    .lines()
                    .nth(idx + 1)
                    .is_some_and(|next| next.to_ascii_uppercase().contains("ON RUNTIME.")))
        {
            violations.push(format!(
                "line {line_no}: CREATE INDEX on runtime.* must use CONCURRENTLY"
            ));
        }

        if upper.contains("CREATE INDEX CONCURRENTLY") && in_tx {
            violations.push(format!(
                "line {line_no}: CREATE INDEX CONCURRENTLY must appear outside BEGIN;..COMMIT;"
            ));
        }

        if upper.contains("ADD COLUMN") && upper.contains("CHECK (") {
            violations.push(format!(
                "line {line_no}: ADD COLUMN must not use inline CHECK (...); use NOT VALID + post-commit VALIDATE CONSTRAINT"
            ));
        }
    }

    violations
}

#[test]
fn kernel_migrations_enforce_lock_safety_rules() {
    let bad_sql = "\
BEGIN;
ALTER TABLE runtime.outbox
    ADD COLUMN IF NOT EXISTS foo integer NOT NULL DEFAULT 1 CHECK (foo >= 1);
CREATE INDEX IF NOT EXISTS idx_bad ON runtime.outbox (foo);
CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_in_tx ON runtime.outbox (foo);
COMMIT;
";
    let neg = check_kernel_migration_lock_safety(bad_sql);
    assert!(
        neg.len() >= 4,
        "negative control must catch missing lock_timeout, inline CHECK, non-concurrent index, and in-tx CONCURRENTLY; got {neg:?}"
    );

    let good_sql = "\
BEGIN;
SET LOCAL lock_timeout = '5s';
ALTER TABLE runtime.outbox
    ADD COLUMN IF NOT EXISTS foo integer NOT NULL DEFAULT 1;
COMMIT;
CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_good ON runtime.outbox (foo);
";
    assert!(
        check_kernel_migration_lock_safety(good_sql).is_empty(),
        "valid migration must pass"
    );

    const LEGACY_PRE_M10: &[&str] = &[
        "20261221_m8_1_schema_migrations_action.sql",
        "20261223_m9_1_quotas_keys_offboarding.sql",
    ];
    let mig_dir = workspace_root().join("sql/kernel/migrations");
    let mut checked = 0usize;
    let mut violations = Vec::new();
    for entry in std::fs::read_dir(&mig_dir).expect("read sql/kernel/migrations") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("sql") {
            continue;
        }
        let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if LEGACY_PRE_M10.contains(&fname) {
            continue;
        }
        checked += 1;
        let sql = std::fs::read_to_string(&path).expect("read migration sql");
        for v in check_kernel_migration_lock_safety(&sql) {
            violations.push(format!("{fname}: {v}"));
        }
    }
    assert!(
        checked >= 1,
        "expected at least one M10+ migration in sql/kernel/migrations"
    );
    assert!(
        violations.is_empty(),
        "Kernel migration lock-safety violations:\n{}",
        violations.join("\n")
    );
}

fn find_timed_out_pooled_checkouts(src: &str) -> Vec<usize> {
    let mut hits = Vec::new();
    for needle in ["tokio::time::timeout(", "tokio::time::timeout_at("] {
        let mut search_from = 0usize;
        while let Some(rel) = src[search_from..].find(needle) {
            let start = search_from + rel;
            let paren_open = start + needle.len() - 1;
            let mut depth = 0i32;
            let mut end = src.len();
            for (off, ch) in src[paren_open..].char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end = paren_open + off + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let span = &src[start..end];
            if span.contains(".primary_checked(") || span.contains(".standby_checked(") {
                let line_no = src[..start].lines().count() + 1;
                hits.push(line_no);
            }
            search_from = start + needle.len();
        }
    }
    hits
}

#[test]
fn no_timed_out_pooled_checkout_outside_strata() {
    let bad = r#"
let x = tokio::time::timeout(Duration::from_millis(500), async {
    let c = router.primary_checked().await.ok()?;
    c.query_one("SELECT 1", &[]).await.ok()
}).await;
"#;
    assert!(
        !find_timed_out_pooled_checkouts(bad).is_empty(),
        "negative control must catch primary_checked() inside tokio::time::timeout"
    );
    let good = r#"
let x = router.sample_primary_causal_token(Duration::from_millis(500)).await;
"#;
    assert!(find_timed_out_pooled_checkouts(good).is_empty());

    let root = workspace_root();
    let mut rs_files = Vec::new();
    scan_rs_files(&root.join("crates"), &mut rs_files);

    let mut violations = Vec::new();
    for file in rs_files {
        let rel = file.strip_prefix(&root).unwrap_or(&file);
        let rel_str = rel.to_string_lossy();
        if rel_str.starts_with("crates/strata/") || rel_str.starts_with("crates/conformance/") {
            continue;
        }
        let src = std::fs::read_to_string(&file).expect("read rs file");
        for line_no in find_timed_out_pooled_checkouts(&src) {
            violations.push(format!(
                "{rel_str}:{line_no}: pooled checkout (`primary_checked`/`standby_checked`) inside `tokio::time::timeout` must live in `crates/strata` with `managed::Object::take` discard on timeout"
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "Timed-out pooled checkout violations:\n{}",
        violations.join("\n")
    );
}
