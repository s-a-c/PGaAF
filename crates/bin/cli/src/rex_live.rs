#![forbid(unsafe_code)]

use crate::{CliRuntime, emit_rex_osc};
use pgaaf_foundation::{
    GatewayHttpClient, SseBackfillCursor, SseMessage, sse_reconnect_backoff,
};
use pgaaf_surface_cli::render_output;
use pgaaf_surface_rex::{
    Osc7501Frame, Osc7577ResumePayload, SCRUBBED_ENV_VARS, encode_osc7577_resume,
    verify_osc7577_resume,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct RexCursorFile {
    last_event_id: Option<String>,
}

fn sanitize_cursor_segment(raw: &str) -> String {
    let sanitized: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() {
        "default".to_string()
    } else {
        sanitized
    }
}

fn effective_rex_profile(rt: &CliRuntime) -> &str {
    if let Some(ref p) = rt.globals.profile {
        p.as_str()
    } else if rt.hygiene.oauth_bearer().is_some() || rt.profile.trim().is_empty() {
        "default"
    } else {
        rt.profile.as_str()
    }
}

pub(crate) fn rex_cursor_path(state_dir: &Path, profile: &str, schema: &str) -> PathBuf {
    let safe_profile = sanitize_cursor_segment(profile);
    let safe_schema = sanitize_cursor_segment(schema);
    state_dir.join(format!("rex_cursor_{safe_profile}_{safe_schema}.json"))
}

pub(crate) fn read_rex_cursor(path: &Path) -> Result<Option<String>, String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(format!(
                "failed to read rex cursor file {}: {err}",
                path.display()
            ));
        }
    };
    let parsed: RexCursorFile = serde_json::from_str(&raw).map_err(|err| {
        format!(
            "malformed rex cursor JSON in {}: {err}",
            path.display()
        )
    })?;
    if let Some(ref cursor) = parsed.last_event_id {
        SseBackfillCursor::parse(cursor)?;
    }
    Ok(parsed.last_event_id)
}

pub(crate) fn write_rex_cursor_atomic(
    path: &Path,
    last_event_id: Option<&str>,
) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed to create state directory {}: {err}",
                parent.display()
            )
        })?;
    }
    let payload = RexCursorFile {
        last_event_id: last_event_id.map(str::to_string),
    };
    let encoded = serde_json::to_string(&payload)
        .map_err(|err| format!("failed to serialize rex cursor JSON: {err}"))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("rex_cursor.json");
    let tmp_name = format!(".{file_name}.tmp.{}", uuid::Uuid::now_v7());
    let tmp_path = match path.parent() {
        Some(parent) => parent.join(tmp_name),
        None => PathBuf::from(tmp_name),
    };
    if let Err(err) = std::fs::write(&tmp_path, encoded.as_bytes()) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!(
            "failed to write temporary rex cursor file {}: {err}",
            tmp_path.display()
        ));
    }
    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!(
            "failed to atomically replace rex cursor file {}: {err}",
            path.display()
        ));
    }
    Ok(())
}

fn emit_osc_stderr(seq: &str) {
    use std::io::Write;
    let _ = write!(std::io::stderr(), "{seq}");
    let _ = std::io::stderr().flush();
}

fn emit_rex_7501(frame: &Osc7501Frame, counter: &mut u64) {
    if let Ok(seq) = frame.encode() {
        emit_osc_stderr(&seq);
        *counter = counter.saturating_add(1);
    }
}

pub(crate) fn delta_matches_schema(
    contract: &str,
    schema: &str,
    event_type: &str,
    payload: &Value,
) -> bool {
    if contract != "all" {
        return true;
    }
    let dot_prefix = format!("{schema}.");
    let under_prefix = format!("{schema}_");
    if let Some(events) = payload.get("events").and_then(Value::as_array) {
        return events.iter().any(|ev| {
            ev.get("contract_id")
                .and_then(Value::as_str)
                .is_some_and(|c| c.starts_with(&dot_prefix))
                || ev
                    .get("channel")
                    .and_then(Value::as_str)
                    .is_some_and(|ch| ch.starts_with(&dot_prefix) || ch.starts_with(&under_prefix))
        });
    }
    payload
        .get("contract_id")
        .and_then(Value::as_str)
        .is_some_and(|c| c.starts_with(&dot_prefix))
        || payload
            .get("channel")
            .and_then(Value::as_str)
            .is_some_and(|ch| ch.starts_with(&dot_prefix) || ch.starts_with(&under_prefix))
        || event_type.starts_with(&dot_prefix)
}

pub(crate) async fn handle_rex_status(rt: &CliRuntime, schema: &str) -> ExitCode {
    let cursor_path = rex_cursor_path(&rt.state_dir, effective_rex_profile(rt), schema);
    let last_event_id = match read_rex_cursor(&cursor_path) {
        Ok(cursor) => cursor,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(65);
        }
    };

    let gw = GatewayHttpClient::new("rex", &rt.base, rt.bearer.clone());
    let (ok, state, policy_epoch, exit_code) = match gw.discover().await {
        Ok(env) => {
            emit_rex_osc(true, &Osc7501Frame::idle());
            (true, "idle", env.policy_epoch, ExitCode::SUCCESS)
        }
        Err(err) if err.is_policy_epoch_stale() => {
            emit_rex_osc(true, &Osc7501Frame::revoked(0));
            (true, "revoked", 0, ExitCode::SUCCESS)
        }
        Err(err) if err.is_precondition_conflict() => {
            let entity_key = err
                .conflict
                .as_ref()
                .map(|c| c.entity_key.as_str())
                .unwrap_or(schema);
            emit_rex_osc(true, &Osc7501Frame::conflict(entity_key));
            (true, "conflict", 0, ExitCode::SUCCESS)
        }
        Err(err) => {
            let is_unreachable =
                err.status == 0 && err.detail.starts_with("discover request failed:");
            let reason = if is_unreachable {
                "GATEWAY_UNREACHABLE".to_string()
            } else if err.status != 0 {
                format!("HTTP_{}", err.status)
            } else {
                "PROTOCOL_ERROR".to_string()
            };
            emit_rex_osc(true, &Osc7501Frame::error(reason));
            let code = if is_unreachable {
                ExitCode::from(69)
            } else {
                ExitCode::from(70)
            };
            (false, "error", 0, code)
        }
    };

    let summary = json!({
        "command": "rex status",
        "ok": ok,
        "schema": schema,
        "state": state,
        "policy_epoch": policy_epoch,
        "last_event_id": last_event_id,
    });
    println!("{}", render_output(&summary, rt.globals.output.into()));
    exit_code
}

struct RexWatchCtx<'a> {
    rt: &'a CliRuntime,
    schema: &'a str,
    contract: &'a str,
    cursor_path: PathBuf,
    smoke: bool,
    smoke_deadline: Instant,
    current_cursor: Option<String>,
    osc7501_frames: u64,
    osc7577_verified: bool,
    attempt: u32,
}

enum WatchConnectOutcome {
    Connected(JoinHandle<()>, mpsc::UnboundedReceiver<SseMessage>),
    Retry,
    Exit(ExitCode),
}

enum WatchEventOutcome {
    Continue,
    Reconnect,
    Exit(ExitCode),
}

async fn connect_rex_watch_stream(
    gw: &GatewayHttpClient,
    ctx: &mut RexWatchCtx<'_>,
) -> WatchConnectOutcome {
    emit_rex_7501(
        &Osc7501Frame::working(format!("{}:{}", ctx.schema, ctx.contract)),
        &mut ctx.osc7501_frames,
    );

    let (tx, rx) = mpsc::unbounded_channel();
    let connect_res = if ctx.smoke {
        match tokio::time::timeout_at(
            ctx.smoke_deadline,
            gw.subscribe_events_with_cursor(
                ctx.contract,
                ctx.current_cursor.as_deref(),
                tx,
                "delta",
            ),
        )
        .await
        {
            Ok(res) => res,
            Err(_) => {
                eprintln!("rex watch --smoke timed out connecting to SSE stream");
                return WatchConnectOutcome::Exit(ExitCode::from(70));
            }
        }
    } else {
        gw.subscribe_events_with_cursor(ctx.contract, ctx.current_cursor.as_deref(), tx, "delta")
            .await
    };

    match connect_res {
        Ok(handle) => WatchConnectOutcome::Connected(handle, rx),
        Err(err) if err.is_policy_epoch_stale() => {
            emit_rex_7501(&Osc7501Frame::revoked(0), &mut ctx.osc7501_frames);
            WatchConnectOutcome::Exit(if ctx.smoke {
                ExitCode::from(70)
            } else {
                ExitCode::from(77)
            })
        }
        Err(err) if err.is_precondition_conflict() => {
            let entity_key = err
                .conflict
                .as_ref()
                .map(|c| c.entity_key.as_str())
                .unwrap_or(ctx.contract);
            emit_rex_7501(&Osc7501Frame::conflict(entity_key), &mut ctx.osc7501_frames);
            if ctx.smoke {
                return WatchConnectOutcome::Exit(ExitCode::from(70));
            }
            sleep_sse_backoff(ctx.attempt, false, ctx.smoke_deadline).await;
            ctx.attempt = ctx.attempt.saturating_add(1);
            WatchConnectOutcome::Retry
        }
        Err(err) => {
            let reason = if err.status != 0 {
                format!("HTTP_{}", err.status)
            } else {
                "TRANSPORT_ERROR".to_string()
            };
            emit_rex_7501(&Osc7501Frame::error(reason), &mut ctx.osc7501_frames);
            if ctx.smoke && Instant::now() >= ctx.smoke_deadline {
                return WatchConnectOutcome::Exit(ExitCode::from(70));
            }
            sleep_sse_backoff(ctx.attempt, ctx.smoke, ctx.smoke_deadline).await;
            ctx.attempt = ctx.attempt.saturating_add(1);
            WatchConnectOutcome::Retry
        }
    }
}

async fn recv_rex_watch_msg(
    rx: &mut mpsc::UnboundedReceiver<SseMessage>,
    smoke: bool,
    smoke_deadline: Instant,
) -> Result<Option<SseMessage>, ExitCode> {
    if !smoke {
        return Ok(rx.recv().await);
    }
    match tokio::time::timeout_at(smoke_deadline, rx.recv()).await {
        Ok(msg) => Ok(msg),
        Err(_) => {
            eprintln!("rex watch --smoke timed out after 5s waiting for a live SSE Delta frame");
            Err(ExitCode::from(70))
        }
    }
}

fn build_rex_resume_argv(
    gateway: &str,
    profile: Option<&str>,
    state_dir: Option<&str>,
    schema: &str,
    contract: &str,
    last_event_id: Option<&str>,
) -> Vec<String> {
    let mut argv = vec!["pgaaf".to_string()];
    if !gateway.trim().is_empty() {
        argv.push("--gateway".to_string());
        argv.push(gateway.to_string());
    }
    if let Some(p) = profile.filter(|s| !s.trim().is_empty()) {
        argv.push("--profile".to_string());
        argv.push(p.to_string());
    }
    if let Some(dir) = state_dir.filter(|s| !s.trim().is_empty()) {
        argv.push("--state-dir".to_string());
        argv.push(dir.to_string());
    }
    argv.extend([
        "rex".to_string(),
        "watch".to_string(),
        "--schema".to_string(),
        schema.to_string(),
        "--contract".to_string(),
        contract.to_string(),
    ]);
    if let Some(cid) = last_event_id.filter(|s| !s.trim().is_empty()) {
        argv.push("--last-event-id".to_string());
        argv.push(cid.to_string());
    }
    argv
}

fn emit_rex_osc7577_resume(ctx: &mut RexWatchCtx<'_>) {
    let Some(token) = ctx.rt.hygiene.osc7577_token() else {
        return;
    };
    let cwd = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| ".".to_string());
    let profile = ctx
        .rt
        .globals
        .profile
        .as_deref()
        .or_else(|| (!ctx.rt.profile.trim().is_empty()).then_some(ctx.rt.profile.as_str()));
    let state_dir_str = ctx.rt.state_dir.to_string_lossy();
    let argv = build_rex_resume_argv(
        &ctx.rt.base,
        profile,
        Some(state_dir_str.as_ref()),
        ctx.schema,
        ctx.contract,
        ctx.current_cursor.as_deref(),
    );
    let resume = Osc7577ResumePayload {
        cwd,
        argv,
        intent: "rex-live-pane".to_string(),
        schema: Some(ctx.schema.to_string()),
        last_event_id: ctx.current_cursor.clone(),
    };
    if let Ok(frame) = encode_osc7577_resume(&resume, token) {
        emit_osc_stderr(&frame);
        ctx.osc7577_verified = verify_osc7577_resume(&frame, token).is_ok();
    }
}

fn finalize_rex_watch_smoke(ctx: &RexWatchCtx<'_>) -> ExitCode {
    let secrets_scrubbed = SCRUBBED_ENV_VARS
        .iter()
        .all(|k| std::env::var_os(k).is_none());
    if !secrets_scrubbed {
        eprintln!("rex watch --smoke failed: secret env vars were not scrubbed");
        return ExitCode::from(70);
    }
    println!(
        "{}",
        json!({
            "marker": "PGAAF_REX_SMOKE_OK",
            "schema": ctx.schema,
            "last_event_id": ctx.current_cursor,
            "osc7501_frames": ctx.osc7501_frames,
            "osc7577_verified": ctx.osc7577_verified,
            "secrets_scrubbed": true,
        })
    );
    ExitCode::SUCCESS
}

async fn handle_rex_watch_message(
    msg: Option<SseMessage>,
    ctx: &mut RexWatchCtx<'_>,
) -> WatchEventOutcome {
    match msg {
        Some(SseMessage::Delta {
            event_type,
            payload,
            event_id,
            ..
        }) => {
            ctx.attempt = 0;
            if !delta_matches_schema(ctx.contract, ctx.schema, &event_type, &payload) {
                return WatchEventOutcome::Continue;
            }
            if let Some(eid) = event_id.filter(|s| !s.trim().is_empty()) {
                ctx.current_cursor = Some(eid);
                if let Err(err) =
                    write_rex_cursor_atomic(&ctx.cursor_path, ctx.current_cursor.as_deref())
                {
                    eprintln!("{err}");
                }
            }
            emit_rex_7501(&Osc7501Frame::done(), &mut ctx.osc7501_frames);
            emit_rex_7501(&Osc7501Frame::idle(), &mut ctx.osc7501_frames);
            emit_rex_osc7577_resume(ctx);
            if ctx.smoke {
                return WatchEventOutcome::Exit(finalize_rex_watch_smoke(ctx));
            }
            WatchEventOutcome::Continue
        }
        Some(SseMessage::Resync { latest_cursor, .. }) => {
            ctx.current_cursor = latest_cursor.filter(|s| !s.trim().is_empty());
            if let Err(err) =
                write_rex_cursor_atomic(&ctx.cursor_path, ctx.current_cursor.as_deref())
            {
                eprintln!("{err}");
            }
            emit_rex_7501(
                &Osc7501Frame::working(format!("{}:resync", ctx.schema)),
                &mut ctx.osc7501_frames,
            );
            sleep_sse_backoff(ctx.attempt, ctx.smoke, ctx.smoke_deadline).await;
            ctx.attempt = ctx.attempt.saturating_add(1);
            WatchEventOutcome::Reconnect
        }
        Some(SseMessage::Revoked { policy_epoch, .. }) => {
            emit_rex_7501(
                &Osc7501Frame::revoked(policy_epoch.unwrap_or(0)),
                &mut ctx.osc7501_frames,
            );
            WatchEventOutcome::Exit(if ctx.smoke {
                ExitCode::from(70)
            } else {
                ExitCode::from(77)
            })
        }
        Some(SseMessage::Disconnected(_)) | None => {
            emit_rex_7501(
                &Osc7501Frame::error("SSE_DISCONNECTED"),
                &mut ctx.osc7501_frames,
            );
            if ctx.smoke && Instant::now() >= ctx.smoke_deadline {
                return WatchEventOutcome::Exit(ExitCode::from(70));
            }
            sleep_sse_backoff(ctx.attempt, ctx.smoke, ctx.smoke_deadline).await;
            ctx.attempt = ctx.attempt.saturating_add(1);
            WatchEventOutcome::Reconnect
        }
    }
}

pub(crate) async fn handle_rex_watch(
    rt: &CliRuntime,
    schema: &str,
    contract: &str,
    last_event_id: Option<String>,
    smoke: bool,
) -> ExitCode {
    if let Some(ref raw) = last_event_id
        && let Err(msg) = SseBackfillCursor::parse(raw)
    {
        eprintln!("{msg}");
        return ExitCode::from(65);
    }

    let cursor_path = rex_cursor_path(&rt.state_dir, effective_rex_profile(rt), schema);
    let cached_cursor = match read_rex_cursor(&cursor_path) {
        Ok(cursor) => cursor,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(65);
        }
    };

    let gw = GatewayHttpClient::new("rex", &rt.base, rt.bearer.clone());
    let mut ctx = RexWatchCtx {
        rt,
        schema,
        contract,
        cursor_path,
        smoke,
        smoke_deadline: Instant::now() + std::time::Duration::from_secs(5),
        current_cursor: last_event_id.or(cached_cursor),
        osc7501_frames: 0,
        osc7577_verified: false,
        attempt: 0,
    };

    loop {
        if ctx.smoke && Instant::now() >= ctx.smoke_deadline {
            eprintln!("rex watch --smoke timed out after 5s waiting for a live SSE Delta frame");
            return ExitCode::from(70);
        }

        let (handle, mut rx) = match connect_rex_watch_stream(&gw, &mut ctx).await {
            WatchConnectOutcome::Connected(h, rx) => (h, rx),
            WatchConnectOutcome::Retry => continue,
            WatchConnectOutcome::Exit(code) => return code,
        };

        loop {
            let msg = match recv_rex_watch_msg(&mut rx, ctx.smoke, ctx.smoke_deadline).await {
                Ok(m) => m,
                Err(code) => {
                    handle.abort();
                    return code;
                }
            };
            match handle_rex_watch_message(msg, &mut ctx).await {
                WatchEventOutcome::Continue => {}
                WatchEventOutcome::Reconnect => {
                    handle.abort();
                    break;
                }
                WatchEventOutcome::Exit(code) => {
                    handle.abort();
                    return code;
                }
            }
        }
    }
}

async fn sleep_sse_backoff(attempt: u32, smoke: bool, smoke_deadline: Instant) {
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ u64::from(attempt);
    let delay = sse_reconnect_backoff(attempt, seed);
    if smoke {
        let now = Instant::now();
        if now >= smoke_deadline {
            return;
        }
        let remaining = smoke_deadline - now;
        tokio::time::sleep(delay.min(remaining)).await;
    } else {
        tokio::time::sleep(delay).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CliFormat, GlobalOpts};
    use pgaaf_surface_cli::{CliConfig, MemoryTokenStore};
    use pgaaf_surface_rex::RexSecretHygiene;

    #[test]
    fn rex_cursor_atomic_roundtrip_sanitization_and_corrupt_json_fail_closed() {
        let dir = std::env::temp_dir().join(format!(
            "pgaaf-rex-cursor-test-{}",
            uuid::Uuid::now_v7()
        ));
        let path = rex_cursor_path(&dir, "prod/user@1", "desk.v1");
        assert_eq!(
            path.file_name().and_then(|n| n.to_str()),
            Some("rex_cursor_prod_user_1_desk_v1.json")
        );

        // Absent file returns Ok(None).
        assert_eq!(read_rex_cursor(&path).expect("absent cursor"), None);

        // Atomic write + read round-trip.
        write_rex_cursor_atomic(&path, Some("1:0/16B3748:42")).expect("atomic write");
        assert_eq!(
            read_rex_cursor(&path).expect("read cursor"),
            Some("1:0/16B3748:42".to_string())
        );

        // Overwrite with None (cleared on resync with null latest_cursor).
        write_rex_cursor_atomic(&path, None).expect("atomic clear");
        assert_eq!(read_rex_cursor(&path).expect("read cleared cursor"), None);

        // Corrupt JSON fails closed with error (CLI exits 65).
        std::fs::write(&path, b"{not-valid-json").expect("write corrupt json");
        assert!(read_rex_cursor(&path).is_err());

        // Malformed cursor string inside valid JSON also fails closed.
        std::fs::write(&path, br#"{"last_event_id":"bad-cursor"}"#).expect("write bad cursor");
        assert!(read_rex_cursor(&path).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rex_delta_schema_filter_matches_contract_all_events() {
        let desk_batch = json!({
            "contract_id": "all",
            "count": 1,
            "events": [
                { "channel": "desk_events", "contract_id": "desk.work_item_changed", "payload": {} }
            ]
        });
        assert!(delta_matches_schema("all", "desk", "delta", &desk_batch));
        assert!(!delta_matches_schema("all", "atelier", "delta", &desk_batch));
        assert!(delta_matches_schema(
            "desk.work_item_changed",
            "atelier",
            "delta",
            &desk_batch
        ));
    }

    #[tokio::test]
    async fn rex_status_and_watch_exit_65_on_corrupt_cursor_or_invalid_last_event_id() {
        let dir = std::env::temp_dir().join(format!(
            "pgaaf-rex-exit65-test-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&dir).expect("create temp state dir");
        let cursor_path = rex_cursor_path(&dir, "default", "desk");
        std::fs::write(&cursor_path, b"{corrupt").expect("write corrupt cursor");

        let rt = CliRuntime {
            globals: GlobalOpts {
                gateway: Some("http://127.0.0.1:1".to_string()),
                profile: None,
                state_dir: Some(dir.clone()),
                no_keyring: true,
                causal_token: None,
                no_causal: false,
                output: CliFormat::Json,
                rex_osc: false,
            },
            state_dir: dir.clone(),
            profile: "default".to_string(),
            profile_cfg: pgaaf_surface_cli::ProfileConfig::default(),
            cli_config: CliConfig::default(),
            config_path: dir.join("config.json"),
            cache_path: dir.join("causal.json"),
            surface_cache_path: dir.join("surface.json"),
            base: "http://127.0.0.1:1".to_string(),
            client: reqwest::Client::new(),
            store: Box::new(MemoryTokenStore::new()),
            bearer: None,
            rex_osc: false,
            hygiene: RexSecretHygiene::from_parts(None, None),
        };

        assert_eq!(handle_rex_status(&rt, "desk").await, ExitCode::from(65));
        assert_eq!(
            handle_rex_watch(&rt, "desk", "all", Some("bad-cursor".to_string()), false).await,
            ExitCode::from(65)
        );
        assert_eq!(
            handle_rex_watch(&rt, "desk", "all", None, false).await,
            ExitCode::from(65)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rex_resume_argv_preserves_non_secret_connection_settings() {
        let argv = build_rex_resume_argv(
            "https://gw.internal:8443",
            Some("ops"),
            Some("/var/lib/pgaaf"),
            "atelier",
            "all",
            Some("1:0/42:7"),
        );
        assert_eq!(
            argv,
            vec![
                "pgaaf",
                "--gateway",
                "https://gw.internal:8443",
                "--profile",
                "ops",
                "--state-dir",
                "/var/lib/pgaaf",
                "rex",
                "watch",
                "--schema",
                "atelier",
                "--contract",
                "all",
                "--last-event-id",
                "1:0/42:7",
            ]
        );
    }
}
