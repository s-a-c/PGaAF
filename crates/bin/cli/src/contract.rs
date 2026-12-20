use pgaaf_foundation::{
    AFTER_TOKEN_HEADER, COMMIT_TOKEN_HEADER, DiscoveryEnvelope, IDEMPOTENCY_KEY_HEADER,
    OBSERVED_TOKEN_HEADER, ProblemDetails, format_causal_token_header, parse_causal_token_header,
};
use pgaaf_surface_cli::{
    CausalTokenCache, OutputFormat, coerce_arg_value, exit_code_for_error, render_output,
};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use uuid::Uuid;

pub(crate) async fn refresh_surface_cache(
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

async fn discover_cli_envelope(
    client: &reqwest::Client,
    base: &str,
    bearer: Option<&str>,
) -> Result<DiscoveryEnvelope, (ExitCode, Option<String>)> {
    let disc_url = format!("{base}/v3/surface?surface=cli&tier=all");
    let mut disc_req = client.get(&disc_url);
    if let Some(tok) = bearer {
        disc_req = disc_req.bearer_auth(tok);
    }
    let disc_resp = disc_req.send().await.map_err(|err| {
        eprintln!("discovery request failed: {err}");
        (
            ExitCode::from(69),
            Some("DISCOVERY_REQUEST_FAILED".to_string()),
        )
    })?;
    if !disc_resp.status().is_success() {
        return Err(handle_problem_response(disc_resp).await);
    }
    disc_resp.json().await.map_err(|err| {
        eprintln!("invalid discovery envelope: {err}");
        (
            ExitCode::from(70),
            Some("INVALID_DISCOVERY_ENVELOPE".to_string()),
        )
    })
}

fn build_contract_payload(
    op: Option<&pgaaf_foundation::DiscoveredOperation>,
    type_catalog: &pgaaf_foundation::TypeCatalog,
    json_payload: Option<String>,
    args: Vec<String>,
) -> Result<Value, (ExitCode, Option<String>)> {
    let mut payload = match json_payload {
        Some(raw) => serde_json::from_str::<Value>(&raw).map_err(|err| {
            eprintln!("invalid --json payload: {err}");
            (ExitCode::from(64), Some("INVALID_JSON_PAYLOAD".to_string()))
        })?,
        None => Value::Object(Map::new()),
    };
    if let Some(obj) = payload.as_object_mut() {
        for kv in args {
            let Some((k, v)) = kv.split_once('=') else {
                eprintln!("invalid --arg '{kv}': expected key=value");
                return Err((ExitCode::from(64), Some("INVALID_ARGUMENT".to_string())));
            };
            let coerced = coerce_arg_value(op, type_catalog, k, v).map_err(|err| {
                eprintln!("invalid --arg '{k}': {}", err.problem.detail);
                (ExitCode::from(64), Some("INVALID_ARGUMENT".to_string()))
            })?;
            obj.insert(k.to_string(), coerced);
        }
    }
    Ok(payload)
}

#[allow(clippy::too_many_arguments)]
async fn execute_command_contract(
    client: &reqwest::Client,
    base: &str,
    bearer: Option<&str>,
    output_format: OutputFormat,
    profile: &str,
    cache_path: &PathBuf,
    contract_id: &str,
    payload: &Value,
    idempotency_key: Option<String>,
) -> (ExitCode, Option<String>) {
    let url = format!("{base}/v3/commands/{contract_id}");
    let idem = idempotency_key.unwrap_or_else(|| Uuid::now_v7().to_string());
    let mut req = client
        .post(&url)
        .header(IDEMPOTENCY_KEY_HEADER, idem)
        .json(payload);
    if let Some(tok) = bearer {
        req = req.bearer_auth(tok);
    }
    match req.send().await {
        Ok(resp) => {
            handle_json_response_with_code(resp, output_format, Some(cache_path), profile).await
        }
        Err(err) => {
            eprintln!("command request failed: {err}");
            (
                ExitCode::from(69),
                Some("COMMAND_REQUEST_FAILED".to_string()),
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_query_contract(
    client: &reqwest::Client,
    base: &str,
    bearer: Option<&str>,
    output_format: OutputFormat,
    profile: &str,
    causal_token_override: Option<&str>,
    no_causal: bool,
    cache_path: &PathBuf,
    contract_id: &str,
    payload: &Value,
    resource_key: Option<String>,
) -> (ExitCode, Option<String>) {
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

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_contract(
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
    let envelope = match discover_cli_envelope(client, base, bearer).await {
        Ok(env) => env,
        Err(err) => return err,
    };
    let op = envelope
        .operations
        .iter()
        .find(|o| o.contract_id == contract_id);
    let payload = match build_contract_payload(op, &envelope.type_catalog, json_payload, args) {
        Ok(p) => p,
        Err(err) => return err,
    };
    if op.is_some_and(|o| o.primitive == "command") {
        execute_command_contract(
            client,
            base,
            bearer,
            output_format,
            profile,
            cache_path,
            contract_id,
            &payload,
            idempotency_key,
        )
        .await
    } else {
        execute_query_contract(
            client,
            base,
            bearer,
            output_format,
            profile,
            causal_token_override,
            no_causal,
            cache_path,
            contract_id,
            &payload,
            resource_key,
        )
        .await
    }
}

pub(crate) async fn handle_json_response(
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

pub(crate) async fn handle_problem_response(resp: reqwest::Response) -> (ExitCode, Option<String>) {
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
