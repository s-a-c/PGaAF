use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::RexError;

pub const OSC_7501_PREFIX: &str = "\x1b]7501;";
pub const OSC_7577_PREFIX: &str = "\x1b]7577;";
pub const OSC_ST: &str = "\x1b\\";
pub const DEFAULT_APP_NAME: &str = "pgaaf";

/// Typed program status states for Rex OSC 7501 (`0322` §4.1, `0532` §4.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RexStatusState {
    Idle,
    Working,
    Blocked,
    Done,
    Error,
    Clear,
}

impl RexStatusState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Blocked => "blocked",
            Self::Done => "done",
            Self::Error => "error",
            Self::Clear => "clear",
        }
    }
}

/// Optional status sub-kind for Rex OSC 7501 (`0322` §4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RexStatusKind {
    Auth,
    Permission,
    Question,
}

impl RexStatusKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auth => "auth",
            Self::Permission => "permission",
            Self::Question => "question",
        }
    }
}

/// Structured OSC 7501 program-status frame (`\x1b]7501;key=value:...\x1b\\`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Osc7501Frame {
    pub state: RexStatusState,
    pub kind: Option<RexStatusKind>,
    pub app: String,
    pub msg: Option<String>,
}

impl Osc7501Frame {
    pub fn new(state: RexStatusState) -> Self {
        Self {
            state,
            kind: None,
            app: DEFAULT_APP_NAME.to_string(),
            msg: None,
        }
    }

    pub fn idle() -> Self {
        Self::new(RexStatusState::Idle)
    }

    pub fn working(contract_id: impl Into<String>) -> Self {
        Self::new(RexStatusState::Working).with_msg(contract_id)
    }

    pub fn conflict(entity_key: impl AsRef<str>) -> Self {
        Self::new(RexStatusState::Blocked)
            .with_kind(RexStatusKind::Question)
            .with_msg(format!("conflict:{}", entity_key.as_ref()))
    }

    pub fn revoked(policy_epoch: i64) -> Self {
        Self::new(RexStatusState::Blocked)
            .with_kind(RexStatusKind::Auth)
            .with_msg(format!("revoked:epoch={policy_epoch}"))
    }

    pub fn blocked_auth(login_hint: impl Into<String>) -> Self {
        Self::new(RexStatusState::Blocked)
            .with_kind(RexStatusKind::Auth)
            .with_msg(login_hint)
    }

    pub fn done() -> Self {
        Self::new(RexStatusState::Done)
    }

    pub fn error(error_code: impl Into<String>) -> Self {
        Self::new(RexStatusState::Error).with_msg(error_code)
    }

    pub fn clear() -> Self {
        Self::new(RexStatusState::Clear)
    }

    pub fn with_kind(mut self, kind: RexStatusKind) -> Self {
        self.kind = Some(kind);
        self
    }

    pub fn with_app(mut self, app: impl Into<String>) -> Self {
        self.app = app.into();
        self
    }

    pub fn with_msg(mut self, msg: impl Into<String>) -> Self {
        self.msg = Some(msg.into());
        self
    }

    /// Encodes the OSC 7501 frame terminated with ST (`\x1b\\`).
    ///
    /// Strips raw ESC (`\x1b`), BEL (`\x07`), and NUL (`\x00`) from `msg` before
    /// Base64-encoding it so untrusted message bytes cannot inject terminal escapes.
    pub fn encode(&self) -> Result<String, RexError> {
        validate_osc_token_value("app", &self.app)?;

        let mut parts = Vec::with_capacity(4);
        parts.push(format!("state={}", self.state.as_str()));
        if let Some(kind) = self.kind {
            parts.push(format!("kind={}", kind.as_str()));
        }
        parts.push(format!("app={}", self.app));
        if let Some(msg) = &self.msg {
            let sanitized = sanitize_osc_message(msg);
            let encoded = BASE64_STANDARD.encode(sanitized.as_bytes());
            parts.push(format!("msg={encoded}"));
        }

        Ok(format!("{OSC_7501_PREFIX}{}{OSC_ST}", parts.join(":")))
    }
}

/// Sanitize a message before Base64-encoding for OSC 7501 `msg` by stripping
/// raw ESC (`\x1b`), BEL (`\x07`), and NUL (`\x00`).
pub fn sanitize_osc_message(input: &str) -> String {
    input
        .chars()
        .filter(|&c| c != '\x1b' && c != '\x07' && c != '\0')
        .collect()
}

fn validate_osc_token_value(field: &str, value: &str) -> Result<(), RexError> {
    if value.is_empty() {
        return Err(RexError::InvalidInput(format!("{field} must not be empty")));
    }
    if !value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(RexError::InvalidInput(format!(
            "{field} contains forbidden OSC characters"
        )));
    }
    Ok(())
}

/// Structured resume metadata payload for Rex OSC 7577 (`0322` §4.1, `0532` §4.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Osc7577ResumePayload {
    pub cwd: String,
    pub argv: Vec<String>,
    pub intent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_event_id: Option<String>,
}

/// Computes the hex-encoded SHA-256 MAC over `payload` + `token` (`0322` §4.1).
pub fn compute_osc7577_mac(payload: &str, token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    hasher.update(token.as_bytes());
    let digest = hasher.finalize();
    hex_encode(&digest)
}

/// Constant-time byte slice comparison used for MAC verification.
pub fn constant_time_eq(lhs: &[u8], rhs: &[u8]) -> bool {
    if lhs.len() != rhs.len() {
        return false;
    }
    let diff = lhs
        .iter()
        .zip(rhs.iter())
        .fold(0u8, |acc, (&a, &b)| acc | (a ^ b));
    std::hint::black_box(diff) == 0
}

/// Encodes an authenticated OSC 7577 resume frame:
/// `\x1b]7577;mac=<sha256_hex>:payload=<base64(payload)>\x1b\\`.
pub fn encode_osc7577_frame(payload: &str, token: &str) -> Result<String, RexError> {
    if token.is_empty() {
        return Err(RexError::MissingToken);
    }
    let mac = compute_osc7577_mac(payload, token);
    let encoded_payload = BASE64_STANDARD.encode(payload.as_bytes());
    Ok(format!(
        "{OSC_7577_PREFIX}mac={mac}:payload={encoded_payload}{OSC_ST}"
    ))
}

/// Verifies an OSC 7577 resume frame against `token` using constant-time MAC comparison,
/// returning the authenticated raw payload string on success.
pub fn verify_osc7577_frame(frame: &str, token: &str) -> Result<String, RexError> {
    if token.is_empty() {
        return Err(RexError::MissingToken);
    }
    let body = frame
        .strip_prefix(OSC_7577_PREFIX)
        .and_then(|s| s.strip_suffix(OSC_ST))
        .ok_or_else(|| RexError::InvalidFrame("missing OSC 7577 prefix or ST terminator".into()))?;

    let mut mac_hex: Option<&str> = None;
    let mut payload_b64: Option<&str> = None;

    for part in body.split(':') {
        let Some((k, v)) = part.split_once('=') else {
            return Err(RexError::InvalidFrame(format!(
                "malformed OSC 7577 key=value segment: {part}"
            )));
        };
        match k {
            "mac" => mac_hex = Some(v),
            "payload" => payload_b64 = Some(v),
            _ => {
                return Err(RexError::InvalidFrame(format!(
                    "unexpected OSC 7577 key: {k}"
                )));
            }
        }
    }

    let provided_mac =
        mac_hex.ok_or_else(|| RexError::InvalidFrame("missing mac field".into()))?;
    let encoded_payload =
        payload_b64.ok_or_else(|| RexError::InvalidFrame("missing payload field".into()))?;

    let raw_bytes = BASE64_STANDARD
        .decode(encoded_payload.as_bytes())
        .map_err(|err| RexError::InvalidFrame(format!("invalid base64 payload: {err}")))?;
    let payload = String::from_utf8(raw_bytes)
        .map_err(|err| RexError::InvalidFrame(format!("non-UTF-8 payload: {err}")))?;

    let expected_mac = compute_osc7577_mac(&payload, token);
    if !constant_time_eq(provided_mac.as_bytes(), expected_mac.as_bytes()) {
        return Err(RexError::InvalidMac);
    }

    Ok(payload)
}

/// Serializes and signs an [`Osc7577ResumePayload`] into an OSC 7577 wire frame.
pub fn encode_osc7577_resume(
    resume: &Osc7577ResumePayload,
    token: &str,
) -> Result<String, RexError> {
    let payload = serde_json::to_string(resume)
        .map_err(|err| RexError::InvalidInput(format!("failed to serialize resume payload: {err}")))?;
    encode_osc7577_frame(&payload, token)
}

/// Verifies an OSC 7577 wire frame and deserializes the authenticated [`Osc7577ResumePayload`].
pub fn verify_osc7577_resume(
    frame: &str,
    token: &str,
) -> Result<Osc7577ResumePayload, RexError> {
    let payload = verify_osc7577_frame(frame, token)?;
    serde_json::from_str(&payload)
        .map_err(|err| RexError::InvalidFrame(format!("invalid resume JSON payload: {err}")))
}

pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
