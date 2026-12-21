#![forbid(unsafe_code)]

use pgaaf_conformance::harness::{MultiAppEnv, connect, dsn_for_role, workspace_root};
use pgaaf_conformance::{gateway_password, operator_password, primary_dsn};
use pgaaf_core_axioms::Sha256Digest;
use pgaaf_forma::{CompatibilityReport, CompatibilityVerdict, FormaIR, FormaPackage, RollbackCompatibility};
use pgaaf_foundation::IDEMPOTENCY_KEY_HEADER;
use pgaaf_strata::{PgWire, verify_schema_hash};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::process::Command;
use uuid::Uuid;

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct M81Env(MultiAppEnv);

impl std::ops::Deref for M81Env {
    type Target = MultiAppEnv;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl M81Env {
    async fn start() -> Self {
        Self(MultiAppEnv::start("pgaaf_m81", [0x81; 32], "pgaaf-m81-ed25519-1").await)
    }

    async fn teardown(self) {
        self.0.teardown().await;
    }
}

async fn with_m81_env<F, Fut>(f: F)
where
    F: FnOnce(Arc<M81Env>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let env = Arc::new(M81Env::start().await);
    let env_for_task = Arc::clone(&env);
    let outcome = tokio::spawn(async move { f(env_for_task).await }).await;
    if let Ok(owned) = Arc::try_unwrap(env) {
        owned.teardown().await;
    }
    if let Err(err) = outcome {
        std::panic::resume_unwind(err.into_panic());
    }
}

fn dba_ops_bin() -> PathBuf {
    let root = workspace_root();
    let candidate = root.join("target/debug/pgaaf-bin-dba-ops");
    if candidate.exists() {
        return candidate;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug/pgaaf-bin-dba-ops")
}

fn forma_bin() -> PathBuf {
    let root = workspace_root();
    let candidate = root.join("target/debug/forma");
    if candidate.exists() {
        return candidate;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/forma")
}

async fn ensure_binaries_built() {
    let root = workspace_root();
    let status = Command::new("cargo")
        .args(["build", "--bin", "pgaaf-bin-dba-ops", "--bin", "forma"])
        .current_dir(&root)
        .status()
        .await
        .expect("build dba-ops and forma binaries");
    assert!(status.success(), "cargo build for dba-ops and forma failed");
}

#[tokio::test]
async fn m8_1_forma_compat_diff_and_breaking_gates() {
    ensure_binaries_built().await;

    let root = workspace_root();
    let v1_manifest = root.join("forma/atelier/forma.toml");
    let v1_models = root.join("forma/atelier/models/atelier.toml");
    let base_manifest_src = fs::read_to_string(&v1_manifest).expect("read atelier forma.toml");
    let base_models_src = fs::read_to_string(&v1_models).expect("read atelier models");

    let tmp_dir = std::env::temp_dir().join(format!("pgaaf-m81-compat-{}", Uuid::now_v7()));
    let _tmp_guard = TempDirGuard(tmp_dir.clone());
    let expand_dir = tmp_dir.join("expand/models");
    let breaking_dir = tmp_dir.join("breaking/models");
    fs::create_dir_all(&expand_dir).expect("create expand dir");
    fs::create_dir_all(&breaking_dir).expect("create breaking dir");

    // 1. Expand-contract variant: append enum label + add ShadowSwap sidecar
    let expand_manifest = base_manifest_src.replace(
        "labels = [\"canary\", \"beta\", \"stable\"]",
        "labels = [\"canary\", \"beta\", \"stable\", \"nightly\"]",
    );
    let expand_models = base_models_src.replace(
        "[[entities.model_project.extensions]]",
        "[[entities.model_project.sidecars]]\nattribute = \"owner_team\"\npg_type = \"text\"\ndefault = \"'platform'\"\ncheck = \"pg_catalog.char_length(owner_team) > 0\"\nconvergence = \"shadow_swap\"\nlive_in_base = false\n\n[[entities.model_project.extensions]]",
    );
    fs::write(tmp_dir.join("expand/forma.toml"), &expand_manifest).unwrap();
    fs::write(expand_dir.join("atelier.toml"), &expand_models).unwrap();

    let out_expand = Command::new(forma_bin())
        .args([
            "compat",
            "--from",
            v1_manifest.to_str().unwrap(),
            "--to",
            tmp_dir.join("expand/forma.toml").to_str().unwrap(),
            "--json",
            "--fail-on-breaking",
        ])
        .output()
        .await
        .expect("run forma compat expand");
    assert!(
        out_expand.status.success(),
        "expand-contract diff must pass --fail-on-breaking:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out_expand.stdout),
        String::from_utf8_lossy(&out_expand.stderr)
    );
    let report_expand: CompatibilityReport =
        serde_json::from_slice(&out_expand.stdout).expect("parse expand compat report");
    assert_eq!(report_expand.verdict, CompatibilityVerdict::ExpandContractRequired);
    assert_eq!(
        report_expand.rollback_compatibility,
        RollbackCompatibility::FacetHiddenEnumLabels
    );
    assert_eq!(report_expand.breaking_count, 0);
    assert!(report_expand.expand_contract_count >= 2);

    // 2. Breaking variant: tighten domain max_len and remove enum label
    let breaking_manifest = base_manifest_src
        .replace("max_len = 160", "max_len = 40")
        .replace(
            "labels = [\"canary\", \"beta\", \"stable\"]",
            "labels = [\"canary\", \"beta\"]",
        );
    fs::write(tmp_dir.join("breaking/forma.toml"), &breaking_manifest).unwrap();
    fs::write(breaking_dir.join("atelier.toml"), &base_models_src).unwrap();

    let report_file = tmp_dir.join("breaking-report.json");
    let out_breaking = Command::new(forma_bin())
        .args([
            "compat",
            "--from",
            v1_manifest.to_str().unwrap(),
            "--to",
            tmp_dir.join("breaking/forma.toml").to_str().unwrap(),
            "--json",
            "--out",
            report_file.to_str().unwrap(),
            "--fail-on-breaking",
        ])
        .output()
        .await
        .expect("run forma compat breaking");
    assert!(
        !out_breaking.status.success(),
        "breaking diff must fail under --fail-on-breaking"
    );
    let report_breaking: CompatibilityReport =
        serde_json::from_str(&fs::read_to_string(&report_file).expect("read breaking report"))
            .expect("parse breaking report");
    assert_eq!(report_breaking.verdict, CompatibilityVerdict::Breaking);
    assert!(report_breaking.breaking_count >= 2);

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn m8_1_atelier_self_upgrade_sidecar_tx1_enum_and_rollback() {
    ensure_binaries_built().await;

    with_m81_env(|env| async move {
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();
    let root = workspace_root();

    // Provision migration-apply role and SYSTEM_USER-bound direct operator role
    let apply_role = format!("pgaaf_m81_apply_{}", Uuid::now_v7().simple());
    let apply_pw = "pgaaf_m81_apply_pw";
    let op_role = format!("pgaaf_m81_op_{}", Uuid::now_v7().simple());
    let op_pw = operator_password();
    let tenant_id = Uuid::now_v7();
    let instance_id = Uuid::now_v7();
    let principal_id = Uuid::now_v7();

    env.admin
        .batch_execute(&format!(
            "CREATE ROLE {apply_role} LOGIN PASSWORD '{apply_pw}' NOSUPERUSER NOBYPASSRLS INHERIT; \
             GRANT CREATE ON DATABASE {} TO {apply_role}; \
             GRANT pgaaf_migration_owner, pgaaf_kernel_exec TO {apply_role}; \
             CREATE ROLE {op_role} LOGIN PASSWORD '{op_pw}' NOSUPERUSER NOBYPASSRLS INHERIT; \
             GRANT pgaaf_direct_operator TO {op_role}; \
             INSERT INTO runtime.tenant_entitlements (tenant_id, subscription_tier, max_app_instances, max_entities_per_instance) \
             VALUES ('{tenant_id}', 'pro', 5, 10000) ON CONFLICT DO NOTHING; \
             INSERT INTO runtime.app_instances (tenant_id, app_instance_id, app_slug, instance_name) \
             VALUES ('{tenant_id}', '{instance_id}', 'atelier', 'm81-self-upgrade') ON CONFLICT DO NOTHING;",
            env.db_name
        ))
        .await
        .expect("provision m81 roles and tenant");

    let apply_dsn = dsn_for_role(&primary_dsn(), &apply_role, apply_pw, &env.db_name);
    let atelier_dsn = dsn_for_role(&primary_dsn(), &op_role, &op_pw, &env.db_name);

    let op_probe = connect(&atelier_dsn).await;
    let op_sys_user: String = op_probe
        .query_one("SELECT SYSTEM_USER::text", &[])
        .await
        .expect("read op SYSTEM_USER")
        .get(0);
    drop(op_probe);

    env.admin
        .execute(
            "INSERT INTO runtime.principal_bindings (tenant_id, app_instance_id, principal_id, system_user_dn, role_grants, policy_epoch) \
             VALUES ($1, $2, $3, $4, ARRAY['atelier_author', 'atelier_viewer']::text[], 1)",
            &[&tenant_id, &instance_id, &principal_id, &op_sys_user],
        )
        .await
        .expect("bind op SYSTEM_USER");

    // Prepare v1 and v2 Atelier manifests on disk
    let v1_manifest_path = root.join("forma/atelier/forma.toml");
    let v1_models_path = root.join("forma/atelier/models/atelier.toml");
    let v1_manifest_src = fs::read_to_string(&v1_manifest_path).expect("read v1 manifest");
    let v1_models_src = fs::read_to_string(&v1_models_path).expect("read v1 models");
    let v1_ir = FormaIR::load_from_manifest(&v1_manifest_path).expect("load v1 ir");
    let v1_sha = FormaPackage::compile_ir(&v1_ir)
        .expect("compile v1")
        .manifest
        .package_sha256;

    // Seed an Atelier project targeting `atelier` itself + register a baseline project row
    let author_jwt = env.idp.mint_jwt(
        tenant_id,
        instance_id,
        principal_id,
        &["atelier_author", "atelier_viewer"],
        1,
    );
    let create_proj: Value = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&author_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("m81-proj-{}", Uuid::now_v7()))
        .json(&json!({
            "slug": "atelier-self",
            "title": "Atelier Self-Hosted Schema",
            "target_schema": "atelier"
        }))
        .send()
        .await
        .expect("create atelier self project")
        .json()
        .await
        .expect("project json");
    let self_project_id = create_proj["public_id"]
        .as_str()
        .expect("self project public_id")
        .to_string();

    // Build v2 (Tx 1 enum 'nightly' + ShadowSwap sidecar on model_project + new query)
    let v2_manifest_src = v1_manifest_src.replace(
        "labels = [\"canary\", \"beta\", \"stable\"]",
        "labels = [\"canary\", \"beta\", \"stable\", \"nightly\"]",
    );
    let v2_models_src = format!(
        "{}\n\n[queries.count_projects_m81]\nsummary = \"Count Atelier projects added during M8.1 self-upgrade.\"\nrequired_roles = [\"atelier_viewer\", \"atelier_author\"]\nsurface_visibility = [\"cli\", \"http\", \"mcp\", \"web\", \"tui\", \"desktop-slint\", \"a2ui\", \"rex\"]\nmcp_tier = \"extended\"\nresource_key_columns = []\nparams = []\nreturns = [\n  {{ name = \"project_count\", pg_type = \"bigint\" }},\n]\nsql_body = \"\"\"\nSELECT pg_catalog.count(*) FROM atelier.model_project\n\"\"\"\n",
        v1_models_src.replace(
            "[[entities.model_project.extensions]]",
            "[[entities.model_project.sidecars]]\nattribute = \"owner_team\"\npg_type = \"text\"\ndefault = \"'platform'\"\ncheck = \"pg_catalog.char_length(owner_team) > 0\"\nconvergence = \"shadow_swap\"\nlive_in_base = false\n\n[[entities.model_project.extensions]]",
        )
    );
    let v2_ir = FormaIR::load_from_toml_strings(&v2_manifest_src, &[("atelier.toml", &v2_models_src)])
        .expect("load v2 ir");
    let v2_sha = FormaPackage::compile_ir(&v2_ir)
        .expect("compile v2")
        .manifest
        .package_sha256;

    // Also build a dry-run-safe non-Tx-1 sidecar variant (no enum addition) for zero-mutation --dry-run proof
    let tmp_dir = std::env::temp_dir().join(format!("pgaaf-m81-live-{}", Uuid::now_v7()));
    let _tmp_guard = TempDirGuard(tmp_dir.clone());
    let v2_dir = tmp_dir.join("v2/models");
    let dry_dir = tmp_dir.join("dry/models");
    fs::create_dir_all(&v2_dir).unwrap();
    fs::create_dir_all(&dry_dir).unwrap();
    fs::write(tmp_dir.join("v2/forma.toml"), &v2_manifest_src).unwrap();
    fs::write(v2_dir.join("atelier.toml"), &v2_models_src).unwrap();
    fs::write(tmp_dir.join("dry/forma.toml"), &v1_manifest_src).unwrap();
    fs::write(dry_dir.join("atelier.toml"), &v2_models_src).unwrap();

    // Register v2 inside Atelier itself (also populates revision_*_proj AST tables!)
    let reg_v2_resp = http
        .post(format!("{base}/v3/commands/atelier.register_revision"))
        .bearer_auth(&author_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("m81-rev2-{}", Uuid::now_v7()))
        .json(&json!({
            "project_id": self_project_id,
            "version_label": "8.1.0",
            "manifest_toml": v2_manifest_src,
            "models_toml": v2_models_src
        }))
        .send()
        .await
        .expect("register v2 revision");
    assert_eq!(reg_v2_resp.status().as_u16(), 202);
    let v2_rev_id = reg_v2_resp.json::<Value>().await.unwrap()["public_id"]
        .as_str()
        .unwrap()
        .to_string();

    // 1. Negative control: apply-atelier targeting `atelier` WITHOUT --allow-self-upgrade fails closed
    let out_denied = Command::new(dba_ops_bin())
        .args([
            "migrate",
            "apply-atelier",
            "--dsn",
            &apply_dsn,
            "--atelier-dsn",
            &atelier_dsn,
            "--project",
            &self_project_id,
            "--revision",
            &v2_rev_id,
            "--allow-upgrade",
            "--from-manifest",
            v1_manifest_path.to_str().unwrap(),
        ])
        .output()
        .await
        .expect("run apply-atelier without self-upgrade guard");
    assert!(!out_denied.status.success());
    assert!(
        String::from_utf8_lossy(&out_denied.stderr).contains("reserved target schema 'atelier'"),
        "expected reserved target schema error, got: {}",
        String::from_utf8_lossy(&out_denied.stderr)
    );

    // 2. Dry-run verification proof (--dry-run on non-Tx-1 sidecar upgrade): verified=true, ZERO persistent mutation
    let epoch_before_dry: i64 = env
        .admin
        .query_one("SELECT epoch FROM runtime.schema_type_epoch WHERE id = 1", &[])
        .await
        .unwrap()
        .get(0);
    let dry_report_path = tmp_dir.join("dry-run-report.json");
    let out_dry = Command::new(dba_ops_bin())
        .args([
            "migrate",
            "verify-upgrade",
            "--dsn",
            &apply_dsn,
            "--from-manifest",
            v1_manifest_path.to_str().unwrap(),
            "--to-manifest",
            tmp_dir.join("dry/forma.toml").to_str().unwrap(),
            "--allow-self-upgrade",
            "--dry-run",
            "--report-out",
            dry_report_path.to_str().unwrap(),
        ])
        .output()
        .await
        .expect("run verify-upgrade --dry-run");
    assert!(
        out_dry.status.success(),
        "verify-upgrade --dry-run failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out_dry.stdout),
        String::from_utf8_lossy(&out_dry.stderr)
    );
    let dry_report: Value =
        serde_json::from_str(&fs::read_to_string(&dry_report_path).unwrap()).unwrap();
    assert_eq!(dry_report["verified"], json!(true));
    assert_eq!(dry_report["mode"], json!("dry_run"));
    assert_eq!(dry_report["forward_proof"]["gate1_zero_orphans"], json!(true));
    assert_eq!(dry_report["forward_proof"]["gate1_constraint_hash_matches"], json!(true));
    assert_eq!(dry_report["rollback_proof"]["gate1_zero_orphans"], json!(true));
    assert_eq!(dry_report["rollback_proof"]["gate1_constraint_hash_matches"], json!(true));
    assert_eq!(dry_report["rollback_proof"]["a3_attnotnull_violations"], json!(0));
    let epoch_after_dry: i64 = env
        .admin
        .query_one("SELECT epoch FROM runtime.schema_type_epoch WHERE id = 1", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(epoch_before_dry, epoch_after_dry, "dry-run must not mutate epoch");

    // 3. Live Atelier self-upgrade via apply-atelier --allow-upgrade --allow-self-upgrade (Tx 1 enum + ShadowSwap)
    let mig_count_before: i64 = env
        .admin
        .query_one("SELECT count(*) FROM runtime.schema_migrations WHERE schema_name = 'atelier'", &[])
        .await
        .unwrap()
        .get(0);
    let compat_out_path = tmp_dir.join("live-compat.json");
    let out_upgrade = Command::new(dba_ops_bin())
        .args([
            "migrate",
            "apply-atelier",
            "--dsn",
            &apply_dsn,
            "--atelier-dsn",
            &atelier_dsn,
            "--project",
            &self_project_id,
            "--revision",
            &v2_rev_id,
            "--allow-upgrade",
            "--allow-self-upgrade",
            "--from-manifest",
            v1_manifest_path.to_str().unwrap(),
            "--report-out",
            compat_out_path.to_str().unwrap(),
        ])
        .output()
        .await
        .expect("run live atelier self-upgrade");
    assert!(
        out_upgrade.status.success(),
        "live atelier self-upgrade failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out_upgrade.stdout),
        String::from_utf8_lossy(&out_upgrade.stderr)
    );
    verify_schema_hash(&env.admin, "atelier", &v2_sha)
        .await
        .expect("verify_schema_hash must report v2_sha after upgrade");

    let epoch_after_upgrade: i64 = env
        .admin
        .query_one("SELECT epoch FROM runtime.schema_type_epoch WHERE id = 1", &[])
        .await
        .unwrap()
        .get(0);
    assert!(epoch_after_upgrade > epoch_before_dry, "upgrade must bump schema_type_epoch");

    let action_upgrade: String = env
        .admin
        .query_one(
            "SELECT action::text FROM runtime.schema_migrations WHERE schema_name = 'atelier' ORDER BY migration_seq DESC LIMIT 1",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(action_upgrade, "upgrade");

    // Verify owner_team column converged into atelier.model_project and v_project_ast_entities still works
    let proj_cnt: i64 = env
        .admin
        .query_one(
            "SELECT count(*) FROM atelier.model_project WHERE owner_team = 'platform'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(proj_cnt, 1, "ShadowSwap must backfill and preserve model_project rows");

    let ast_view_cnt: i64 = env
        .admin
        .query_one("SELECT count(*) FROM atelier.v_project_ast_entities", &[])
        .await
        .unwrap()
        .get(0);
    assert!(ast_view_cnt >= 1, "v_project_ast_entities view must remain live after ShadowSwap");

    // Verify discover_surface exposes 'nightly' enum label after upgrade
    let gw_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &env.db_name,
    );
    let gw_client = connect(&gw_dsn).await;
    gw_client.batch_execute("BEGIN;").await.unwrap();
    gw_client
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', 'atelier_author,atelier_viewer', true)",
            &[&tenant_id.to_string(), &instance_id.to_string(), &principal_id.to_string()],
        )
        .await
        .unwrap();
    let disc_v2: Value = gw_client
        .query_one("SELECT runtime.discover_surface('all', 3, 'all')", &[])
        .await
        .unwrap()
        .get(0);
    gw_client.batch_execute("COMMIT;").await.unwrap();
    let v2_labels = disc_v2["types"]["atelier.release_channel"]["enum"]
        .as_array()
        .expect("v2 release_channel enum labels");
    assert!(
        v2_labels.iter().any(|v| v == "nightly"),
        "discover_surface must expose 'nightly' after v2 upgrade: {v2_labels:?}"
    );

    // 3b. Stale baseline check (Thread 1): upgrading v1 -> v2 while already at v2 must be refused before Tx 1
    let out_stale = Command::new(dba_ops_bin())
        .args([
            "migrate",
            "upgrade",
            "--dsn",
            &apply_dsn,
            "--from-manifest",
            v1_manifest_path.to_str().unwrap(),
            "--to-manifest",
            tmp_dir.join("v2/forma.toml").to_str().unwrap(),
            "--allow-self-upgrade",
        ])
        .output()
        .await
        .expect("run stale baseline upgrade");
    assert!(
        !out_stale.status.success(),
        "stale --from-manifest upgrade must fail when schema is already at v2"
    );
    assert!(
        String::from_utf8_lossy(&out_stale.stderr).contains("expected baseline from_sha256"),
        "unexpected stale baseline stderr: {}",
        String::from_utf8_lossy(&out_stale.stderr)
    );

    // 3c. Post-upgrade write on v2 (Thread 2): update model_project.title and verify it survives ShadowSwap rollback
    let updated_rows = env
        .admin
        .execute(
            "UPDATE atelier.model_project SET title = 'Alpha Studio Post-V2' WHERE public_id = $1::text::uuid",
            &[&self_project_id],
        )
        .await
        .expect("post-upgrade title update");
    assert_eq!(updated_rows, 1, "expected 1 seeded model_project row updated");

    // 4. Live Rollback from v2 back to v1 (ADR-033): append-only ledger + epoch bump + hidden 'nightly' label + post-upgrade write preservation
    let out_rollback = Command::new(dba_ops_bin())
        .args([
            "migrate",
            "rollback",
            "--dsn",
            &apply_dsn,
            "--from-manifest",
            v1_manifest_path.to_str().unwrap(),
            "--to-manifest",
            tmp_dir.join("v2/forma.toml").to_str().unwrap(),
            "--allow-self-upgrade",
        ])
        .output()
        .await
        .expect("run live atelier rollback");
    assert!(
        out_rollback.status.success(),
        "live atelier rollback failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out_rollback.stdout),
        String::from_utf8_lossy(&out_rollback.stderr)
    );

    let title_after_rb: String = env
        .admin
        .query_one(
            "SELECT title::text FROM atelier.model_project WHERE public_id = $1::text::uuid",
            &[&self_project_id],
        )
        .await
        .expect("read title after rollback")
        .get(0);
    assert_eq!(
        title_after_rb, "Alpha Studio Post-V2",
        "post-upgrade write must be preserved across ShadowSwap rollback"
    );

    // Append-only ledger check: mig_count_before + 2 (1 upgrade + 1 rollback), head == v1_sha
    let mig_count_after: i64 = env
        .admin
        .query_one("SELECT count(*) FROM runtime.schema_migrations WHERE schema_name = 'atelier'", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(mig_count_after, mig_count_before + 2);
    verify_schema_hash(&env.admin, "atelier", &v1_sha)
        .await
        .expect("verify_schema_hash must return v1_sha after rollback");

    let head_row = env
        .admin
        .query_one(
            "SELECT package_sha256, action::text FROM runtime.schema_migrations WHERE schema_name = 'atelier' ORDER BY migration_seq DESC LIMIT 1",
            &[],
        )
        .await
        .unwrap();
    let head_sha = head_row.get::<_, PgWire<Sha256Digest>>(0).0.to_hex();
    let head_action: String = head_row.get(1);
    assert_eq!(head_sha, v1_sha);
    assert_eq!(head_action, "rollback");

    let epoch_after_rollback: i64 = env
        .admin
        .query_one("SELECT epoch FROM runtime.schema_type_epoch WHERE id = 1", &[])
        .await
        .unwrap()
        .get(0);
    assert!(
        epoch_after_rollback > epoch_after_upgrade,
        "rollback must monotonically bump schema_type_epoch"
    );

    // Verify discover_surface hides 'nightly' after rollback via restored contract_type_facets
    gw_client.batch_execute("BEGIN;").await.unwrap();
    gw_client
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', 'atelier_author,atelier_viewer', true)",
            &[&tenant_id.to_string(), &instance_id.to_string(), &principal_id.to_string()],
        )
        .await
        .unwrap();
    let disc_rb: Value = gw_client
        .query_one("SELECT runtime.discover_surface('all', 3, 'all')", &[])
        .await
        .unwrap()
        .get(0);
    gw_client.batch_execute("COMMIT;").await.unwrap();
    let rb_labels = disc_rb["types"]["atelier.release_channel"]["enum"]
        .as_array()
        .expect("post-rollback release_channel enum labels");
    assert!(
        !rb_labels.iter().any(|v| v == "nightly"),
        "discover_surface must hide Tx 1 'nightly' label after rollback: {rb_labels:?}"
    );

    // 4b. Subsequent forward upgrade while 'nightly' remains catalog-retained and facet-hidden (Thread 8)
    let v1b_dir = tmp_dir.join("v1b");
    fs::create_dir_all(v1b_dir.join("models")).unwrap();
    fs::copy(&v1_manifest_path, v1b_dir.join("forma.toml")).unwrap();
    let v1_model_text = fs::read_to_string(v1_manifest_path.parent().unwrap().join("models/atelier.toml")).unwrap();
    let v1b_model_text = format!(
        "{v1_model_text}\n[[entities.model_project.sidecars]]\nattribute = \"billing_tag\"\npg_type = \"text\"\ndefault = \"'std'\"\nconvergence = \"vertical_extension\"\n"
    );
    fs::write(v1b_dir.join("models/atelier.toml"), v1b_model_text).unwrap();
    let out_subsequent = Command::new(dba_ops_bin())
        .args([
            "migrate",
            "verify-upgrade",
            "--dsn",
            &apply_dsn,
            "--from-manifest",
            v1_manifest_path.to_str().unwrap(),
            "--to-manifest",
            v1b_dir.join("forma.toml").to_str().unwrap(),
            "--allow-self-upgrade",
            "--dry-run",
        ])
        .output()
        .await
        .expect("run subsequent dry-run with retained enum");
    assert!(
        out_subsequent.status.success(),
        "subsequent forward upgrade dry-run failed with previously retained Tx 1 enum:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out_subsequent.stdout),
        String::from_utf8_lossy(&out_subsequent.stderr)
    );

    // 5. Re-upgrade with --contract to verify __prev and staging sidecar cleanup
    let out_contract = Command::new(dba_ops_bin())
        .args([
            "migrate",
            "upgrade",
            "--dsn",
            &apply_dsn,
            "--from-manifest",
            v1_manifest_path.to_str().unwrap(),
            "--to-manifest",
            tmp_dir.join("v2/forma.toml").to_str().unwrap(),
            "--allow-self-upgrade",
            "--contract",
        ])
        .output()
        .await
        .expect("run upgrade --contract");
    assert!(
        out_contract.status.success(),
        "upgrade --contract failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out_contract.stdout),
        String::from_utf8_lossy(&out_contract.stderr)
    );
    let sidecar_exists: bool = env
        .admin
        .query_one(
            "SELECT pg_catalog.to_regclass('migration_staging.model_project__owner_team') IS NOT NULL",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert!(!sidecar_exists, "--contract must drop migration_staging sidecar");
    })
    .await;
}

#[tokio::test]
async fn m8_1_standalone_kernel_migration_upgrades_pre_m8_1_schema_migrations() {
    with_m81_env(|env| async move {
    let mig_path =
        workspace_root().join("sql/kernel/migrations/20261221_m8_1_schema_migrations_action.sql");
    let mig_sql = fs::read_to_string(&mig_path).expect("read standalone kernel migration");

    // Simulate a pre-M8.1 database: drop action column, drop migration_action enum,
    // add pre-M8.1 single-column UNIQUE(package_sha256) AND a composite UNIQUE(schema_name, package_sha256)
    // to verify the migration drops ONLY the single-column constraint.
    env.admin
        .batch_execute(
            "SET ROLE pgaaf_migration_owner; \
             ALTER TABLE runtime.schema_migrations DROP COLUMN action; \
             DROP TYPE runtime.migration_action; \
             ALTER TABLE runtime.schema_migrations ADD CONSTRAINT schema_migrations_package_sha256_key UNIQUE (package_sha256); \
             ALTER TABLE runtime.schema_migrations ADD CONSTRAINT schema_migrations_schema_pkg_composite_key UNIQUE (schema_name, package_sha256); \
             RESET ROLE;",
        )
        .await
        .expect("simulate pre-M8.1 schema_migrations");

    // Run standalone kernel migration twice to prove runnable upgrade path + idempotency
    env.admin
        .batch_execute(&mig_sql)
        .await
        .expect("first run of standalone kernel migration");
    env.admin
        .batch_execute(&mig_sql)
        .await
        .expect("second (idempotent) run of standalone kernel migration");

    let composite_preserved: bool = env
        .admin
        .query_one(
            "SELECT EXISTS ( \
                SELECT 1 FROM pg_catalog.pg_constraint con \
                JOIN pg_catalog.pg_class c ON c.oid = con.conrelid \
                JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                WHERE n.nspname = 'runtime' AND c.relname = 'schema_migrations' \
                  AND con.conname = 'schema_migrations_schema_pkg_composite_key' \
            )",
            &[],
        )
        .await
        .expect("check composite constraint preserved")
        .get(0);
    assert!(
        composite_preserved,
        "standalone kernel migration must preserve composite UNIQUE constraints mentioning package_sha256"
    );

    // Drop the synthetic composite constraint so we can insert duplicate (schema_name, package_sha256) rows
    env.admin
        .batch_execute(
            "SET ROLE pgaaf_migration_owner; \
             ALTER TABLE runtime.schema_migrations DROP CONSTRAINT schema_migrations_schema_pkg_composite_key; \
             RESET ROLE;",
        )
        .await
        .expect("drop synthetic composite constraint");

    // Verify duplicate package_sha256 with 'upgrade' and 'rollback' actions now succeed
    let dup_sha = Sha256Digest::from_hex(&"ab".repeat(32)).unwrap();
    let dup_wire = PgWire(dup_sha);
    for action in ["apply", "upgrade", "rollback"] {
        env.admin
            .execute(
                &format!(
                    "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver, action) \
                     VALUES ($1, 'atelier', '3.0', '{action}'::runtime.migration_action)"
                ),
                &[&dup_wire],
            )
            .await
            .unwrap_or_else(|e| panic!("insert action={action} after migration failed: {e}"));
    }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn m8_1_ddl_roundtrip_matrix_live_pg19() {
    ensure_binaries_built().await;

    with_m81_env(|env| async move {
        let root = workspace_root();
        let apply_role = format!("pgaaf_m81_matrix_{}", Uuid::now_v7().simple());
        let apply_pw = "pgaaf_m81_matrix_pw";
        env.admin
            .batch_execute(&format!(
                "CREATE ROLE {apply_role} LOGIN PASSWORD '{apply_pw}' NOSUPERUSER NOBYPASSRLS INHERIT; \
                 GRANT CREATE ON DATABASE {} TO {apply_role}; \
                 GRANT pgaaf_migration_owner, pgaaf_kernel_exec TO {apply_role};",
                env.db_name
            ))
            .await
            .expect("provision matrix apply role");
        let apply_dsn = dsn_for_role(&primary_dsn(), &apply_role, apply_pw, &env.db_name);

        let v1_manifest_path = root.join("forma/atelier/forma.toml");
        let v1_models_path = root.join("forma/atelier/models/atelier.toml");
        let v1_manifest_src = fs::read_to_string(&v1_manifest_path).expect("read v1 manifest");
        let v1_models_src = fs::read_to_string(&v1_models_path).expect("read v1 models");

        let tmp_dir = std::env::temp_dir().join(format!("pgaaf-m81-matrix-{}", Uuid::now_v7()));
        let _tmp_guard = TempDirGuard(tmp_dir.clone());
        let v2_dir = tmp_dir.join("v2");
        let v2b_dir = tmp_dir.join("v2b");
        fs::create_dir_all(v2_dir.join("models")).unwrap();
        fs::create_dir_all(v2b_dir.join("models")).unwrap();

        // v2 exercises the combined DDL matrix on live PG 19:
        // - new enum `release_tier` (Tx 1)
        // - ShadowSwap sidecar `owner_team` on `model_project` (drops __prev outgoing FKs on cutover)
        // - VerticalExtension sidecar `billing_tag` on non-swapped `model_revision`
        // - generated_virtual column `double_score` declared BEFORE its new source column `score`
        // - wildcard view `v_rev_star` + uppercase unquoted view dependency `a_summary -> atelier.Z_SOURCE`
        // - query-calling-query pair `z_consumer -> atelier.a_source()`
        let v2_manifest_src = format!(
            "{v1_manifest_src}\n[enums.release_tier]\nlabels = [\"free\", \"pro\"]\n"
        );
        let v2_models_with_cols = v1_models_src.replacen(
            "  { name = \"models_toml\", type = \"text\" },\n  { name = \"forma_ir_sha256\", domain = \"runtime.sha256_bytes\" },\n]",
            "  { name = \"models_toml\", type = \"text\" },\n  { name = \"forma_ir_sha256\", domain = \"runtime.sha256_bytes\" },\n\
  { name = \"double_score\", type = \"bigint\", generated_virtual = \"score * 2\", check = \"double_score >= 0\" },\n\
  { name = \"score\", type = \"bigint\", default = \"0\", check = \"score >= 0\" },\n]",
            1,
        );
        let v2_models_src = format!(
            "{v2_models_with_cols}\n\
[[entities.model_project.sidecars]]\n\
attribute = \"owner_team\"\n\
pg_type = \"text\"\n\
default = \"'platform'\"\n\
convergence = \"shadow_swap\"\n\
live_in_base = false\n\n\
[[entities.model_revision.sidecars]]\n\
attribute = \"billing_tag\"\n\
pg_type = \"text\"\n\
default = \"'std'\"\n\
convergence = \"vertical_extension\"\n\
live_in_base = false\n\n\
[views.v_rev_star]\n\
summary = \"Wildcard view over model_revision.\"\n\
sql_body = \"SELECT * FROM atelier.model_revision\"\n\n\
[views.z_source]\n\
summary = \"Base source view for case-folded dependency test.\"\n\
sql_body = \"SELECT id FROM atelier.model_project\"\n\n\
[views.a_summary]\n\
summary = \"Summary view referencing uppercase unquoted atelier.Z_SOURCE.\"\n\
sql_body = \"SELECT id FROM atelier.Z_SOURCE\"\n\n\
[queries.a_source]\n\
summary = \"Base source query.\"\n\
required_roles = [\"atelier_viewer\", \"atelier_author\"]\n\
surface_visibility = [\"cli\", \"mcp\"]\n\
mcp_tier = \"extended\"\n\
resource_key_columns = []\n\
params = []\n\
returns = [{{ name = \"id\", pg_type = \"bigint\" }}]\n\
sql_body = \"SELECT id FROM atelier.model_project\"\n\n\
[queries.z_consumer]\n\
summary = \"Consumer query calling atelier.a_source().\"\n\
required_roles = [\"atelier_viewer\", \"atelier_author\"]\n\
surface_visibility = [\"cli\", \"mcp\"]\n\
mcp_tier = \"extended\"\n\
resource_key_columns = []\n\
params = []\n\
returns = [{{ name = \"id\", pg_type = \"bigint\" }}]\n\
sql_body = \"SELECT id FROM atelier.a_source()\"\n"
        );
        fs::write(v2_dir.join("forma.toml"), &v2_manifest_src).unwrap();
        fs::write(v2_dir.join("models/atelier.toml"), &v2_models_src).unwrap();

        // 1. Live roundtrip proof: v1 -> v2 (forward + Gate 1/2) -> v1 (rollback + Gate 1/2)
        let report_path = tmp_dir.join("matrix-verify-report.json");
        let out_verify = Command::new(dba_ops_bin())
            .args([
                "migrate",
                "verify-upgrade",
                "--dsn",
                &apply_dsn,
                "--from-manifest",
                v1_manifest_path.to_str().unwrap(),
                "--to-manifest",
                v2_dir.join("forma.toml").to_str().unwrap(),
                "--allow-self-upgrade",
                "--report-out",
                report_path.to_str().unwrap(),
            ])
            .output()
            .await
            .expect("run live matrix verify-upgrade");
        assert!(
            out_verify.status.success(),
            "live DDL matrix verify-upgrade failed:\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&out_verify.stdout),
            String::from_utf8_lossy(&out_verify.stderr)
        );
        let report: Value =
            serde_json::from_str(&fs::read_to_string(&report_path).unwrap()).unwrap();
        assert_eq!(report["verified"], json!(true));
        assert_eq!(report["forward_proof"]["gate1_zero_orphans"], json!(true));
        assert_eq!(report["forward_proof"]["gate1_constraint_hash_matches"], json!(true));
        assert_eq!(report["forward_proof"]["gate2_plpgsql_errors"], json!([]));
        assert_eq!(report["rollback_proof"]["gate1_zero_orphans"], json!(true));
        assert_eq!(report["rollback_proof"]["gate1_constraint_hash_matches"], json!(true));
        assert_eq!(report["rollback_proof"]["gate2_plpgsql_errors"], json!([]));
        assert_eq!(report["rollback_proof"]["a3_attnotnull_violations"], json!(0));

        // 2. Re-upgrade from rolled-back v1 -> v2b adding a new label 'enterprise' to retained enum `release_tier`
        //    and using `'enterprise'::atelier.release_tier` as a column default in Tx 2.
        let v2b_manifest_src = format!(
            "{v1_manifest_src}\n[enums.release_tier]\nlabels = [\"free\", \"pro\", \"enterprise\"]\n"
        );
        let v2b_models_src = v2_models_src.replace(
            "  { name = \"score\", type = \"bigint\", default = \"0\", check = \"score >= 0\" },\n]",
            "  { name = \"score\", type = \"bigint\", default = \"0\", check = \"score >= 0\" },\n\
  { name = \"tier_code\", enum = \"atelier.release_tier\", default = \"'enterprise'::atelier.release_tier\" },\n]",
        );
        fs::write(v2b_dir.join("forma.toml"), &v2b_manifest_src).unwrap();
        fs::write(v2b_dir.join("models/atelier.toml"), &v2b_models_src).unwrap();

        let out_reupgrade = Command::new(dba_ops_bin())
            .args([
                "migrate",
                "upgrade",
                "--dsn",
                &apply_dsn,
                "--from-manifest",
                v1_manifest_path.to_str().unwrap(),
                "--to-manifest",
                v2b_dir.join("forma.toml").to_str().unwrap(),
                "--allow-self-upgrade",
                "--contract",
            ])
            .output()
            .await
            .expect("run live re-upgrade with retained enum new label");
        assert!(
            out_reupgrade.status.success(),
            "re-upgrade with retained enum new label failed:\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&out_reupgrade.stdout),
            String::from_utf8_lossy(&out_reupgrade.stderr)
        );
    })
    .await;
}
