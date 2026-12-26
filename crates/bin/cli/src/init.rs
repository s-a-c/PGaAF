#![forbid(unsafe_code)]

use crate::CliRuntime;
use clap::Args;
use pgaaf_forma::{ScaffoldOptions, ScaffoldTemplate, scaffold_app};
use pgaaf_surface_cli::render_output;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

#[derive(Args, Debug, Clone)]
pub(crate) struct InitArgs {
    /// Optional consumer app name to scaffold under <out_dir>/<app>
    pub(crate) app: Option<String>,
    /// Target PostgreSQL 19 schema (defaults to <app>)
    #[arg(long)]
    pub(crate) schema: Option<String>,
    /// Primary aggregate entity name
    #[arg(long, default_value = "item")]
    pub(crate) entity: String,
    /// Starter template (minimal or temporal)
    #[arg(long, default_value = "minimal")]
    pub(crate) template: String,
    /// Root directory where the scaffolded app folder is written
    #[arg(long, default_value = "forma")]
    pub(crate) out_dir: PathBuf,
    /// Optional Rust decision crate path recorded in forma.toml
    #[arg(long)]
    pub(crate) rust_crate: Option<String>,
    /// Gateway URL written to <state_dir>/config.json
    #[arg(long)]
    pub(crate) gateway_url: Option<String>,
    /// Probe <gateway>/healthz, /readyz, and /v3/surface?surface=cli&tier=core after writing config
    #[arg(long)]
    pub(crate) probe_gateway: bool,
    /// Allow overwriting existing scaffold files
    #[arg(long)]
    pub(crate) force: bool,
    /// Validate and preview actions without writing files
    #[arg(long)]
    pub(crate) dry_run: bool,
}

async fn probe_health_endpoint(client: &reqwest::Client, url: String) -> (bool, Value) {
    match client.get(&url).timeout(Duration::from_secs(3)).send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let ok = status == 200;
            (
                ok,
                json!({
                    "url": url,
                    "http_status": status,
                    "ok": ok,
                }),
            )
        }
        Err(err) => (
            false,
            json!({
                "url": url,
                "ok": false,
                "error": err.to_string(),
            }),
        ),
    }
}

async fn probe_surface_endpoint(
    client: &reqwest::Client,
    url: String,
    bearer: Option<&str>,
) -> (bool, Value) {
    let mut req = client.get(&url).timeout(Duration::from_secs(3));
    if let Some(tok) = bearer {
        req = req.bearer_auth(tok);
    }
    match req.send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let reachable = status < 500;
            (
                reachable,
                json!({
                    "url": url,
                    "http_status": status,
                    "reachable": reachable,
                }),
            )
        }
        Err(err) => (
            false,
            json!({
                "url": url,
                "reachable": false,
                "error": err.to_string(),
            }),
        ),
    }
}

async fn probe_gateway(client: &reqwest::Client, base: &str, bearer: Option<&str>) -> Value {
    let trimmed = base.trim_end_matches('/');
    let health_url = format!("{trimmed}/healthz");
    let ready_url = format!("{trimmed}/readyz");
    let surface_url = format!("{trimmed}/v3/surface?surface=cli&tier=core");
    let ((health_ok, health), (ready_ok, readiness), (surface_reachable, surface)) = tokio::join!(
        probe_health_endpoint(client, health_url),
        probe_health_endpoint(client, ready_url),
        probe_surface_endpoint(client, surface_url, bearer),
    );
    json!({
        "checked": true,
        "reachable": health_ok && surface_reachable,
        "healthy": health_ok,
        "ready": ready_ok,
        "health": health,
        "readiness": readiness,
        "surface": surface,
    })
}

fn shell_quote(raw: &str) -> String {
    format!("'{}'", raw.replace('\'', "'\\''"))
}

fn build_next_steps(app: Option<&str>, out_dir: &Path) -> Vec<String> {
    let mut steps = vec![
        "dba-ops dev-bootstrap --admin-dsn postgres://postgres@127.0.0.1:5432/postgres --check-only".to_string(),
        "dba-ops dev-bootstrap --admin-dsn postgres://postgres@127.0.0.1:5432/postgres --target-db pgaaf_dev --env-out .pgaaf-dev.env".to_string(),
    ];
    if let Some(name) = app {
        let manifest = out_dir.join(name).join("forma.toml");
        steps.push(format!(
            "forma build --manifest {} --out /tmp/pgaaf-dist --rust-out /tmp/pgaaf-gen/mod.rs --sql-bundle-out {}",
            shell_quote(&manifest.display().to_string()),
            shell_quote(&format!("/tmp/pgaaf-gen/{name}.sql"))
        ));
    }
    steps.push("pgaaf surface refresh && pgaaf surface inspect".to_string());
    steps
}

pub(crate) async fn handle_init(rt: &mut CliRuntime, args: InitArgs) -> ExitCode {
    let target_gateway = args
        .gateway_url
        .clone()
        .or_else(|| rt.globals.gateway.clone())
        .unwrap_or_else(|| rt.base.clone());

    let scaffolded_json = if let Some(app_name) = &args.app {
        let template = match ScaffoldTemplate::parse(&args.template) {
            Ok(t) => t,
            Err(err) => {
                eprintln!("pgaaf init error: {err}");
                return ExitCode::from(64);
            }
        };
        let opts = ScaffoldOptions {
            app_name: app_name.clone(),
            schema: args.schema.clone().unwrap_or_else(|| app_name.clone()),
            entity: args.entity.clone(),
            template,
            rust_crate: args.rust_crate.clone(),
            force: args.force,
            dry_run: args.dry_run,
        };
        match scaffold_app(&opts, &args.out_dir) {
            Ok(res) => Some(json!({
                "app": res.app_name,
                "schema": res.schema,
                "entity": res.entity,
                "template": res.template.as_str(),
                "package_sha256": res.package_sha256,
                "dir": res.app_dir.display().to_string(),
                "files": res.files.iter().map(|f| f.relative_path.display().to_string()).collect::<Vec<_>>(),
            })),
            Err(err) => {
                eprintln!("pgaaf init error: {err}");
                return ExitCode::from(64);
            }
        }
    } else {
        None
    };

    if !args.dry_run {
        if let Err(err) = rt
            .cli_config
            .set_field(&rt.profile, "gateway_url", target_gateway.clone())
        {
            eprintln!("pgaaf init config error: {err}");
            return ExitCode::from(64);
        }
        if let Err(err) = rt.cli_config.save(&rt.config_path) {
            eprintln!("pgaaf init config save failed: {err}");
            return ExitCode::from(73);
        }
    }

    let gateway_probe = if args.probe_gateway {
        probe_gateway(&rt.client, &target_gateway, rt.bearer.as_deref()).await
    } else {
        json!({ "checked": false })
    };

    let summary = json!({
        "ok": true,
        "dry_run": args.dry_run,
        "profile": rt.profile,
        "gateway": target_gateway,
        "config_path": rt.config_path.display().to_string(),
        "scaffolded": scaffolded_json,
        "gateway_probe": gateway_probe,
        "next_steps": build_next_steps(args.app.as_deref(), &args.out_dir),
    });
    println!("{}", render_output(&summary, rt.globals.output.into()));
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_forma::FormaPackage;
    use pgaaf_surface_cli::CliConfig;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_tmp(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("pgaaf-cli-init-{label}-{nanos}"));
        fs::create_dir_all(&dir).expect("mkdir tmp");
        dir
    }

    #[test]
    fn fail_closed_on_malformed_config_json() {
        let tmp = unique_tmp("badcfg");
        let cfg_path = tmp.join("config.json");
        fs::write(&cfg_path, "{ not json").expect("write bad config");
        assert!(
            CliConfig::load(&cfg_path).is_err(),
            "malformed config.json must fail closed"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn scaffold_invoked_by_init_compiles_cleanly() {
        let tmp = unique_tmp("scaffold");
        let opts = ScaffoldOptions {
            app_name: "orders".to_string(),
            schema: "orders".to_string(),
            entity: "order_item".to_string(),
            template: ScaffoldTemplate::Temporal,
            rust_crate: None,
            force: false,
            dry_run: false,
        };
        let res = scaffold_app(&opts, &tmp).expect("scaffold");
        let pkg = FormaPackage::compile_from_manifest(&res.app_dir.join("forma.toml"))
            .expect("compile scaffolded app");
        assert_eq!(pkg.manifest.package_sha256, res.package_sha256);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn build_next_steps_quotes_paths_with_spaces() {
        let steps = build_next_steps(Some("orders"), Path::new("/tmp/my apps"));
        let build_cmd = steps
            .iter()
            .find(|s| s.starts_with("forma build"))
            .expect("forma build step");
        assert!(
            build_cmd.contains("'/tmp/my apps/orders/forma.toml'"),
            "expected shell-quoted manifest path, got: {build_cmd}"
        );
    }

    async fn spawn_probe_mock(
        health_status: u16,
        ready_status: u16,
        surface_status: u16,
    ) -> (
        String,
        std::sync::Arc<tokio::sync::Mutex<Vec<(String, Option<String>)>>>,
        tokio::sync::oneshot::Sender<()>,
    ) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock");
        let addr = listener.local_addr().expect("mock addr");
        let seen = std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let seen_bg = std::sync::Arc::clone(&seen);
        let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel::<()>();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut stop_rx => break,
                    accepted = listener.accept() => {
                        let Ok((mut sock, _)) = accepted else { break };
                        let mut buf = vec![0u8; 4096];
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let path = req
                            .lines()
                            .next()
                            .and_then(|l| l.split_whitespace().nth(1))
                            .unwrap_or("/")
                            .to_string();
                        let auth = req
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.eq_ignore_ascii_case("authorization")
                                    .then(|| v.trim().to_string())
                            });
                        seen_bg.lock().await.push((path.clone(), auth));
                        let code = match path.as_str() {
                            "/healthz" => health_status,
                            "/readyz" => ready_status,
                            p if p.starts_with("/v3/surface") => surface_status,
                            _ => 404,
                        };
                        let reason = match code {
                            200 => "OK",
                            401 => "Unauthorized",
                            503 => "Service Unavailable",
                            _ => "Not Found",
                        };
                        let resp = format!(
                            "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    }
                }
            }
        });
        (format!("http://{addr}"), seen, stop_tx)
    }

    #[tokio::test]
    async fn probe_gateway_reports_health_readiness_and_auth_separation() {
        let client = reqwest::Client::new();

        // 1. All 200; bearer sent ONLY to /v3/surface, never to /healthz or /readyz.
        let (base_ok, seen, stop) = spawn_probe_mock(200, 200, 200).await;
        let res = probe_gateway(&client, &base_ok, Some("secret-token")).await;
        let _ = stop.send(());
        assert_eq!(res["checked"], true);
        assert_eq!(res["healthy"], true);
        assert_eq!(res["ready"], true);
        assert_eq!(res["reachable"], true);
        assert_eq!(res["health"]["http_status"], 200);
        assert_eq!(res["readiness"]["http_status"], 200);
        assert_eq!(res["surface"]["http_status"], 200);

        let recorded = seen.lock().await;
        assert_eq!(recorded.len(), 3);
        for (path, auth) in recorded.iter() {
            if path == "/healthz" || path == "/readyz" {
                assert!(
                    auth.is_none(),
                    "probe must not send Authorization header to {path}"
                );
            } else {
                assert_eq!(auth.as_deref(), Some("Bearer secret-token"));
            }
        }

        // 2. Healthy liveness, 503 readiness, 401 surface => healthy=true, ready=false, reachable=true.
        let (base_degraded, _seen2, stop2) = spawn_probe_mock(200, 503, 401).await;
        let res2 = probe_gateway(&client, &base_degraded, None).await;
        let _ = stop2.send(());
        assert_eq!(res2["healthy"], true);
        assert_eq!(res2["ready"], false);
        assert_eq!(res2["reachable"], true);
        assert_eq!(res2["readiness"]["http_status"], 503);
        assert_eq!(res2["surface"]["http_status"], 401);

        // 3. Closed loopback port => all false.
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral");
        let closed_addr = closed.local_addr().expect("closed addr");
        drop(closed);
        let res3 = probe_gateway(&client, &format!("http://{closed_addr}"), None).await;
        assert_eq!(res3["checked"], true);
        assert_eq!(res3["healthy"], false);
        assert_eq!(res3["ready"], false);
        assert_eq!(res3["reachable"], false);
    }
}
