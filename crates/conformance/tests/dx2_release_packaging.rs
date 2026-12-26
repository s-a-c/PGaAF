#![forbid(unsafe_code)]

use pgaaf_bin_gateway::build_health_router;
use pgaaf_bin_gateway::health::start_health_listener;
use serde_json::Value;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::net::TcpListener;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn read_repo_file(rel: &str) -> String {
    let path = workspace_root().join(rel);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

fn find_unpinned_uses_lines(yaml: &str) -> Vec<String> {
    let mut bad = Vec::new();
    for (idx, line) in yaml.lines().enumerate() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("uses:").or_else(|| trimmed.strip_prefix("- uses:")) {
            let value = rest.split('#').next().unwrap_or("").trim().trim_matches('"').trim_matches('\'');
            let Some((_, ref_part)) = value.rsplit_once('@') else {
                bad.push(format!("line {}: missing @SHA pin in `{value}`", idx + 1));
                continue;
            };
            let is_sha40 = ref_part.len() == 40 && ref_part.bytes().all(|b| b.is_ascii_hexdigit());
            if !is_sha40 {
                bad.push(format!("line {}: non-SHA pin `{ref_part}` in `{value}`", idx + 1));
            }
        }
    }
    bad
}

fn find_job_level_runner_env(yaml: &str) -> Vec<String> {
    let mut bad = Vec::new();
    let mut in_jobs = false;
    let mut current_job_indent: Option<usize> = None;
    let mut in_env = false;
    let mut env_indent = 0usize;
    for (idx, raw) in yaml.lines().enumerate() {
        let stripped = raw.trim_start_matches(' ');
        let indent = raw.len() - stripped.len();
        if stripped.is_empty() || stripped.starts_with('#') {
            continue;
        }
        if indent == 0 {
            in_jobs = stripped == "jobs:";
            current_job_indent = None;
            in_env = false;
            continue;
        }
        if !in_jobs {
            continue;
        }
        if in_env && indent <= env_indent {
            in_env = false;
        }
        if let Some(j_indent) = current_job_indent {
            if indent <= j_indent {
                current_job_indent = Some(indent);
            } else if stripped == "env:" && indent == j_indent + 2 {
                in_env = true;
                env_indent = indent;
                continue;
            }
        } else {
            current_job_indent = Some(indent);
        }
        if in_env && stripped.contains("runner.") && stripped.contains("${{") {
            bad.push(format!("line {}: runner.* invalid in job env", idx + 1));
        }
    }
    bad
}

fn find_forbidden_oci_terms(dockerfile: &str) -> Vec<&'static str> {
    let all_stages = dockerfile
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
        .to_ascii_lowercase();
    let runtime_part = dockerfile
        .split("FROM gcr.io/distroless/")
        .nth(1)
        .unwrap_or(dockerfile)
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
        .to_ascii_lowercase();
    let mut hits = Vec::new();
    for term in ["postgis", "seam_spatial", "libgeos", "libproj", "libgdal", "slint"] {
        if all_stages.contains(term) {
            hits.push(term);
        }
    }
    for term in ["curl", "apt-get"] {
        if runtime_part.contains(term) {
            hits.push(term);
        }
    }
    hits
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn resolve_gateway_bin() -> PathBuf {
    if let Ok(path) = std::env::var("CARGO_BIN_EXE_pgaaf-gateway") {
        let p = PathBuf::from(path);
        if p.exists() {
            return p;
        }
    }
    let candidate = workspace_root().join("target/debug/pgaaf-gateway");
    if candidate.exists() {
        return candidate;
    }
    let status = Command::new("cargo")
        .args(["build", "--package", "pgaaf-bin-gateway", "--bin", "pgaaf-gateway"])
        .current_dir(workspace_root())
        .status()
        .expect("build pgaaf-gateway binary");
    assert!(status.success(), "cargo build pgaaf-gateway failed");
    candidate
}

#[test]
fn adr086_canonical_bin_aliases_stripped_release_profile_and_a8_partition() {
    let root_toml = read_repo_file("Cargo.toml");
    for required in [
        "[profile.release]",
        "strip = \"symbols\"",
        "lto = \"thin\"",
        "codegen-units = 1",
        "panic = \"abort\"",
    ] {
        assert!(root_toml.contains(required), "Cargo.toml missing `{required}`");
    }

    let default_members_block = root_toml
        .split("default-members = [")
        .nth(1)
        .and_then(|s| s.split(']').next())
        .expect("default-members block");
    assert!(
        !default_members_block.contains("desktop-slint"),
        "A8 violation: desktop-slint must stay outside default-members"
    );

    let bin_checks = [
        ("crates/bin/cli/Cargo.toml", "default-run = \"pgaaf\"", "name = \"pgaaf\"", "name = \"pgaaf-bin-cli\""),
        ("crates/bin/gateway/Cargo.toml", "default-run = \"pgaaf-gateway\"", "name = \"pgaaf-gateway\"", "name = \"pgaaf-bin-gateway\""),
        ("crates/bin/dba-ops/Cargo.toml", "default-run = \"dba-ops\"", "name = \"dba-ops\"", "name = \"pgaaf-bin-dba-ops\""),
    ];
    for (manifest, default_run, canonical, compat) in bin_checks {
        let text = read_repo_file(manifest);
        assert!(text.contains(default_run), "{manifest} missing `{default_run}`");
        assert!(text.contains(canonical), "{manifest} missing `{canonical}`");
        assert!(text.contains(compat), "{manifest} missing `{compat}`");
    }
    assert!(read_repo_file("crates/forma/Cargo.toml").contains("name = \"forma\""));
    assert!(read_repo_file("crates/surfaces/desktop-slint/Cargo.toml").contains("name = \"pgaaf-desktop\""));
    assert!(workspace_root().join("LICENSE-MIT").is_file(), "LICENSE-MIT missing");
    assert!(workspace_root().join("LICENSE-APACHE").is_file(), "LICENSE-APACHE missing");
}

#[test]
fn adr087_and_adr089_release_workflow_sha_pins_keyless_signing_and_dry_run() {
    let neg_uses = find_unpinned_uses_lines("      - uses: actions/checkout@v4\n");
    assert!(!neg_uses.is_empty(), "negative control must reject @v4 tag pin");
    let neg_runner = find_job_level_runner_env("jobs:\n  a:\n    env:\n      X: ${{ runner.temp }}\n");
    assert!(!neg_runner.is_empty(), "negative control must reject runner.* in job env");

    let workflow = read_repo_file(".github/workflows/release.yml");
    let unpinned = find_unpinned_uses_lines(&workflow);
    assert!(unpinned.is_empty(), "unpinned actions in release.yml:\n{}", unpinned.join("\n"));
    let bad_env = find_job_level_runner_env(&workflow);
    assert!(bad_env.is_empty(), "invalid job env in release.yml:\n{}", bad_env.join("\n"));

    for required in [
        "- 'v*'",
        "workflow_dispatch:",
        "dry_run:",
        "default: true",
        "SOURCE_DATE_EPOCH",
        "CREATED=",
        "--require-auditable",
        "--desktop-only",
        "cargo-auditable",
        "cosign sign",
        "cosign sign-blob",
        "attest-build-provenance",
        "attest-sbom",
        "oci-sbom-",
        "build-headless:",
        "build-desktop:",
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "aarch64-apple-darwin",
        "cyclonedx-json@1.5",
        "pgaaf-headless-${{ needs.preflight-audit.outputs.version }}-${{ matrix.target }}.cdx.json",
        "pgaaf-desktop-${{ needs.preflight-audit.outputs.version }}-${{ matrix.target }}.cdx.json",
    ] {
        assert!(workflow.contains(required), "release.yml missing `{required}`");
    }
    assert!(
        !workflow.contains("subject-path: dist/merged/*.tar.gz"),
        "release.yml must not attest all archives against a single SBOM file"
    );
}

#[test]
fn adr088_oci_dockerfiles_distroless_nonroot_healthcheck_and_gpl_isolation() {
    let neg = find_forbidden_oci_terms("FROM rust:1-bookworm\nRUN echo postgis\nFROM gcr.io/distroless/cc-debian12:nonroot\nRUN apt-get install curl");
    assert!(
        neg.contains(&"postgis") && neg.contains(&"curl") && neg.contains(&"apt-get"),
        "negative control must catch postgis in builder and curl/apt-get in runtime, got {neg:?}"
    );

    let dockerignore = read_repo_file(".dockerignore");
    assert!(dockerignore.contains("target") && dockerignore.contains(".git"));

    let expected = [
        ("infra/oci/Dockerfile.gateway", "CMD [\"serve\"]", "http://127.0.0.1:8080/healthz"),
        ("infra/oci/Dockerfile.outbox-worker", "CMD [\"worker\"]", "http://127.0.0.1:8081/healthz"),
    ];
    for (path, cmd, health_url) in expected {
        let df = read_repo_file(path);
        for token in [
            "gcr.io/distroless/cc-debian12:nonroot@sha256:",
            "rust:1-bookworm@sha256:",
            "USER 65532:65532",
            "cargo auditable build --release --locked",
            "HEALTHCHECK",
            "/usr/local/bin/pgaaf-gateway\", \"healthcheck\"",
            health_url,
            cmd,
            "org.opencontainers.image.licenses=\"MIT OR Apache-2.0\"",
        ] {
            assert!(df.contains(token), "{path} missing `{token}`");
        }
        let forbidden = find_forbidden_oci_terms(&df);
        assert!(
            forbidden.is_empty(),
            "{path} runtime stage contains forbidden terms: {forbidden:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn adr088_live_gateway_and_worker_health_endpoints_and_probe_cli() {
    let bin = resolve_gateway_bin();
    let ver = Command::new(&bin).arg("--version").output().expect("run --version");
    assert!(ver.status.success(), "--version failed");
    assert!(String::from_utf8_lossy(&ver.stdout).contains("pgaaf-gateway"));

    let gw_ready = Arc::new(AtomicBool::new(true));
    let gw_probe_flag = Arc::clone(&gw_ready);
    let gw_app = build_health_router(
        Arc::new(move || {
            let ok = gw_probe_flag.load(Ordering::Acquire);
            Box::pin(async move { ok })
        }),
        Duration::ZERO,
    );
    let gw_listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await.unwrap();
    let gw_addr = gw_listener.local_addr().unwrap();
    let gw_task = tokio::spawn(async move {
        let _ = axum::serve(gw_listener, gw_app).await;
    });

    let wk_ready = Arc::new(AtomicBool::new(false));
    let wk_probe_flag = Arc::clone(&wk_ready);
    let wk_handle = start_health_listener(
        SocketAddr::from(([127, 0, 0, 1], 0)),
        "pgaaf-outbox-worker",
        Arc::new(move || {
            let ok = wk_probe_flag.load(Ordering::Acquire);
            Box::pin(async move { ok })
        }),
        Duration::ZERO,
    )
    .await
    .expect("start worker health listener");

    let run_probe = |url: &str| {
        Command::new(&bin)
            .args(["healthcheck", "--url", url, "--timeout-ms", "1500"])
            .output()
            .expect("run pgaaf-gateway healthcheck")
    };

    assert!(run_probe(&format!("http://{gw_addr}/healthz")).status.success());
    assert!(run_probe(&format!("http://{gw_addr}/readyz")).status.success());
    assert!(run_probe(&format!("http://{}/healthz", wk_handle.addr)).status.success());
    assert!(!run_probe(&format!("http://{}/readyz", wk_handle.addr)).status.success());
    wk_ready.store(true, Ordering::Release);
    assert!(run_probe(&format!("http://{}/readyz", wk_handle.addr)).status.success());
    assert!(!run_probe("file:///etc/passwd").status.success());

    let client = reqwest::Client::new();
    let wk_resp = client.get(format!("http://{}/readyz", wk_handle.addr)).send().await.unwrap();
    assert_eq!(wk_resp.headers().get("cache-control").and_then(|v| v.to_str().ok()), Some("no-store"));

    wk_handle.shutdown_and_wait().await;
    gw_task.abort();
}

#[test]
fn adr087_and_adr089_sbom_generator_partitions_and_local_ci_release_lane() {
    let root = workspace_root();
    let tmp_guard = TempDirGuard(std::env::temp_dir().join(format!("pgaaf-dx2-sbom-{}", std::process::id())));
    std::fs::create_dir_all(&tmp_guard.0).unwrap();
    let headless_path = tmp_guard.0.join("headless.cdx.json");
    let desktop_path = tmp_guard.0.join("desktop.cdx.json");

    let generate_sbom = |partition: &str, out: &Path| {
        let status = Command::new("python3")
            .args([
                "scripts/generate-sbom.py",
                "--partition",
                partition,
                "--version",
                "0.1.0-test",
                "--source-date-epoch",
                "1700000000",
                "--output",
                out.to_str().unwrap(),
            ])
            .current_dir(&root)
            .status()
            .expect("run generate-sbom.py");
        assert!(status.success(), "generate-sbom.py --partition {partition} failed");
        serde_json::from_str::<Value>(&std::fs::read_to_string(out).unwrap()).unwrap()
    };

    let headless = generate_sbom("headless", &headless_path);
    assert_eq!(headless["bomFormat"], "CycloneDX");
    assert_eq!(headless["specVersion"], "1.5");
    let h_comps = headless["components"].as_array().expect("headless components");
    assert!(!h_comps.is_empty());
    assert!(
        h_comps.iter().all(|c| c["purl"].as_str().is_some_and(|p| p.starts_with("pkg:cargo/"))),
        "all components must carry pkg:cargo/ purls"
    );
    assert!(
        h_comps.iter().all(|c| !c["name"].as_str().unwrap_or("").to_ascii_lowercase().contains("slint")),
        "headless SBOM must exclude Slint"
    );

    let desktop = generate_sbom("desktop", &desktop_path);
    let d_comps = desktop["components"].as_array().expect("desktop components");
    assert!(
        d_comps.iter().any(|c| c["name"] == "pgaaf-surface-desktop-slint"),
        "desktop SBOM must include pgaaf-surface-desktop-slint"
    );

    let local_ci = read_repo_file("scripts/local-ci.sh");
    assert!(local_ci.contains("release)   run_release_lane ;;"));
    assert!(local_ci.contains("scripts/release-package.sh --dry-run"));
}

#[test]
fn adr090_dx2_docs_valid_prefixes_and_navigation_parity() {
    let root = workspace_root();
    assert!(root.join("docs/05-architecture/0562-dx2-signed-releases-oci-images-and-sboms-decisions.md").is_file());
    assert!(root.join("docs/06-guides/0607-signed-releases-oci-and-sbom-verification.md").is_file());

    for entry in std::fs::read_dir(root.join("docs/06-guides")).expect("read docs/06-guides") {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.starts_with("0606-"), "invalid 3-divisible prefix 0606 found: {name}");
    }

    assert!(read_repo_file("docs/05-architecture/0501-contents.md").contains("0562-dx2-signed-releases-oci-images-and-sboms-decisions.md"));
    assert!(read_repo_file("docs/05-architecture/0598-index.md").contains("0562-dx2-signed-releases-oci-images-and-sboms-decisions.md"));
    assert!(read_repo_file("docs/06-guides/0601-contents.md").contains("0607-signed-releases-oci-and-sbom-verification.md"));
    assert!(read_repo_file("docs/06-guides/0698-index.md").contains("0607-signed-releases-oci-and-sbom-verification.md"));
}
