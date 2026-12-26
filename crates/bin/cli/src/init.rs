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
    /// Probe GET <gateway>/v3/surface?surface=cli&tier=core after writing config
    #[arg(long)]
    pub(crate) probe_gateway: bool,
    /// Allow overwriting existing scaffold files
    #[arg(long)]
    pub(crate) force: bool,
    /// Validate and preview actions without writing files
    #[arg(long)]
    pub(crate) dry_run: bool,
}

async fn probe_gateway_surface(client: &reqwest::Client, base: &str, bearer: Option<&str>) -> Value {
    let url = format!("{}/v3/surface?surface=cli&tier=core", base.trim_end_matches('/'));
    let mut req = client.get(&url).timeout(Duration::from_secs(3));
    if let Some(tok) = bearer {
        req = req.bearer_auth(tok);
    }
    match req.send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let reachable = status < 500;
            json!({
                "checked": true,
                "url": url,
                "http_status": status,
                "reachable": reachable,
            })
        }
        Err(err) => json!({
            "checked": true,
            "url": url,
            "reachable": false,
            "error": err.to_string(),
        }),
    }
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
        probe_gateway_surface(&rt.client, &target_gateway, rt.bearer.as_deref()).await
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
}
