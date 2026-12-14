#![forbid(unsafe_code)]

use clap::{Parser, Subcommand, ValueEnum};
use pgaaf_foundation::{
    AFTER_TOKEN_HEADER, COMMIT_TOKEN_HEADER, DiscoveryEnvelope, IDEMPOTENCY_KEY_HEADER,
    MCP_SESSION_ID_HEADER, OBSERVED_TOKEN_HEADER, ProblemDetails, format_causal_token_header,
    parse_causal_token_header,
};
use pgaaf_surface_cli::{
    CausalTokenCache, MemoryTokenStore, OutputFormat, exit_code_for_error, render_output,
    resolve_bearer_token,
};
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::process::ExitCode;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use uuid::Uuid;

#[derive(Parser)]
#[command(name = "pgaaf", version = "3.0", about = "PGaAF v3 Zero-Driver Surface CLI")]
struct Cli {
    /// Gateway base URL (e.g. http://127.0.0.1:8080)
    #[arg(long, env = "PGAAF_GATEWAY_URL", default_value = "http://127.0.0.1:8080")]
    gateway: String,

    /// Profile name for causal token cache
    #[arg(long, default_value = "default")]
    profile: String,

    /// Directory where causal.json is persisted
    #[arg(long, env = "PGAAF_STATE_DIR")]
    state_dir: Option<PathBuf>,

    /// Explicit causal token override (<tli>:<HEX>/<HEX>)
    #[arg(long)]
    causal_token: Option<String>,

    /// Output format
    #[arg(long, value_enum, default_value_t = CliFormat::Json)]
    output: CliFormat,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, ValueEnum)]
enum CliFormat {
    Json,
    Table,
}

impl From<CliFormat> for OutputFormat {
    fn from(f: CliFormat) -> Self {
        match f {
            CliFormat::Json => OutputFormat::Json,
            CliFormat::Table => OutputFormat::Table,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Inspect discovered contracts from /v3/surface
    Surface {
        #[command(subcommand)]
        action: SurfaceAction,
    },
    /// Invoke a discovered command or query contract
    Run {
        /// Contract ID (e.g. desk.create_work_item)
        contract_id: String,
        /// Key=Value arguments (parsed as JSON numbers/booleans when valid, else strings)
        #[arg(long = "arg")]
        args: Vec<String>,
        /// Raw JSON object payload (merged with --arg)
        #[arg(long = "json")]
        json_payload: Option<String>,
        /// Explicit Idempotency-Key for command mutations
        #[arg(long)]
        idempotency_key: Option<String>,
        /// Resource key for /v3/resources/{contract_id}/{key}
        #[arg(long)]
        resource_key: Option<String>,
    },
    /// Proxy MCP 2026-07-28 JSON-RPC 2.0 over stdio to the gateway /v3/mcp endpoint
    Mcp {
        #[command(subcommand)]
        action: McpAction,
    },
    /// Launch the Ratatui TUI (or run headless --smoke verification)
    Tui {
        /// Run headless smoke check exercising discover, command, query, and SSE
        #[arg(long)]
        smoke: bool,
        /// Custom work item title for --smoke mode
        #[arg(long)]
        title: Option<String>,
    },
}

#[derive(Subcommand)]
enum SurfaceAction {
    Inspect {
        #[arg(long, default_value = "all")]
        tier: String,
    },
}

#[derive(Subcommand)]
enum McpAction {
    Serve {
        #[arg(long, default_value_t = true)]
        stdio: bool,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let _tui_surface = pgaaf_surface_tui::surface_id();
    let store = MemoryTokenStore::new();
    let bearer = match resolve_bearer_token(&store, &cli.profile) {
        Ok(tok) => tok,
        Err(err) => {
            eprintln!("auth resolution error: {err}");
            return ExitCode::from(77);
        }
    };

    let client = reqwest::Client::new();
    let base = cli.gateway.trim_end_matches('/');
    let cache_path = cli
        .state_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(".pgaaf-state"))
        .join("causal.json");

    match cli.command {
        Commands::Surface {
            action: SurfaceAction::Inspect { tier },
        } => {
            let url = format!("{base}/v3/surface?surface=cli&tier={tier}");
            let mut req = client.get(&url);
            if let Some(tok) = &bearer {
                req = req.bearer_auth(tok);
            }
            match req.send().await {
                Ok(resp) => handle_json_response(resp, cli.output.into(), None, &cli.profile).await,
                Err(err) => {
                    eprintln!("gateway request failed: {err}");
                    ExitCode::from(69)
                }
            }
        }
        Commands::Run {
            contract_id,
            args,
            json_payload,
            idempotency_key,
            resource_key,
        } => {
            // Discover contract primitive via /v3/surface
            let disc_url = format!("{base}/v3/surface?surface=cli&tier=all");
            let mut disc_req = client.get(&disc_url);
            if let Some(tok) = &bearer {
                disc_req = disc_req.bearer_auth(tok);
            }
            let disc_resp = match disc_req.send().await {
                Ok(r) => r,
                Err(err) => {
                    eprintln!("discovery request failed: {err}");
                    return ExitCode::from(69);
                }
            };
            if !disc_resp.status().is_success() {
                return handle_problem_response(disc_resp).await;
            }
            let envelope: DiscoveryEnvelope = match disc_resp.json().await {
                Ok(env) => env,
                Err(err) => {
                    eprintln!("invalid discovery envelope: {err}");
                    return ExitCode::from(70);
                }
            };
            let op = envelope
                .operations
                .iter()
                .find(|o| o.contract_id == contract_id);
            let is_command = op.map(|o| o.primitive == "command").unwrap_or(false);

            let mut payload = match json_payload {
                Some(raw) => match serde_json::from_str::<Value>(&raw) {
                    Ok(v) => v,
                    Err(err) => {
                        eprintln!("invalid --json payload: {err}");
                        return ExitCode::from(64);
                    }
                },
                None => Value::Object(Map::new()),
            };
            if let Some(obj) = payload.as_object_mut() {
                for kv in args {
                    let Some((k, v)) = kv.split_once('=') else {
                        eprintln!("invalid --arg '{kv}': expected key=value");
                        return ExitCode::from(64);
                    };
                    let parsed = serde_json::from_str::<Value>(v)
                        .unwrap_or_else(|_| Value::String(v.to_string()));
                    obj.insert(k.to_string(), parsed);
                }
            }

            if is_command {
                let url = format!("{base}/v3/commands/{contract_id}");
                let idem = idempotency_key.unwrap_or_else(|| Uuid::now_v7().to_string());
                let mut req = client
                    .post(&url)
                    .header(IDEMPOTENCY_KEY_HEADER, idem)
                    .json(&payload);
                if let Some(tok) = &bearer {
                    req = req.bearer_auth(tok);
                }
                match req.send().await {
                    Ok(resp) => {
                        handle_json_response(resp, cli.output.into(), Some(&cache_path), &cli.profile)
                            .await
                    }
                    Err(err) => {
                        eprintln!("command request failed: {err}");
                        ExitCode::from(69)
                    }
                }
            } else {
                let url = match resource_key {
                    Some(key) => format!("{base}/v3/resources/{contract_id}/{key}"),
                    None => format!("{base}/v3/queries/{contract_id}"),
                };
                let mut req = client.get(&url);
                if let Some(tok) = &bearer {
                    req = req.bearer_auth(tok);
                }
                if let Some(obj) = payload.as_object() {
                    let pairs: Vec<(String, String)> = obj
                        .iter()
                        .map(|(k, v)| {
                            let s = match v {
                                Value::String(s) => s.clone(),
                                other => other.to_string(),
                            };
                            (k.clone(), s)
                        })
                        .collect();
                    if !pairs.is_empty() {
                        req = req.query(&pairs);
                    }
                }
                let causal = cli.causal_token.clone().or_else(|| {
                    CausalTokenCache::load(&cache_path)
                        .ok()
                        .and_then(|c| c.get(&cli.profile))
                        .map(format_causal_token_header)
                });
                if let Some(ct) = causal {
                    req = req.header(AFTER_TOKEN_HEADER, ct);
                }
                match req.send().await {
                    Ok(resp) => {
                        handle_json_response(resp, cli.output.into(), Some(&cache_path), &cli.profile)
                            .await
                    }
                    Err(err) => {
                        eprintln!("query request failed: {err}");
                        ExitCode::from(69)
                    }
                }
            }
        }
        Commands::Mcp {
            action: McpAction::Serve { stdio: _ },
        } => {
            let stdin = BufReader::new(tokio::io::stdin());
            let mut lines = stdin.lines();
            let mut stdout = tokio::io::stdout();
            let mut session_id: Option<String> = None;

            while let Ok(Some(line)) = lines.next_line().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let body: Value = match serde_json::from_str(trimmed) {
                    Ok(v) => v,
                    Err(err) => {
                        let err_json = json!({
                            "jsonrpc": "2.0",
                            "id": null,
                            "error": { "code": -32700, "message": format!("Parse error: {err}") }
                        });
                        let _ = stdout.write_all(format!("{err_json}\n").as_bytes()).await;
                        let _ = stdout.flush().await;
                        continue;
                    }
                };
                let mut req = client.post(format!("{base}/v3/mcp")).json(&body);
                if let Some(tok) = &bearer {
                    req = req.bearer_auth(tok);
                }
                if let Some(sid) = &session_id {
                    req = req.header(MCP_SESSION_ID_HEADER, sid);
                }
                match req.send().await {
                    Ok(resp) => {
                        if let Some(new_sid) = resp
                            .headers()
                            .get(MCP_SESSION_ID_HEADER)
                            .and_then(|v| v.to_str().ok())
                        {
                            session_id = Some(new_sid.to_string());
                        }
                        let text = resp.text().await.unwrap_or_default();
                        let _ = stdout.write_all(format!("{text}\n").as_bytes()).await;
                        let _ = stdout.flush().await;
                    }
                    Err(err) => {
                        let err_json = json!({
                            "jsonrpc": "2.0",
                            "id": body.get("id").cloned().unwrap_or(Value::Null),
                            "error": { "code": -32000, "message": format!("Gateway MCP proxy error: {err}") }
                        });
                        let _ = stdout.write_all(format!("{err_json}\n").as_bytes()).await;
                        let _ = stdout.flush().await;
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Commands::Tui { smoke, title } => {
            let initial_causal_token = match &cli.causal_token {
                Some(raw) => match parse_causal_token_header(raw) {
                    Ok(tok) => Some(tok),
                    Err(err) => {
                        eprintln!("invalid --causal-token: {err}");
                        return ExitCode::from(64);
                    }
                },
                None => CausalTokenCache::load(&cache_path)
                    .ok()
                    .and_then(|c| c.get(&cli.profile)),
            };
            let mut config = pgaaf_surface_tui::TuiConfig::new(base, bearer);
            config.initial_causal_token = initial_causal_token;
            config.smoke_title = title;

            if smoke {
                match pgaaf_surface_tui::run_smoke(config).await {
                    Ok(report) => {
                        let newest_token = report
                            .observed_token
                            .as_deref()
                            .or(report.commit_token.as_deref())
                            .and_then(|raw| parse_causal_token_header(raw).ok());
                        if let Some(tok) = newest_token {
                            let mut cache = CausalTokenCache::load(&cache_path).unwrap_or_default();
                            cache.update(&cli.profile, tok);
                            let _ = cache.save(&cache_path);
                        }
                        ExitCode::SUCCESS
                    }
                    Err(err) => {
                        eprintln!("tui smoke failed: {err}");
                        ExitCode::from(70)
                    }
                }
            } else {
                match pgaaf_surface_tui::run_interactive(config).await {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(err) => {
                        eprintln!("tui error: {err}");
                        ExitCode::from(70)
                    }
                }
            }
        }
    }
}

async fn handle_json_response(
    resp: reqwest::Response,
    format: OutputFormat,
    cache_path: Option<&PathBuf>,
    profile: &str,
) -> ExitCode {
    if !resp.status().is_success() {
        return handle_problem_response(resp).await;
    }
    if let (Some(path), Some(raw_ct)) = (
        cache_path,
        resp.headers()
            .get(COMMIT_TOKEN_HEADER)
            .or_else(|| resp.headers().get(OBSERVED_TOKEN_HEADER))
            .and_then(|v| v.to_str().ok()),
    ) && let Ok(tok) = parse_causal_token_header(raw_ct)
    {
        let mut cache = CausalTokenCache::load(path).unwrap_or_default();
        cache.update(profile, tok);
        let _ = cache.save(path);
    }
    match resp.json::<Value>().await {
        Ok(val) => {
            println!("{}", render_output(&val, format));
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("failed to decode response JSON: {err}");
            ExitCode::from(70)
        }
    }
}

async fn handle_problem_response(resp: reqwest::Response) -> ExitCode {
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    if let Ok(problem) = serde_json::from_str::<ProblemDetails>(&text) {
        eprintln!("{}", serde_json::to_string_pretty(&problem).unwrap_or(text));
        let code = exit_code_for_error(&problem).clamp(1, 255) as u8;
        return ExitCode::from(code);
    }
    eprintln!("HTTP {status}: {text}");
    ExitCode::from(70)
}
