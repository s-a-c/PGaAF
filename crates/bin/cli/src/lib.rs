#![forbid(unsafe_code)]

mod contract;
mod init;
mod oauth;
mod rex_live;

use clap::{CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};
use contract::{handle_json_response, handle_problem_response, refresh_surface_cache, run_contract};
use oauth::{
    KeyringTokenStore, OAuthEndpoints, discover_oauth_endpoints, run_client_credentials_login,
    run_device_login, run_pkce_login, run_refresh_token_grant,
};
use pgaaf_foundation::{DiscoveryEnvelope, MCP_SESSION_ID_HEADER, parse_causal_token_header};
use pgaaf_surface_cli::{
    CausalTokenCache, CliConfig, DynamicInvocation, MemoryTokenStore, OutputFormat,
    STATIC_RESERVED_SUBCOMMANDS, StoredCredentials, TokenStore, augment_with_dynamic_subcommands,
    extract_dynamic_invocation, render_output, resolve_bearer_token,
};
use pgaaf_surface_rex::{Osc7501Frame, RexSecretHygiene, emit_lua};
use rex_live::{handle_rex_status, handle_rex_watch};
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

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
pub(crate) enum CliFormat {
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
    /// Initialize CLI profile config and optionally scaffold a starter consumer app (zero PG drivers)
    Init(init::InitArgs),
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
    /// Stream live gateway SSE updates with (TLI, LSN) backfill using the active CLI profile or PGAAF_OAUTH_BEARER, emitting OSC 7501 status frames and SHA-256 MAC OSC 7577 resume frames.
    Watch {
        /// Application schema filter when --contract is all
        #[arg(long, default_value = "desk")]
        schema: String,
        /// Event contract ID or 'all'
        #[arg(long, default_value = "all")]
        contract: String,
        /// Initial Last-Event-ID backfill cursor (<tli>:<lsn>:<seq>)
        #[arg(long)]
        last_event_id: Option<String>,
        /// Exit 0 after receiving 1 live SSE Delta frame (5-second timeout, else exit 70)
        #[arg(long)]
        smoke: bool,
    },
    /// Fetch a one-shot Rex status snapshot from GET /v3/surface?surface=rex&tier=all plus <state_dir>/rex_cursor_<profile>_<schema>.json and emit the matching OSC 7501 frame.
    Status {
        /// Application schema for cursor lookup
        #[arg(long, default_value = "desk")]
        schema: String,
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

pub(crate) struct GlobalOpts {
    pub(crate) gateway: Option<String>,
    pub(crate) profile: Option<String>,
    pub(crate) state_dir: Option<PathBuf>,
    pub(crate) no_keyring: bool,
    pub(crate) causal_token: Option<String>,
    pub(crate) no_causal: bool,
    pub(crate) output: CliFormat,
    pub(crate) rex_osc: bool,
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

pub fn run_cli() -> ExitCode {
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

pub(crate) fn emit_rex_osc(enabled: bool, frame: &Osc7501Frame) {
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

pub(crate) struct CliRuntime {
    pub(crate) globals: GlobalOpts,
    pub(crate) state_dir: PathBuf,
    pub(crate) profile: String,
    pub(crate) profile_cfg: pgaaf_surface_cli::ProfileConfig,
    pub(crate) cli_config: CliConfig,
    pub(crate) config_path: PathBuf,
    pub(crate) cache_path: PathBuf,
    pub(crate) surface_cache_path: PathBuf,
    pub(crate) base: String,
    pub(crate) client: reqwest::Client,
    pub(crate) store: Box<dyn TokenStore>,
    pub(crate) bearer: Option<String>,
    pub(crate) rex_osc: bool,
    pub(crate) hygiene: RexSecretHygiene,
}

async fn resolve_bearer_from_store(
    client: &reqwest::Client,
    base: &str,
    profile: &str,
    profile_cfg: &pgaaf_surface_cli::ProfileConfig,
    store: &dyn TokenStore,
    hygiene: &RexSecretHygiene,
    is_auth_cmd: bool,
) -> Result<Option<String>, ExitCode> {
    if let Some(tok) = hygiene.oauth_bearer() {
        return Ok(Some(tok.to_string()));
    }
    match store.get(profile) {
        Ok(Some(raw)) => Ok(Some(
            maybe_refresh_stored_credentials(client, base, profile, profile_cfg, store, &raw).await,
        )),
        Ok(None) => Ok(resolve_bearer_token(store, profile).ok().flatten()),
        Err(err) => {
            // Headless fallback: if OS keyring is unavailable and we aren't running `auth`, keep going unauthenticated.
            if is_auth_cmd {
                eprintln!("auth resolution error: {err}");
                return Err(ExitCode::from(77));
            }
            Ok(None)
        }
    }
}

async fn maybe_refresh_stored_credentials(
    client: &reqwest::Client,
    base: &str,
    profile: &str,
    profile_cfg: &pgaaf_surface_cli::ProfileConfig,
    store: &dyn TokenStore,
    raw: &str,
) -> String {
    let creds = StoredCredentials::decode(raw);
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let is_expiring = creds
        .expires_at_epoch_secs
        .is_some_and(|exp| exp <= now_secs.saturating_add(30));
    if !is_expiring {
        return creds.access_token;
    }
    let Some(ref rt) = creds.refresh_token else {
        return creds.access_token;
    };
    let ep_overrides = OAuthEndpoints {
        token_endpoint: creds.token_endpoint.clone(),
        ..OAuthEndpoints::default()
    };
    let Ok(ep) = discover_oauth_endpoints(client, base, profile_cfg, ep_overrides).await else {
        return creds.access_token;
    };
    let client_id = creds
        .client_id
        .as_deref()
        .or(profile_cfg.client_id.as_deref())
        .unwrap_or("pgaaf-cli");
    let Ok(refreshed) = run_refresh_token_grant(client, &ep, client_id, rt).await else {
        return creds.access_token;
    };
    if let Ok(encoded) = refreshed.encode() {
        let _ = store.set(profile, &encoded);
    }
    refreshed.access_token
}

fn is_stale_surface_error(code: ExitCode, err_code: Option<&str>) -> bool {
    code != ExitCode::SUCCESS
        && err_code.is_some_and(|c| {
            c == "HTTP_404"
                || c.contains("not_found")
                || c.contains("not-found")
                || c.contains("policy")
                || c.contains("P0004")
        })
}

fn contract_osc_frame(
    code: ExitCode,
    err_code: Option<&str>,
    fallback_entity_key: &str,
) -> Osc7501Frame {
    if code == ExitCode::SUCCESS {
        return Osc7501Frame::done();
    }
    if let Some(rest) =
        err_code.and_then(|c| c.strip_prefix("urn:pgaaf:error:precondition-conflict:"))
    {
        let key = if rest.is_empty() {
            fallback_entity_key
        } else {
            rest
        };
        return Osc7501Frame::conflict(key);
    }
    if err_code == Some("urn:pgaaf:error:precondition-conflict") {
        return Osc7501Frame::conflict(fallback_entity_key);
    }
    if err_code == Some("urn:pgaaf:error:policy-epoch-stale") {
        return Osc7501Frame::revoked(0);
    }
    Osc7501Frame::error(err_code.unwrap_or("COMMAND_FAILED"))
}

fn emit_contract_osc_outcome(
    rex_osc: bool,
    code: ExitCode,
    err_code: Option<&str>,
    fallback_entity_key: &str,
) {
    let frame = contract_osc_frame(code, err_code, fallback_entity_key);
    emit_rex_osc(rex_osc, &frame);
}

async fn handle_dynamic_dispatch(rt: &CliRuntime, dyn_inv: DynamicInvocation) -> ExitCode {
    let json_payload = match load_input_json(dyn_inv.input_source.as_deref()) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(64);
        }
    };
    let fallback_entity_key = dyn_inv
        .resource_key
        .as_deref()
        .unwrap_or(&dyn_inv.contract_id)
        .to_string();
    emit_rex_osc(rt.rex_osc, &Osc7501Frame::working(&dyn_inv.contract_id));
    let (mut code, mut err_code) = run_contract(
        &rt.client,
        &rt.base,
        rt.bearer.as_deref(),
        rt.globals.output.into(),
        &rt.profile,
        rt.globals.causal_token.as_deref(),
        rt.globals.no_causal,
        &rt.cache_path,
        &dyn_inv.contract_id,
        dyn_inv.args.clone(),
        json_payload.clone(),
        dyn_inv.idempotency_key.clone(),
        dyn_inv.resource_key.clone(),
    )
    .await;

    // Auto-refresh surface.json once on 404 (RFC 9457 not_found or HTTP_404) or P0004 stale-epoch mismatch (0511 §4.5, 0544 q2)
    if is_stale_surface_error(code, err_code.as_deref())
        && refresh_surface_cache(
            &rt.client,
            &rt.base,
            rt.bearer.as_deref(),
            "all",
            &rt.surface_cache_path,
        )
        .await
        .is_ok()
    {
        (code, err_code) = run_contract(
            &rt.client,
            &rt.base,
            rt.bearer.as_deref(),
            rt.globals.output.into(),
            &rt.profile,
            rt.globals.causal_token.as_deref(),
            rt.globals.no_causal,
            &rt.cache_path,
            &dyn_inv.contract_id,
            dyn_inv.args,
            json_payload,
            dyn_inv.idempotency_key,
            dyn_inv.resource_key,
        )
        .await;
    }

    emit_contract_osc_outcome(
        rt.rex_osc,
        code,
        err_code.as_deref(),
        &fallback_entity_key,
    );
    code
}

async fn handle_auth_action(rt: &CliRuntime, action: AuthAction) -> ExitCode {
    match action {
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
            handle_auth_login(
                rt,
                flow,
                client_id,
                client_secret,
                OAuthEndpoints {
                    issuer,
                    authorization_endpoint: auth_url,
                    token_endpoint: token_url,
                    device_authorization_endpoint: device_auth_url,
                },
                scope,
            )
            .await
        }
        AuthAction::Logout => match rt.store.delete(&rt.profile) {
            Ok(()) => {
                let summary = json!({ "authenticated": false, "profile": rt.profile });
                println!("{}", render_output(&summary, rt.globals.output.into()));
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("failed to remove credentials: {err}");
                ExitCode::from(73)
            }
        },
        AuthAction::Status => {
            let stored = rt
                .store
                .get(&rt.profile)
                .ok()
                .flatten()
                .map(|raw| StoredCredentials::decode(&raw));
            let source = if rt.hygiene.oauth_bearer().is_some() {
                "env"
            } else if stored.is_some() {
                if rt.globals.no_keyring {
                    "memory"
                } else {
                    "keyring"
                }
            } else {
                "none"
            };
            let summary = json!({
                "profile": rt.profile,
                "gateway": rt.base,
                "authenticated": rt.bearer.is_some(),
                "source": source,
                "has_refresh_token": stored.as_ref().and_then(|c| c.refresh_token.as_ref()).is_some(),
                "expires_at_epoch_secs": stored.and_then(|c| c.expires_at_epoch_secs),
            });
            println!("{}", render_output(&summary, rt.globals.output.into()));
            ExitCode::SUCCESS
        }
    }
}

async fn handle_auth_login(
    rt: &CliRuntime,
    flow: AuthFlow,
    client_id: Option<String>,
    client_secret: Option<String>,
    overrides: OAuthEndpoints,
    scope: Option<String>,
) -> ExitCode {
    let effective_client_id = client_id
        .or_else(|| rt.profile_cfg.client_id.clone())
        .unwrap_or_else(|| "pgaaf-cli".to_string());
    let effective_scope = scope.or_else(|| rt.profile_cfg.scope.clone());
    let endpoints =
        match discover_oauth_endpoints(&rt.client, &rt.base, &rt.profile_cfg, overrides).await {
            Ok(ep) => ep,
            Err(err) => {
                eprintln!("oauth discovery failed: {err}");
                return ExitCode::from(69);
            }
        };
    let creds_res = match flow {
        AuthFlow::Pkce => {
            run_pkce_login(
                &rt.client,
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
                &rt.client,
                &endpoints,
                &effective_client_id,
                effective_scope.as_deref(),
                None,
                |uri, user_code| {
                    eprintln!("Visit {uri} and enter user code: {user_code}");
                },
            )
            .await
        }
        AuthFlow::ClientCredentials => {
            let Some(secret) = client_secret else {
                eprintln!(
                    "--client-secret or PGAAF_OAUTH_CLIENT_SECRET is required for client-credentials flow"
                );
                return ExitCode::from(64);
            };
            run_client_credentials_login(
                &rt.client,
                &endpoints,
                &effective_client_id,
                &secret,
                effective_scope.as_deref(),
            )
            .await
        }
    };
    let creds = match creds_res {
        Ok(creds) => creds,
        Err(err) => {
            eprintln!("oauth login failed: {err}");
            return ExitCode::from(77);
        }
    };
    let encoded = match creds.encode() {
        Ok(s) => s,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(70);
        }
    };
    if let Err(err) = rt.store.set(&rt.profile, &encoded) {
        eprintln!("failed to store credentials: {err}");
        return ExitCode::from(73);
    }
    let summary = json!({
        "authenticated": true,
        "profile": rt.profile,
        "token_type": creds.token_type,
        "has_refresh_token": creds.refresh_token.is_some(),
        "expires_at_epoch_secs": creds.expires_at_epoch_secs,
        "store": if rt.globals.no_keyring { "memory" } else { "keyring" }
    });
    println!("{}", render_output(&summary, rt.globals.output.into()));
    ExitCode::SUCCESS
}

fn handle_config_action(rt: &mut CliRuntime, action: ConfigAction) -> ExitCode {
    match action {
        ConfigAction::Set { key, value } => {
            if let Err(err) = rt.cli_config.set_field(&rt.profile, &key, value.clone()) {
                eprintln!("{err}");
                return ExitCode::from(64);
            }
            if let Err(err) = rt.cli_config.save(&rt.config_path) {
                eprintln!("{err}");
                return ExitCode::from(73);
            }
            println!(
                "{}",
                render_output(
                    &json!({ "profile": rt.profile, "key": key, "value": value }),
                    rt.globals.output.into()
                )
            );
            ExitCode::SUCCESS
        }
        ConfigAction::Get { key } => match rt.cli_config.get_field(&rt.profile, &key) {
            Ok(val) => {
                println!(
                    "{}",
                    render_output(
                        &json!({ "profile": rt.profile, "key": key, "value": val }),
                        rt.globals.output.into()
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
            let val = serde_json::to_value(&rt.cli_config).unwrap_or(Value::Null);
            println!("{}", render_output(&val, rt.globals.output.into()));
            ExitCode::SUCCESS
        }
        ConfigAction::Use { profile: next } => {
            rt.cli_config.active_profile = next.clone();
            rt.cli_config.profiles.entry(next.clone()).or_default();
            if let Err(err) = rt.cli_config.save(&rt.config_path) {
                eprintln!("{err}");
                return ExitCode::from(73);
            }
            println!(
                "{}",
                render_output(&json!({ "active_profile": next }), rt.globals.output.into())
            );
            ExitCode::SUCCESS
        }
    }
}

async fn handle_surface_action(rt: &CliRuntime, action: SurfaceAction) -> ExitCode {
    match action {
        SurfaceAction::Inspect { tier } => {
            let url = format!("{}/v3/surface?surface=cli&tier={tier}", rt.base);
            let mut req = rt.client.get(&url);
            if let Some(tok) = &rt.bearer {
                req = req.bearer_auth(tok);
            }
            match req.send().await {
                Ok(resp) => {
                    handle_json_response(resp, rt.globals.output.into(), None, &rt.profile).await
                }
                Err(err) => {
                    eprintln!("gateway request failed: {err}");
                    ExitCode::from(69)
                }
            }
        }
        SurfaceAction::Refresh { tier } => match refresh_surface_cache(
            &rt.client,
            &rt.base,
            rt.bearer.as_deref(),
            &tier,
            &rt.surface_cache_path,
        )
        .await
        {
            Ok(val) => {
                println!("{}", render_output(&val, rt.globals.output.into()));
                ExitCode::SUCCESS
            }
            Err((code, msg)) => {
                if !msg.is_empty() {
                    eprintln!("{msg}");
                }
                code
            }
        },
    }
}

async fn handle_mcp_serve(rt: &CliRuntime) -> ExitCode {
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
        let client = rt.client.clone();
        let url = format!("{}/v3/mcp", rt.base);
        let bearer = rt.bearer.clone();
        let stdout = std::sync::Arc::clone(&stdout);
        let session_id = std::sync::Arc::clone(&session_id);

        // Dispatch each JSON-RPC request concurrently so `tasks/cancel` never stalls behind `tasks/result`.
        in_flight.spawn(async move {
            proxy_mcp_line(client, url, bearer, stdout, session_id, trimmed).await;
        });
    }
    while in_flight.join_next().await.is_some() {}
    ExitCode::SUCCESS
}

async fn proxy_mcp_line(
    client: reqwest::Client,
    url: String,
    bearer: Option<String>,
    stdout: std::sync::Arc<tokio::sync::Mutex<tokio::io::Stdout>>,
    session_id: std::sync::Arc<tokio::sync::RwLock<Option<String>>>,
    trimmed: String,
) {
    let body: Value = match serde_json::from_str(&trimmed) {
        Ok(v) => v,
        Err(err) => {
            let err_json = json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": { "code": -32700, "message": format!("Parse error: {err}") }
            });
            write_stdout_line(&stdout, &err_json.to_string()).await;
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
            write_stdout_line(&stdout, &text).await;
        }
        Err(err) => {
            let err_json = json!({
                "jsonrpc": "2.0",
                "id": body.get("id").cloned().unwrap_or(Value::Null),
                "error": { "code": -32000, "message": format!("Gateway MCP proxy error: {err}") }
            });
            write_stdout_line(&stdout, &err_json.to_string()).await;
        }
    }
}

async fn write_stdout_line(
    stdout: &std::sync::Arc<tokio::sync::Mutex<tokio::io::Stdout>>,
    line: &str,
) {
    let mut out = stdout.lock().await;
    let _ = out.write_all(format!("{line}\n").as_bytes()).await;
    let _ = out.flush().await;
}

async fn handle_tui_action(
    rt: &CliRuntime,
    smoke: bool,
    title: Option<String>,
    schema: Option<String>,
) -> ExitCode {
    let initial_causal_token = match &rt.globals.causal_token {
        Some(raw) => match parse_causal_token_header(raw) {
            Ok(tok) => Some(tok),
            Err(err) => {
                eprintln!("invalid --causal-token: {err}");
                return ExitCode::from(64);
            }
        },
        None => CausalTokenCache::load(&rt.cache_path)
            .ok()
            .and_then(|c| c.get(&rt.profile)),
    };
    let mut config = pgaaf_surface_tui::TuiConfig::new(&rt.base, rt.bearer.clone());
    config.initial_causal_token = initial_causal_token;
    config.smoke_title = title;
    config.schema = schema;

    if !smoke {
        return match pgaaf_surface_tui::run_interactive(config).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("tui error: {err}");
                ExitCode::from(70)
            }
        };
    }

    match pgaaf_surface_tui::run_smoke(config).await {
        Ok(report) => {
            let newest_token = report
                .observed_token
                .as_deref()
                .or(report.commit_token.as_deref())
                .and_then(|raw| parse_causal_token_header(raw).ok());
            if let Some(tok) = newest_token {
                let mut cache = CausalTokenCache::load(&rt.cache_path).unwrap_or_default();
                cache.update(&rt.profile, tok);
                let _ = cache.save(&rt.cache_path);
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("tui smoke failed: {err}");
            ExitCode::from(70)
        }
    }
}

async fn handle_rex_emit_lua(rt: &CliRuntime, surface_json: Option<PathBuf>) -> ExitCode {
    let envelope = match load_rex_envelope(rt, surface_json).await {
        Ok(env) => env,
        Err(code) => return code,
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

async fn load_rex_envelope(
    rt: &CliRuntime,
    surface_json: Option<PathBuf>,
) -> Result<DiscoveryEnvelope, ExitCode> {
    if let Some(path) = surface_json {
        let raw = std::fs::read_to_string(&path).map_err(|err| {
            eprintln!("failed to read {}: {err}", path.display());
            ExitCode::from(66)
        })?;
        return serde_json::from_str(&raw).map_err(|err| {
            eprintln!("invalid discovery envelope JSON {}: {err}", path.display());
            ExitCode::from(65)
        });
    }
    let url = format!("{}/v3/surface?surface=rex&tier=all", rt.base);
    let mut req = rt.client.get(&url);
    if let Some(tok) = &rt.bearer {
        req = req.bearer_auth(tok);
    }
    let resp = req.send().await.map_err(|err| {
        eprintln!("rex discovery request failed: {err}");
        ExitCode::from(69)
    })?;
    if !resp.status().is_success() {
        return Err(handle_problem_response(resp).await.0);
    }
    resp.json().await.map_err(|err| {
        eprintln!("invalid rex discovery envelope: {err}");
        ExitCode::from(70)
    })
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
    let cli_config = match CliConfig::load(&config_path) {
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
    let base = gateway_url.trim_end_matches('/').to_string();
    let is_auth_cmd = matches!(target, DispatchTarget::Static(Commands::Auth { .. }));
    let skip_auth_refresh = matches!(
        &target,
        DispatchTarget::Static(Commands::Init(args)) if !args.probe_gateway || args.dry_run
    );
    let bearer = if skip_auth_refresh {
        None
    } else {
        match resolve_bearer_from_store(
            &client,
            &base,
            &profile,
            &profile_cfg,
            store.as_ref(),
            &hygiene,
            is_auth_cmd,
        )
        .await
        {
            Ok(tok) => tok,
            Err(code) => return code,
        }
    };

    let mut rt = CliRuntime {
        rex_osc: rex_osc_enabled(globals.rex_osc),
        globals,
        state_dir: state_dir.clone(),
        profile,
        profile_cfg,
        cli_config,
        config_path,
        cache_path: state_dir.join("causal.json"),
        surface_cache_path: state_dir.join("surface.json"),
        base,
        client,
        store,
        bearer,
        hygiene,
    };

    match target {
        DispatchTarget::Dynamic(dyn_inv) => handle_dynamic_dispatch(&rt, dyn_inv).await,
        DispatchTarget::Static(Commands::Init(args)) => init::handle_init(&mut rt, args).await,
        DispatchTarget::Static(Commands::Auth { action }) => handle_auth_action(&rt, action).await,
        DispatchTarget::Static(Commands::Config { action }) => {
            handle_config_action(&mut rt, action)
        }
        DispatchTarget::Static(Commands::Surface { action }) => {
            handle_surface_action(&rt, action).await
        }
        DispatchTarget::Static(Commands::Run {
            contract_id,
            args,
            json_payload,
            idempotency_key,
            resource_key,
        }) => {
            emit_rex_osc(rt.rex_osc, &Osc7501Frame::working(&contract_id));
    let fallback_entity_key = resource_key
        .as_deref()
        .unwrap_or(&contract_id)
        .to_string();
    let (code, err_code) = run_contract(
        &rt.client,
        &rt.base,
        rt.bearer.as_deref(),
        rt.globals.output.into(),
        &rt.profile,
        rt.globals.causal_token.as_deref(),
        rt.globals.no_causal,
        &rt.cache_path,
        &contract_id,
        args,
        json_payload,
        idempotency_key,
        resource_key,
    )
    .await;
    emit_contract_osc_outcome(
        rt.rex_osc,
        code,
        err_code.as_deref(),
        &fallback_entity_key,
    );
    code
        }
        DispatchTarget::Static(Commands::Mcp {
            action: McpAction::Serve { stdio: _ },
        }) => handle_mcp_serve(&rt).await,
        DispatchTarget::Static(Commands::Tui {
            smoke,
            title,
            schema,
        }) => handle_tui_action(&rt, smoke, title, schema).await,
        DispatchTarget::Static(Commands::Rex {
            action: RexAction::EmitLua { surface_json },
        }) => handle_rex_emit_lua(&rt, surface_json).await,
        DispatchTarget::Static(Commands::Rex {
            action:
                RexAction::Watch {
                    schema,
                    contract,
                    last_event_id,
                    smoke,
                },
        }) => handle_rex_watch(&rt, &schema, &contract, last_event_id, smoke).await,
        DispatchTarget::Static(Commands::Rex {
            action: RexAction::Status { schema },
        }) => handle_rex_status(&rt, &schema).await,
    }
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
            schema_version: "3.3".into(),
            surface: "cli".into(),
            policy_epoch: 1,
            operations: vec![pgaaf_foundation::DiscoveredOperation {
                contract_id: "desk.create_work_item".into(),
                schema: "desk".into(),
                proc: "create_work_item".into(),
                primitive: "command".into(),
                summary: "Create a work item".into(),
                args: "p_idempotency_key text, p_title text, p_priority smallint".into(),
                arg_specs: vec![
                    pgaaf_foundation::OperationArgSpec {
                        name: "idempotency_key".into(),
                        type_ref: "text".into(),
                        required: true,
                    },
                    pgaaf_foundation::OperationArgSpec {
                        name: "title".into(),
                        type_ref: "text".into(),
                        required: true,
                    },
                    pgaaf_foundation::OperationArgSpec {
                        name: "priority".into(),
                        type_ref: "smallint".into(),
                        required: false,
                    },
                ],
                returns: "runtime.strict_command_receipt_v1".into(),
                idempotent: true,
                read_only: false,
                is_resource: false,
                resource_key_columns: vec![],
                is_task: true,
                mcp_tier: "core".into(),
            }],
            type_catalog: pgaaf_foundation::TypeCatalog::default(),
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

    #[test]
    fn cli_parses_rex_watch_and_status_with_defaults_and_overrides() {
        let watch_defaults = Cli::try_parse_from(["pgaaf", "rex", "watch"])
            .expect("parse rex watch defaults");
        assert!(matches!(
            watch_defaults.command,
            Commands::Rex {
                action: RexAction::Watch {
                    ref schema,
                    ref contract,
                    last_event_id: None,
                    smoke: false,
                }
            } if schema == "desk" && contract == "all"
        ));

        let watch_custom = Cli::try_parse_from([
            "pgaaf",
            "--gateway",
            "http://127.0.0.1:9090",
            "--state-dir",
            "/tmp/pgaaf-rex-test",
            "--format",
            "json",
            "rex",
            "watch",
            "--schema",
            "atelier",
            "--contract",
            "atelier.project_changed",
            "--last-event-id",
            "1:0/16B3748:42",
            "--smoke",
        ])
        .expect("parse rex watch custom");
        assert_eq!(
            watch_custom.gateway.as_deref(),
            Some("http://127.0.0.1:9090")
        );
        assert_eq!(
            watch_custom.state_dir.as_deref(),
            Some(Path::new("/tmp/pgaaf-rex-test"))
        );
        assert!(matches!(
            watch_custom.command,
            Commands::Rex {
                action: RexAction::Watch {
                    ref schema,
                    ref contract,
                    last_event_id: Some(ref cur),
                    smoke: true,
                }
            } if schema == "atelier"
                && contract == "atelier.project_changed"
                && cur == "1:0/16B3748:42"
        ));

        let status_defaults = Cli::try_parse_from(["pgaaf", "rex", "status"])
            .expect("parse rex status defaults");
        assert!(matches!(
            status_defaults.command,
            Commands::Rex {
                action: RexAction::Status { ref schema }
            } if schema == "desk"
        ));

        let status_custom = Cli::try_parse_from([
            "pgaaf",
            "rex",
            "status",
            "--schema",
            "atelier",
            "--format",
            "json",
        ])
        .expect("parse rex status custom");
        assert!(matches!(
            status_custom.command,
            Commands::Rex {
                action: RexAction::Status { ref schema }
            } if schema == "atelier"
        ));
    }

    #[test]
    fn contract_osc_frame_emits_conflict_on_precondition_conflict() {
        assert_eq!(
            contract_osc_frame(
                ExitCode::from(75),
                Some("urn:pgaaf:error:precondition-conflict"),
                "work_item:42"
            ),
            Osc7501Frame::conflict("work_item:42")
        );
        assert_eq!(
            contract_osc_frame(
                ExitCode::from(75),
                Some("urn:pgaaf:error:precondition-conflict:item-99"),
                "desk.assign_work_item"
            ),
            Osc7501Frame::conflict("item-99")
        );
        assert_eq!(
            contract_osc_frame(ExitCode::SUCCESS, None, "desk.assign_work_item"),
            Osc7501Frame::done()
        );
        assert_eq!(
            contract_osc_frame(
                ExitCode::from(70),
                Some("HTTP_500"),
                "desk.assign_work_item"
            ),
            Osc7501Frame::error("HTTP_500")
        );
    }
}
