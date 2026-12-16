#![forbid(unsafe_code)]

mod oauth;

use clap::{CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};
use oauth::{
    KeyringTokenStore, OAuthEndpoints, discover_oauth_endpoints, run_client_credentials_login,
    run_device_login, run_pkce_login, run_refresh_token_grant,
};
use pgaaf_foundation::{
    AFTER_TOKEN_HEADER, COMMIT_TOKEN_HEADER, DiscoveryEnvelope, IDEMPOTENCY_KEY_HEADER,
    MCP_SESSION_ID_HEADER, OBSERVED_TOKEN_HEADER, ProblemDetails, format_causal_token_header,
    parse_causal_token_header,
};
use pgaaf_surface_cli::{
    CausalTokenCache, CliConfig, DynamicInvocation, MemoryTokenStore, OutputFormat,
    STATIC_RESERVED_SUBCOMMANDS, StoredCredentials, TokenStore, augment_with_dynamic_subcommands,
    coerce_arg_value, exit_code_for_error, extract_dynamic_invocation, render_output,
    resolve_bearer_token,
};
use pgaaf_surface_rex::{Osc7501Frame, RexSecretHygiene, emit_lua};
use serde_json::{Map, Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use uuid::Uuid;

#[derive(Parser)]
#[command(name = "pgaaf", version = "3.0", about = "PGaAF v3 Zero-Driver Surface CLI")]
struct Cli {
    /// Gateway base URL (e.g. http://127.0.0.1:8080)
    #[arg(long, env = "PGAAF_GATEWAY_URL", global = true)]
    gateway: Option<String>,

    /// Profile name for auth, config, and causal token cache
    #[arg(long, global = true)]
    profile: Option<String>,

    /// Directory where config.json, surface.json, and causal.json are persisted
    #[arg(long, env = "PGAAF_STATE_DIR", global = true)]
    state_dir: Option<PathBuf>,

    /// Disable OS keychain and use in-memory TokenStore (for headless CI)
    #[arg(long, global = true)]
    no_keyring: bool,

    /// Explicit causal token override (<tli>:<HEX>/<HEX>)
    #[arg(long, alias = "after-token", global = true)]
    causal_token: Option<String>,

    /// Disable automatic X-Pg-After-Token causal propagation on reads
    #[arg(long, global = true)]
    no_causal: bool,

    /// Output format
    #[arg(long, alias = "format", global = true, value_enum, default_value_t = CliFormat::Json)]
    output: CliFormat,

    /// Emit Rex OSC 7501 status frames to stderr (also enabled when REX_TERM is set)
    #[arg(long, global = true)]
    rex_osc: bool,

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

#[derive(Clone, Copy, ValueEnum)]
enum AuthFlow {
    Pkce,
    Device,
    ClientCredentials,
}

#[derive(Subcommand)]
enum Commands {
    /// OAuth 2.1 login, logout, and credential status (OS keyring or --no-keyring)
    Auth {
        #[command(subcommand)]
        action: AuthAction,
    },
    /// Manage non-secret CLI profiles in <state_dir>/config.json
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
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
        /// Initial application schema to open (e.g. desk, atelier)
        #[arg(long)]
        schema: Option<String>,
    },
    /// Rex terminal host integration (init.lua emission and OSC 7501/7577)
    Rex {
        #[command(subcommand)]
        action: RexAction,
    },
}

#[derive(Subcommand)]
enum RexAction {
    /// Emit deterministic Rex init.lua from gateway /v3/surface?surface=rex&tier=all or --surface-json fixture
    EmitLua {
        /// Optional local DiscoveryEnvelope JSON fixture path (skips gateway HTTP call)
        #[arg(long)]
        surface_json: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum SurfaceAction {
    Inspect {
        #[arg(long, default_value = "all")]
        tier: String,
    },
    /// Refresh the local cached CLI discovery envelope under state_dir/surface.json
    Refresh {
        #[arg(long, default_value = "all")]
        tier: String,
    },
}

#[derive(Subcommand)]
enum AuthAction {
    /// Authenticate with an OAuth 2.1 IdP (PKCE S256 loopback, Device Code RFC 8628, or Client Credentials)
    Login {
        #[arg(long, value_enum, default_value_t = AuthFlow::Pkce)]
        flow: AuthFlow,
        #[arg(long)]
        client_id: Option<String>,
        #[arg(long, env = "PGAAF_OAUTH_CLIENT_SECRET")]
        client_secret: Option<String>,
        #[arg(long)]
        issuer: Option<String>,
        #[arg(long)]
        auth_url: Option<String>,
        #[arg(long)]
        token_url: Option<String>,
        #[arg(long)]
        device_auth_url: Option<String>,
        #[arg(long)]
        scope: Option<String>,
    },
    /// Remove stored credentials for the active profile from the TokenStore
    Logout,
    /// Show non-secret authentication status for the active profile
    Status,
}

#[derive(Subcommand)]
enum ConfigAction {
    /// Set a non-secret configuration key on the selected profile
    Set {
        key: String,
        value: String,
    },
    /// Get a configuration key from the selected profile
    Get {
        key: String,
    },
    /// List all configured profiles and active profile
    List,
    /// Switch the default active profile
    Use {
        profile: String,
    },
}

#[derive(Subcommand)]
enum McpAction {
    Serve {
        #[arg(long, default_value_t = true)]
        stdio: bool,
    },
}

struct GlobalOpts {
    gateway: Option<String>,
    profile: Option<String>,
    state_dir: Option<PathBuf>,
    no_keyring: bool,
    causal_token: Option<String>,
    no_causal: bool,
    output: CliFormat,
    rex_osc: bool,
}

enum DispatchTarget {
    Static(Commands),
    Dynamic(DynamicInvocation),
}

fn prescan_state_dir(args: &[String]) -> PathBuf {
    let mut iter = args.iter().skip(1);
    while let Some(arg) = iter.next() {
        if arg == "--state-dir"
            && let Some(val) = iter.next()
        {
            return PathBuf::from(val);
        }
        if let Some(val) = arg.strip_prefix("--state-dir=") {
            return PathBuf::from(val);
        }
    }
    if let Ok(env_dir) = std::env::var("PGAAF_STATE_DIR")
        && !env_dir.trim().is_empty()
    {
        return PathBuf::from(env_dir);
    }
    PathBuf::from(".pgaaf-state")
}

fn load_cached_surface(state_dir: &Path) -> Option<DiscoveryEnvelope> {
    let raw = std::fs::read_to_string(state_dir.join("surface.json")).ok()?;
    serde_json::from_str::<DiscoveryEnvelope>(&raw).ok()
}

fn parse_cli_with_surface(
    args: &[String],
    cached_surface: Option<&DiscoveryEnvelope>,
) -> Result<(GlobalOpts, DispatchTarget), clap::Error> {
    let mut cmd = Cli::command();
    if let Some(env) = cached_surface {
        cmd = augment_with_dynamic_subcommands(cmd, env, STATIC_RESERVED_SUBCOMMANDS);
    }
    let matches = cmd.try_get_matches_from(args)?;
    if let Some(env) = cached_surface
        && let Some(dyn_inv) = extract_dynamic_invocation(&matches, env)
    {
        let globals = GlobalOpts {
            gateway: matches.get_one::<String>("gateway").cloned(),
            profile: matches.get_one::<String>("profile").cloned(),
            state_dir: matches.get_one::<PathBuf>("state_dir").cloned(),
            no_keyring: matches.get_flag("no_keyring"),
            causal_token: matches.get_one::<String>("causal_token").cloned(),
            no_causal: matches.get_flag("no_causal"),
            output: matches
                .get_one::<CliFormat>("output")
                .copied()
                .unwrap_or(CliFormat::Json),
            rex_osc: matches.get_flag("rex_osc"),
        };
        return Ok((globals, DispatchTarget::Dynamic(dyn_inv)));
    }
    let cli = Cli::from_arg_matches(&matches)?;
    let globals = GlobalOpts {
        gateway: cli.gateway,
        profile: cli.profile,
        state_dir: cli.state_dir,
        no_keyring: cli.no_keyring,
        causal_token: cli.causal_token,
        no_causal: cli.no_causal,
        output: cli.output,
        rex_osc: cli.rex_osc,
    };
    Ok((globals, DispatchTarget::Static(cli.command)))
}

fn main() -> ExitCode {
    // 0519 q3: capture secrets into Zeroizing buffers and scrub process env strictly
    // single-threaded BEFORE constructing the multi-threaded Tokio runtime.
    let hygiene = RexSecretHygiene::capture_and_scrub();
    let raw_args: Vec<String> = std::env::args().collect();
    let pre_state_dir = prescan_state_dir(&raw_args);
    let cached_surface = load_cached_surface(&pre_state_dir);

    let (globals, target) = match parse_cli_with_surface(&raw_args, cached_surface.as_ref()) {
        Ok(parsed) => parsed,
        Err(err) => {
            let code = err.exit_code();
            let _ = err.print();
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
    };

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("failed to build tokio runtime: {err}");
            return ExitCode::from(70);
        }
    };
    rt.block_on(async_main(globals, target, hygiene))
}

fn rex_osc_enabled(flag: bool) -> bool {
    flag || std::env::var_os("REX_TERM").is_some_and(|v| !v.is_empty())
}

fn emit_rex_osc(enabled: bool, frame: &Osc7501Frame) {
    if enabled && let Ok(seq) = frame.encode() {
        use std::io::Write;
        let _ = write!(std::io::stderr(), "{seq}");
        let _ = std::io::stderr().flush();
    }
}

fn load_input_json(source: Option<&str>) -> Result<Option<String>, String> {
    let Some(src) = source else {
        return Ok(None);
    };
    if src == "-" {
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| format!("failed to read JSON payload from stdin: {e}"))?;
        Ok(Some(buf))
    } else {
        let raw = std::fs::read_to_string(src)
            .map_err(|e| format!("failed to read --input file '{src}': {e}"))?;
        Ok(Some(raw))
    }
}

async fn async_main(
    globals: GlobalOpts,
    target: DispatchTarget,
    hygiene: RexSecretHygiene,
) -> ExitCode {
    let _tui_surface = pgaaf_surface_tui::surface_id();
    let _rex_surface = pgaaf_surface_rex::surface_id();

    let state_dir = globals
        .state_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(".pgaaf-state"));
    let config_path = state_dir.join("config.json");
    let mut cli_config = match CliConfig::load(&config_path) {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(65);
        }
    };
    let profile = globals
        .profile
        .clone()
        .unwrap_or_else(|| cli_config.active_profile.clone());
    let profile_cfg = cli_config.profile(&profile);
    let gateway_url = globals
        .gateway
        .clone()
        .or_else(|| profile_cfg.gateway_url.clone())
        .unwrap_or_else(|| "http://127.0.0.1:8080".to_string());

    let store: Box<dyn TokenStore> = if globals.no_keyring {
        Box::new(MemoryTokenStore::new())
    } else {
        Box::new(KeyringTokenStore::new())
    };
    let client = reqwest::Client::new();
    let base = gateway_url.trim_end_matches('/');

    let bearer = if let Some(tok) = hygiene.oauth_bearer() {
        Some(tok.to_string())
    } else {
        match store.get(&profile) {
            Ok(Some(raw)) => {
                let creds = StoredCredentials::decode(&raw);
                let now_secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let is_expiring = creds
                    .expires_at_epoch_secs
                    .is_some_and(|exp| exp <= now_secs.saturating_add(30));
                if is_expiring
                    && let Some(ref rt) = creds.refresh_token
                    && let Ok(ep) = discover_oauth_endpoints(
                        &client,
                        base,
                        &profile_cfg,
                        OAuthEndpoints {
                            token_endpoint: creds.token_endpoint.clone(),
                            ..OAuthEndpoints::default()
                        },
                    )
                    .await
                    && let Ok(refreshed) = run_refresh_token_grant(
                        &client,
                        &ep,
                        creds
                            .client_id
                            .as_deref()
                            .or(profile_cfg.client_id.as_deref())
                            .unwrap_or("pgaaf-cli"),
                        rt,
                    )
                    .await
                {
                    if let Ok(encoded) = refreshed.encode() {
                        let _ = store.set(&profile, &encoded);
                    }
                    Some(refreshed.access_token)
                } else {
                    Some(creds.access_token)
                }
            }
            Ok(None) => resolve_bearer_token(store.as_ref(), &profile).ok().flatten(),
            Err(err) => {
                // Headless fallback: if OS keyring is unavailable and we aren't running `auth`, keep going unauthenticated.
                if matches!(target, DispatchTarget::Static(Commands::Auth { .. })) {
                    eprintln!("auth resolution error: {err}");
                    return ExitCode::from(77);
                }
                None
            }
        }
    };
    let rex_osc = rex_osc_enabled(globals.rex_osc);

    let cache_path = state_dir.join("causal.json");
    let surface_cache_path = state_dir.join("surface.json");

    match target {
        DispatchTarget::Dynamic(dyn_inv) => {
            let json_payload = match load_input_json(dyn_inv.input_source.as_deref()) {
                Ok(p) => p,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(64);
                }
            };
            emit_rex_osc(rex_osc, &Osc7501Frame::working(&dyn_inv.contract_id));
            let (mut code, mut err_code) = run_contract(
                &client,
                base,
                bearer.as_deref(),
                globals.output.into(),
                &profile,
                globals.causal_token.as_deref(),
                globals.no_causal,
                &cache_path,
                &dyn_inv.contract_id,
                dyn_inv.args.clone(),
                json_payload.clone(),
                dyn_inv.idempotency_key.clone(),
                dyn_inv.resource_key.clone(),
            )
            .await;

            // Auto-refresh surface.json once on 404 (RFC 9457 not_found or HTTP_404) or P0004 stale-epoch mismatch (0511 §4.5, 0521 q2)
            let stale_cache = code != ExitCode::SUCCESS
                && err_code.as_deref().is_some_and(|c| {
                    c == "HTTP_404"
                        || c.contains("not_found")
                        || c.contains("not-found")
                        || c.contains("policy")
                        || c.contains("P0004")
                });
            if stale_cache
                && refresh_surface_cache(&client, base, bearer.as_deref(), "all", &surface_cache_path)
                    .await
                    .is_ok()
            {
                (code, err_code) = run_contract(
                    &client,
                    base,
                    bearer.as_deref(),
                    globals.output.into(),
                    &profile,
                    globals.causal_token.as_deref(),
                    globals.no_causal,
                    &cache_path,
                    &dyn_inv.contract_id,
                    dyn_inv.args,
                    json_payload,
                    dyn_inv.idempotency_key,
                    dyn_inv.resource_key,
                )
                .await;
            }

            if code == ExitCode::SUCCESS {
                emit_rex_osc(rex_osc, &Osc7501Frame::done());
            } else {
                emit_rex_osc(
                    rex_osc,
                    &Osc7501Frame::error(err_code.as_deref().unwrap_or("COMMAND_FAILED")),
                );
            }
            code
        }
        DispatchTarget::Static(Commands::Auth { action }) => match action {
            AuthAction::Login {
                flow,
                client_id,
                client_secret,
                issuer,
                auth_url,
                token_url,
                device_auth_url,
                scope,
            } => {
                let effective_client_id = client_id
                    .or_else(|| profile_cfg.client_id.clone())
                    .unwrap_or_else(|| "pgaaf-cli".to_string());
                let effective_scope = scope.or_else(|| profile_cfg.scope.clone());
                let overrides = OAuthEndpoints {
                    issuer,
                    authorization_endpoint: auth_url,
                    token_endpoint: token_url,
                    device_authorization_endpoint: device_auth_url,
                };
                let endpoints =
                    match discover_oauth_endpoints(&client, base, &profile_cfg, overrides).await {
                        Ok(ep) => ep,
                        Err(err) => {
                            eprintln!("oauth discovery failed: {err}");
                            return ExitCode::from(69);
                        }
                    };
                let creds_res = match flow {
                    AuthFlow::Pkce => {
                        run_pkce_login(
                            &client,
                            &endpoints,
                            &effective_client_id,
                            effective_scope.as_deref(),
                            |url| {
                                eprintln!("Open this URL to sign in:\n  {url}");
                            },
                        )
                        .await
                    }
                    AuthFlow::Device => {
                        run_device_login(
                            &client,
                            &endpoints,
                            &effective_client_id,
                            effective_scope.as_deref(),
                            None,
                            |uri, user_code| {
                                eprintln!(
                                    "Visit {uri} and enter user code: {user_code}"
                                );
                            },
                        )
                        .await
                    }
                    AuthFlow::ClientCredentials => {
                        let Some(secret) = client_secret else {
                            eprintln!("--client-secret or PGAAF_OAUTH_CLIENT_SECRET is required for client-credentials flow");
                            return ExitCode::from(64);
                        };
                        run_client_credentials_login(
                            &client,
                            &endpoints,
                            &effective_client_id,
                            &secret,
                            effective_scope.as_deref(),
                        )
                        .await
                    }
                };
                match creds_res {
                    Ok(creds) => {
                        let encoded = match creds.encode() {
                            Ok(s) => s,
                            Err(err) => {
                                eprintln!("{err}");
                                return ExitCode::from(70);
                            }
                        };
                        if let Err(err) = store.set(&profile, &encoded) {
                            eprintln!("failed to store credentials: {err}");
                            return ExitCode::from(73);
                        }
                        let summary = json!({
                            "authenticated": true,
                            "profile": profile,
                            "token_type": creds.token_type,
                            "has_refresh_token": creds.refresh_token.is_some(),
                            "expires_at_epoch_secs": creds.expires_at_epoch_secs,
                            "store": if globals.no_keyring { "memory" } else { "keyring" }
                        });
                        println!("{}", render_output(&summary, globals.output.into()));
                        ExitCode::SUCCESS
                    }
                    Err(err) => {
                        eprintln!("oauth login failed: {err}");
                        ExitCode::from(77)
                    }
                }
            }
            AuthAction::Logout => match store.delete(&profile) {
                Ok(()) => {
                    let summary = json!({ "authenticated": false, "profile": profile });
                    println!("{}", render_output(&summary, globals.output.into()));
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("failed to remove credentials: {err}");
                    ExitCode::from(73)
                }
            },
            AuthAction::Status => {
                let stored = store
                    .get(&profile)
                    .ok()
                    .flatten()
                    .map(|raw| StoredCredentials::decode(&raw));
                let summary = json!({
                    "profile": profile,
                    "gateway": base,
                    "authenticated": bearer.is_some(),
                    "source": if hygiene.oauth_bearer().is_some() {
                        "env"
                    } else if stored.is_some() {
                        if globals.no_keyring { "memory" } else { "keyring" }
                    } else {
                        "none"
                    },
                    "has_refresh_token": stored.as_ref().and_then(|c| c.refresh_token.as_ref()).is_some(),
                    "expires_at_epoch_secs": stored.and_then(|c| c.expires_at_epoch_secs),
                });
                println!("{}", render_output(&summary, globals.output.into()));
                ExitCode::SUCCESS
            }
        },
        DispatchTarget::Static(Commands::Config { action }) => match action {
            ConfigAction::Set { key, value } => {
                if let Err(err) = cli_config.set_field(&profile, &key, value.clone()) {
                    eprintln!("{err}");
                    return ExitCode::from(64);
                }
                if let Err(err) = cli_config.save(&config_path) {
                    eprintln!("{err}");
                    return ExitCode::from(73);
                }
                println!(
                    "{}",
                    render_output(
                        &json!({ "profile": profile, "key": key, "value": value }),
                        globals.output.into()
                    )
                );
                ExitCode::SUCCESS
            }
            ConfigAction::Get { key } => match cli_config.get_field(&profile, &key) {
                Ok(val) => {
                    println!(
                        "{}",
                        render_output(
                            &json!({ "profile": profile, "key": key, "value": val }),
                            globals.output.into()
                        )
                    );
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::from(64)
                }
            },
            ConfigAction::List => {
                let val = serde_json::to_value(&cli_config).unwrap_or(Value::Null);
                println!("{}", render_output(&val, globals.output.into()));
                ExitCode::SUCCESS
            }
            ConfigAction::Use { profile: next } => {
                cli_config.active_profile = next.clone();
                cli_config.profiles.entry(next.clone()).or_default();
                if let Err(err) = cli_config.save(&config_path) {
                    eprintln!("{err}");
                    return ExitCode::from(73);
                }
                println!(
                    "{}",
                    render_output(&json!({ "active_profile": next }), globals.output.into())
                );
                ExitCode::SUCCESS
            }
        },
        DispatchTarget::Static(Commands::Surface {
            action: SurfaceAction::Inspect { tier },
        }) => {
            let url = format!("{base}/v3/surface?surface=cli&tier={tier}");
            let mut req = client.get(&url);
            if let Some(tok) = &bearer {
                req = req.bearer_auth(tok);
            }
            match req.send().await {
                Ok(resp) => handle_json_response(resp, globals.output.into(), None, &profile).await,
                Err(err) => {
                    eprintln!("gateway request failed: {err}");
                    ExitCode::from(69)
                }
            }
        }
        DispatchTarget::Static(Commands::Surface {
            action: SurfaceAction::Refresh { tier },
        }) => match refresh_surface_cache(
            &client,
            base,
            bearer.as_deref(),
            &tier,
            &surface_cache_path,
        )
        .await
        {
            Ok(val) => {
                println!("{}", render_output(&val, globals.output.into()));
                ExitCode::SUCCESS
            }
            Err((code, msg)) => {
                if !msg.is_empty() {
                    eprintln!("{msg}");
                }
                code
            }
        },
        DispatchTarget::Static(Commands::Run {
            contract_id,
            args,
            json_payload,
            idempotency_key,
            resource_key,
        }) => {
            emit_rex_osc(rex_osc, &Osc7501Frame::working(&contract_id));
            let (code, err_code) = run_contract(
                &client,
                base,
                bearer.as_deref(),
                globals.output.into(),
                &profile,
                globals.causal_token.as_deref(),
                globals.no_causal,
                &cache_path,
                &contract_id,
                args,
                json_payload,
                idempotency_key,
                resource_key,
            )
            .await;
            if code == ExitCode::SUCCESS {
                emit_rex_osc(rex_osc, &Osc7501Frame::done());
            } else {
                emit_rex_osc(
                    rex_osc,
                    &Osc7501Frame::error(err_code.as_deref().unwrap_or("COMMAND_FAILED")),
                );
            }
            code
        }
        DispatchTarget::Static(Commands::Mcp {
            action: McpAction::Serve { stdio: _ },
        }) => {
            let stdin = BufReader::new(tokio::io::stdin());
            let mut lines = stdin.lines();
            let stdout = std::sync::Arc::new(tokio::sync::Mutex::new(tokio::io::stdout()));
            let session_id = std::sync::Arc::new(tokio::sync::RwLock::new(None::<String>));
            let mut in_flight = tokio::task::JoinSet::new();

            while let Ok(Some(line)) = lines.next_line().await {
                let trimmed = line.trim().to_string();
                if trimmed.is_empty() {
                    continue;
                }
                let client = client.clone();
                let url = format!("{base}/v3/mcp");
                let bearer = bearer.clone();
                let stdout = std::sync::Arc::clone(&stdout);
                let session_id = std::sync::Arc::clone(&session_id);

                // Dispatch each JSON-RPC request concurrently so `tasks/cancel` never stalls behind `tasks/result`.
                in_flight.spawn(async move {
                    let body: Value = match serde_json::from_str(&trimmed) {
                        Ok(v) => v,
                        Err(err) => {
                            let err_json = json!({
                                "jsonrpc": "2.0",
                                "id": null,
                                "error": { "code": -32700, "message": format!("Parse error: {err}") }
                            });
                            let mut out = stdout.lock().await;
                            let _ = out.write_all(format!("{err_json}\n").as_bytes()).await;
                            let _ = out.flush().await;
                            return;
                        }
                    };
                    let mut req = client.post(&url).json(&body);
                    if let Some(tok) = &bearer {
                        req = req.bearer_auth(tok);
                    }
                    if let Some(sid) = session_id.read().await.as_deref() {
                        req = req.header(MCP_SESSION_ID_HEADER, sid);
                    }
                    match req.send().await {
                        Ok(resp) => {
                            if let Some(new_sid) = resp
                                .headers()
                                .get(MCP_SESSION_ID_HEADER)
                                .and_then(|v| v.to_str().ok())
                            {
                                *session_id.write().await = Some(new_sid.to_string());
                            }
                            let text = resp.text().await.unwrap_or_default();
                            let mut out = stdout.lock().await;
                            let _ = out.write_all(format!("{text}\n").as_bytes()).await;
                            let _ = out.flush().await;
                        }
                        Err(err) => {
                            let err_json = json!({
                                "jsonrpc": "2.0",
                                "id": body.get("id").cloned().unwrap_or(Value::Null),
                                "error": { "code": -32000, "message": format!("Gateway MCP proxy error: {err}") }
                            });
                            let mut out = stdout.lock().await;
                            let _ = out.write_all(format!("{err_json}\n").as_bytes()).await;
                            let _ = out.flush().await;
                        }
                    }
                });
            }
            while in_flight.join_next().await.is_some() {}
            ExitCode::SUCCESS
        }
        DispatchTarget::Static(Commands::Tui {
            smoke,
            title,
            schema,
        }) => {
            let initial_causal_token = match &globals.causal_token {
                Some(raw) => match parse_causal_token_header(raw) {
                    Ok(tok) => Some(tok),
                    Err(err) => {
                        eprintln!("invalid --causal-token: {err}");
                        return ExitCode::from(64);
                    }
                },
                None => CausalTokenCache::load(&cache_path)
                    .ok()
                    .and_then(|c| c.get(&profile)),
            };
            let mut config = pgaaf_surface_tui::TuiConfig::new(base, bearer);
            config.initial_causal_token = initial_causal_token;
            config.smoke_title = title;
            config.schema = schema;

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
                            cache.update(&profile, tok);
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
        DispatchTarget::Static(Commands::Rex {
            action: RexAction::EmitLua { surface_json },
        }) => {
            let envelope: DiscoveryEnvelope = match surface_json {
                Some(path) => {
                    let raw = match std::fs::read_to_string(&path) {
                        Ok(s) => s,
                        Err(err) => {
                            eprintln!("failed to read {}: {err}", path.display());
                            return ExitCode::from(66);
                        }
                    };
                    match serde_json::from_str(&raw) {
                        Ok(env) => env,
                        Err(err) => {
                            eprintln!("invalid discovery envelope JSON {}: {err}", path.display());
                            return ExitCode::from(65);
                        }
                    }
                }
                None => {
                    let url = format!("{base}/v3/surface?surface=rex&tier=all");
                    let mut req = client.get(&url);
                    if let Some(tok) = &bearer {
                        req = req.bearer_auth(tok);
                    }
                    let resp = match req.send().await {
                        Ok(r) => r,
                        Err(err) => {
                            eprintln!("rex discovery request failed: {err}");
                            return ExitCode::from(69);
                        }
                    };
                    if !resp.status().is_success() {
                        return handle_problem_response(resp).await.0;
                    }
                    match resp.json().await {
                        Ok(env) => env,
                        Err(err) => {
                            eprintln!("invalid rex discovery envelope: {err}");
                            return ExitCode::from(70);
                        }
                    }
                }
            };

            match emit_lua(&envelope) {
                Ok(lua) => {
                    print!("{lua}");
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("rex emit-lua failed: {err}");
                    ExitCode::from(70)
                }
            }
        }
    }
}

async fn refresh_surface_cache(
    client: &reqwest::Client,
    base: &str,
    bearer: Option<&str>,
    tier: &str,
    surface_cache_path: &Path,
) -> Result<Value, (ExitCode, String)> {
    let url = format!("{base}/v3/surface?surface=cli&tier={tier}");
    let mut req = client.get(&url);
    if let Some(tok) = bearer {
        req = req.bearer_auth(tok);
    }
    let resp = req
        .send()
        .await
        .map_err(|err| (ExitCode::from(69), format!("gateway request failed: {err}")))?;
    if !resp.status().is_success() {
        let (code, _) = handle_problem_response(resp).await;
        return Err((code, String::new()));
    }
    let text = resp.text().await.unwrap_or_default();
    let val: Value = serde_json::from_str(&text)
        .map_err(|err| (ExitCode::from(70), format!("invalid discovery envelope: {err}")))?;
    if let Some(parent) = surface_cache_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(surface_cache_path, &text).map_err(|err| {
        (
            ExitCode::from(73),
            format!("failed to write {}: {err}", surface_cache_path.display()),
        )
    })?;
    Ok(val)
}

#[allow(clippy::too_many_arguments)]
async fn run_contract(
    client: &reqwest::Client,
    base: &str,
    bearer: Option<&str>,
    output_format: OutputFormat,
    profile: &str,
    causal_token_override: Option<&str>,
    no_causal: bool,
    cache_path: &PathBuf,
    contract_id: &str,
    args: Vec<String>,
    json_payload: Option<String>,
    idempotency_key: Option<String>,
    resource_key: Option<String>,
) -> (ExitCode, Option<String>) {
    // Discover contract primitive via /v3/surface
    let disc_url = format!("{base}/v3/surface?surface=cli&tier=all");
    let mut disc_req = client.get(&disc_url);
    if let Some(tok) = bearer {
        disc_req = disc_req.bearer_auth(tok);
    }
    let disc_resp = match disc_req.send().await {
        Ok(r) => r,
        Err(err) => {
            eprintln!("discovery request failed: {err}");
            return (ExitCode::from(69), Some("DISCOVERY_REQUEST_FAILED".to_string()));
        }
    };
    if !disc_resp.status().is_success() {
        return handle_problem_response(disc_resp).await;
    }
    let envelope: DiscoveryEnvelope = match disc_resp.json().await {
        Ok(env) => env,
        Err(err) => {
            eprintln!("invalid discovery envelope: {err}");
            return (ExitCode::from(70), Some("INVALID_DISCOVERY_ENVELOPE".to_string()));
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
                return (ExitCode::from(64), Some("INVALID_JSON_PAYLOAD".to_string()));
            }
        },
        None => Value::Object(Map::new()),
    };
    if let Some(obj) = payload.as_object_mut() {
        for kv in args {
            let Some((k, v)) = kv.split_once('=') else {
                eprintln!("invalid --arg '{kv}': expected key=value");
                return (ExitCode::from(64), Some("INVALID_ARGUMENT".to_string()));
            };
            let parsed = coerce_arg_value(op, k, v);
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
        if let Some(tok) = bearer {
            req = req.bearer_auth(tok);
        }
        match req.send().await {
            Ok(resp) => {
                handle_json_response_with_code(resp, output_format, Some(cache_path), profile).await
            }
            Err(err) => {
                eprintln!("command request failed: {err}");
                (ExitCode::from(69), Some("COMMAND_REQUEST_FAILED".to_string()))
            }
        }
    } else {
        let url = match resource_key {
            Some(key) => format!("{base}/v3/resources/{contract_id}/{key}"),
            None => format!("{base}/v3/queries/{contract_id}"),
        };
        let mut req = client.get(&url);
        if let Some(tok) = bearer {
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
        let causal = if no_causal {
            None
        } else {
            causal_token_override.map(str::to_owned).or_else(|| {
                CausalTokenCache::load(cache_path)
                    .ok()
                    .and_then(|c| c.get(profile))
                    .map(format_causal_token_header)
            })
        };
        if let Some(ct) = causal {
            req = req.header(AFTER_TOKEN_HEADER, ct);
        }
        match req.send().await {
            Ok(resp) => {
                handle_json_response_with_code(resp, output_format, Some(cache_path), profile).await
            }
            Err(err) => {
                eprintln!("query request failed: {err}");
                (ExitCode::from(69), Some("QUERY_REQUEST_FAILED".to_string()))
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
    handle_json_response_with_code(resp, format, cache_path, profile)
        .await
        .0
}

async fn handle_json_response_with_code(
    resp: reqwest::Response,
    format: OutputFormat,
    cache_path: Option<&PathBuf>,
    profile: &str,
) -> (ExitCode, Option<String>) {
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
            (ExitCode::SUCCESS, None)
        }
        Err(err) => {
            eprintln!("failed to decode response JSON: {err}");
            (ExitCode::from(70), Some("DECODE_ERROR".to_string()))
        }
    }
}

async fn handle_problem_response(resp: reqwest::Response) -> (ExitCode, Option<String>) {
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    if let Ok(problem) = serde_json::from_str::<ProblemDetails>(&text) {
        let error_code = problem.r#type.clone();
        eprintln!("{}", serde_json::to_string_pretty(&problem).unwrap_or(text));
        let code = exit_code_for_error(&problem).clamp(1, 255) as u8;
        return (ExitCode::from(code), Some(error_code));
    }
    eprintln!("HTTP {status}: {text}");
    (ExitCode::from(70), Some(format!("HTTP_{status}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_rex_emit_lua_and_run_format_rex_osc() {
        let parsed = Cli::try_parse_from([
            "pgaaf",
            "rex",
            "emit-lua",
            "--surface-json",
            "fixture.json",
        ])
        .expect("parse rex emit-lua");
        assert!(matches!(
            parsed.command,
            Commands::Rex {
                action: RexAction::EmitLua {
                    surface_json: Some(_)
                }
            }
        ));

        let run_parsed = Cli::try_parse_from([
            "pgaaf",
            "run",
            "desk.create_work_item",
            "--format",
            "json",
            "--rex-osc",
        ])
        .expect("parse run with --format and --rex-osc");
        assert!(run_parsed.rex_osc);
        assert!(matches!(run_parsed.command, Commands::Run { .. }));
    }

    #[test]
    fn dynamic_cli_parses_nested_schema_proc_input_stdin_and_auth_config() {
        let env = DiscoveryEnvelope {
            schema_version: "3.0".into(),
            surface: "cli".into(),
            policy_epoch: 1,
            operations: vec![pgaaf_foundation::DiscoveredOperation {
                contract_id: "desk.create_work_item".into(),
                schema: "desk".into(),
                proc: "create_work_item".into(),
                primitive: "command".into(),
                summary: "Create a work item".into(),
                args: "p_idempotency_key text, p_title text, p_priority smallint".into(),
                returns: "jsonb".into(),
                idempotent: true,
                read_only: false,
                is_resource: false,
                resource_key_columns: vec![],
                is_task: true,
                mcp_tier: "core".into(),
            }],
            error_catalog: vec![],
        };

        let argv: Vec<String> = [
            "pgaaf",
            "--no-keyring",
            "--profile",
            "staging",
            "desk",
            "create-work-item",
            "--title",
            "Ship Post-M5",
            "--input",
            "-",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let (globals, target) =
            parse_cli_with_surface(&argv, Some(&env)).expect("parse dynamic nested subcommand");
        assert!(globals.no_keyring);
        assert_eq!(globals.profile.as_deref(), Some("staging"));
        match target {
            DispatchTarget::Dynamic(inv) => {
                assert_eq!(inv.contract_id, "desk.create_work_item");
                assert_eq!(inv.input_source.as_deref(), Some("-"));
                assert_eq!(inv.args, vec!["title=Ship Post-M5"]);
            }
            DispatchTarget::Static(_) => panic!("expected Dynamic dispatch"),
        }

        // Static auth and config subcommands continue to parse cleanly alongside dynamic schemas
        let auth_argv: Vec<String> = [
            "pgaaf",
            "auth",
            "login",
            "--flow",
            "device",
            "--client-id",
            "cli-app",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let (_, auth_target) =
            parse_cli_with_surface(&auth_argv, Some(&env)).expect("parse auth login");
        assert!(matches!(
            auth_target,
            DispatchTarget::Static(Commands::Auth {
                action: AuthAction::Login {
                    flow: AuthFlow::Device,
                    ..
                }
            })
        ));

        let cfg_argv: Vec<String> = ["pgaaf", "config", "set", "gateway_url", "https://gw.test"]
            .into_iter()
            .map(String::from)
            .collect();
        let (_, cfg_target) =
            parse_cli_with_surface(&cfg_argv, Some(&env)).expect("parse config set");
        assert!(matches!(
            cfg_target,
            DispatchTarget::Static(Commands::Config {
                action: ConfigAction::Set { .. }
            })
        ));
    }

    #[test]
    fn cli_parses_tui_schema_flag() {
        let parsed = Cli::try_parse_from(["pgaaf", "tui", "--schema", "atelier", "--smoke"])
            .expect("parse tui --schema --smoke");
        assert!(matches!(
            parsed.command,
            Commands::Tui {
                smoke: true,
                title: None,
                schema: Some(ref s),
            } if s == "atelier"
        ));
    }
}
