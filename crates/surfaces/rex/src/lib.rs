#![deny(unsafe_code)]

pub mod hygiene;
pub mod lua;
pub mod osc;

use pgaaf_foundation::SurfaceEnvelope;
use std::fmt;

pub use hygiene::{
    OSC7577_TOKEN_ENV, PGAAF_OAUTH_BEARER_ENV, PGPASSWORD_ENV, RexSecretHygiene, SCRUBBED_ENV_VARS,
};
pub use lua::{emit_lua, emit_lua_sha256, escape_lua_string};
pub use osc::{
    DEFAULT_APP_NAME, OSC_7501_PREFIX, OSC_7577_PREFIX, OSC_ST, Osc7501Frame, Osc7577ResumePayload,
    RexStatusKind, RexStatusState, compute_osc7577_mac, constant_time_eq, encode_osc7577_frame,
    encode_osc7577_resume, sanitize_osc_message, verify_osc7577_frame, verify_osc7577_resume,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RexError {
    InvalidInput(String),
    MissingToken,
    InvalidMac,
    InvalidFrame(String),
}

impl fmt::Display for RexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(msg) => write!(f, "invalid rex input: {msg}"),
            Self::MissingToken => write!(f, "missing OSC7577_TOKEN for MAC authentication"),
            Self::InvalidMac => write!(f, "OSC 7577 SHA-256 MAC verification failed"),
            Self::InvalidFrame(msg) => write!(f, "invalid OSC frame: {msg}"),
        }
    }
}

impl std::error::Error for RexError {}

pub fn surface_id() -> &'static str {
    "rex"
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.targets(surface_id())
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
    use pgaaf_foundation::{DiscoveredOperation, DiscoveryEnvelope};
    use std::ffi::OsStr;

    fn sample_operation(contract_id: &str, primitive: &str) -> DiscoveredOperation {
        DiscoveredOperation {
            contract_id: contract_id.to_string(),
            schema: "desk".to_string(),
            proc: contract_id
                .split('.')
                .next_back()
                .unwrap_or(contract_id)
                .to_string(),
            primitive: primitive.to_string(),
            summary: format!("Operation {contract_id}"),
            args: "{}".to_string(),
            arg_specs: Vec::new(),
            returns: "jsonb".to_string(),
            idempotent: primitive == "command",
            read_only: primitive != "command",
            is_resource: false,
            resource_key_columns: Vec::new(),
            is_task: false,
            mcp_tier: "core".to_string(),
        }
    }

    fn sample_ledgerdesk_envelope() -> DiscoveryEnvelope {
        DiscoveryEnvelope {
            schema_version: "3.2".to_string(),
            surface: "rex".to_string(),
            policy_epoch: 1,
            operations: vec![
                sample_operation("desk.list_work_items", "query"),
                sample_operation("desk.create_work_item", "command"),
                sample_operation("desk.assign_work_item", "command"),
            ],
            type_catalog: pgaaf_foundation::TypeCatalog::default(),
            error_catalog: Vec::new(),
        }
    }

    #[test]
    fn osc_7501_formats_all_six_states_conflict_revoked_base64_msg_and_st() {
        let idle = Osc7501Frame::idle().encode().expect("idle frame");
        assert_eq!(idle, "\x1b]7501;state=idle:app=pgaaf\x1b\\");

        let working = Osc7501Frame::working("desk.create_work_item")
            .encode()
            .expect("working frame");
        assert_eq!(
            working,
            format!(
                "\x1b]7501;state=working:app=pgaaf:msg={}\x1b\\",
                BASE64_STANDARD.encode("desk.create_work_item")
            )
        );

        let conflict = Osc7501Frame::conflict("desk.work_item:01900000-0000-7000-8000-000000000001")
            .encode()
            .expect("conflict frame");
        assert_eq!(
            conflict,
            format!(
                "\x1b]7501;state=blocked:kind=question:app=pgaaf:msg={}\x1b\\",
                BASE64_STANDARD.encode("conflict:desk.work_item:01900000-0000-7000-8000-000000000001")
            )
        );

        let revoked = Osc7501Frame::revoked(7).encode().expect("revoked frame");
        assert_eq!(
            revoked,
            format!(
                "\x1b]7501;state=blocked:kind=auth:app=pgaaf:msg={}\x1b\\",
                BASE64_STANDARD.encode("revoked:epoch=7")
            )
        );

        let blocked = Osc7501Frame::blocked_auth("https://auth.local/device?code=ABCD")
            .encode()
            .expect("blocked auth frame");
        assert_eq!(
            blocked,
            format!(
                "\x1b]7501;state=blocked:kind=auth:app=pgaaf:msg={}\x1b\\",
                BASE64_STANDARD.encode("https://auth.local/device?code=ABCD")
            )
        );

        let done = Osc7501Frame::done().encode().expect("done frame");
        assert_eq!(done, "\x1b]7501;state=done:app=pgaaf\x1b\\");

        let error = Osc7501Frame::error("ERR_POLICY_EPOCH_STALE")
            .encode()
            .expect("error frame");
        assert_eq!(
            error,
            format!(
                "\x1b]7501;state=error:app=pgaaf:msg={}\x1b\\",
                BASE64_STANDARD.encode("ERR_POLICY_EPOCH_STALE")
            )
        );

        let clear = Osc7501Frame::clear().encode().expect("clear frame");
        assert_eq!(clear, "\x1b]7501;state=clear:app=pgaaf\x1b\\");

        // Verify raw ESC, BEL, and NUL are stripped before base64 encoding.
        let dirty = Osc7501Frame::working("bad\x1b]0;pwn\x07\0ok")
            .encode()
            .expect("sanitized frame");
        assert!(!dirty.strip_prefix(OSC_7501_PREFIX).unwrap().strip_suffix(OSC_ST).unwrap().contains('\x1b'));
        assert!(!dirty.contains('\x07'));
        assert!(!dirty.contains('\0'));
        assert_eq!(
            dirty,
            format!(
                "\x1b]7501;state=working:app=pgaaf:msg={}\x1b\\",
                BASE64_STANDARD.encode("bad]0;pwnok")
            )
        );

        // Forbidden app characters must be rejected.
        assert!(Osc7501Frame::done().with_app("bad:app").encode().is_err());
        assert!(Osc7501Frame::done().with_app("").encode().is_err());
    }

    #[test]
    fn osc_7577_sha256_mac_signs_verifies_and_rejects_tampering() {
        let token = "test-pane-secret-token-0123456789abcdef";
        let resume = Osc7577ResumePayload {
            cwd: "/workspace/ledgerdesk".to_string(),
            argv: vec![
                "pgaaf".to_string(),
                "run".to_string(),
                "desk.list_work_items".to_string(),
            ],
            intent: "resume".to_string(),
            schema: Some("desk".to_string()),
            last_event_id: Some("1:0/16B3748:42".to_string()),
        };

        let frame = encode_osc7577_resume(&resume, token).expect("signed OSC 7577 frame");
        assert!(frame.starts_with(OSC_7577_PREFIX));
        assert!(frame.ends_with(OSC_ST));

        let verified = verify_osc7577_resume(&frame, token).expect("valid MAC");
        assert_eq!(verified, resume);

        // Optional fields omit cleanly when None and round-trip identically.
        let minimal_resume = Osc7577ResumePayload {
            cwd: "/workspace/ledgerdesk".to_string(),
            argv: vec!["pgaaf".to_string(), "rex".to_string(), "watch".to_string()],
            intent: "rex-live-pane".to_string(),
            schema: None,
            last_event_id: None,
        };
        let minimal_json = serde_json::to_string(&minimal_resume).expect("serialize minimal");
        assert!(!minimal_json.contains("schema"));
        assert!(!minimal_json.contains("last_event_id"));
        let minimal_frame =
            encode_osc7577_resume(&minimal_resume, token).expect("signed minimal frame");
        assert_eq!(
            verify_osc7577_resume(&minimal_frame, token).expect("verify minimal"),
            minimal_resume
        );

        // Wrong token must fail with InvalidMac.
        assert_eq!(
            verify_osc7577_resume(&frame, "wrong-token"),
            Err(RexError::InvalidMac)
        );

        // Tampered payload must fail with InvalidMac.
        let tampered_payload = BASE64_STANDARD.encode(r#"{"cwd":"/etc","argv":["sh"],"intent":"resume"}"#);
        let mac_part = frame
            .strip_prefix(OSC_7577_PREFIX)
            .unwrap()
            .split(':')
            .next()
            .unwrap();
        let tampered_frame = format!("{OSC_7577_PREFIX}{mac_part}:payload={tampered_payload}{OSC_ST}");
        assert_eq!(
            verify_osc7577_frame(&tampered_frame, token),
            Err(RexError::InvalidMac)
        );

        // Empty token must fail with MissingToken.
        assert_eq!(
            encode_osc7577_frame("payload", ""),
            Err(RexError::MissingToken)
        );
        assert_eq!(
            verify_osc7577_frame(&frame, ""),
            Err(RexError::MissingToken)
        );
    }

    #[test]
    fn sanitized_command_strips_secrets_from_child_process_environment() {
        let mut cmd = RexSecretHygiene::sanitized_command("sh");
        let env_entries: Vec<(&OsStr, Option<&OsStr>)> = cmd.get_envs().collect();
        for key in SCRUBBED_ENV_VARS {
            assert!(
                env_entries.contains(&(OsStr::new(key), None)),
                "sanitized_command must explicitly env_remove {key}"
            );
        }

        let output = cmd
            .arg("-c")
            .arg(r#"printf "%s|%s|%s" "$OSC7577_TOKEN" "$PGAAF_OAUTH_BEARER" "$PGPASSWORD""#)
            .output()
            .expect("spawn sanitized sh child process");
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "||",
            "child process must observe empty OSC7577_TOKEN, PGAAF_OAUTH_BEARER, and PGPASSWORD"
        );
    }

    #[test]
    fn hygiene_debug_redacts_secret_values() {
        let hygiene = RexSecretHygiene::from_parts(
            Some("super-secret-osc-token".to_string()),
            Some("super-secret-oauth-bearer".to_string()),
        );
        assert_eq!(hygiene.osc7577_token(), Some("super-secret-osc-token"));
        assert_eq!(hygiene.oauth_bearer(), Some("super-secret-oauth-bearer"));

        let debug = format!("{hygiene:?}");
        assert!(!debug.contains("super-secret-osc-token"));
        assert!(!debug.contains("super-secret-oauth-bearer"));
        assert!(debug.contains("<redacted>"));
    }

    #[test]
    fn emit_lua_golden_sha256_determinism_and_pure_rust_ast_validation() {
        let env1 = sample_ledgerdesk_envelope();
        let mut env2 = env1.clone();
        env2.operations.reverse();

        let (lua1, sha1) = emit_lua_sha256(&env1).expect("emit_lua env1");
        let (lua2, sha2) = emit_lua_sha256(&env2).expect("emit_lua env2");

        // Order-independent deterministic output and identical SHA-256 digest.
        assert_eq!(lua1, lua2);
        assert_eq!(sha1, sha2);

        let expected_lua = concat!(
            "-- @generated by crates/surfaces/rex — DO NOT EDIT.\n",
            "local pgaaf = {\n",
            "  schema_version = \"3.2\",\n",
            "  policy_epoch = 1,\n",
            "  contracts = {\n",
            "    [\"desk.assign_work_item\"] = { kind = \"command\", argv = { \"pgaaf\", \"run\", \"desk.assign_work_item\", \"--format\", \"json\" } },\n",
            "    [\"desk.create_work_item\"] = { kind = \"command\", argv = { \"pgaaf\", \"run\", \"desk.create_work_item\", \"--format\", \"json\" } },\n",
            "    [\"desk.list_work_items\"] = { kind = \"query\", argv = { \"pgaaf\", \"run\", \"desk.list_work_items\", \"--format\", \"json\" } },\n",
            "  },\n",
            "  live_pane = {\n",
            "    hooks = {\n",
            "      program_status_changed = \"pgaaf_live_pane_status\",\n",
            "    },\n",
            "    states = {\n",
            "      conflict = { badge = \"CONFLICT\", kind = \"question\", osc7501 = \"blocked\" },\n",
            "      done = { badge = \"DONE\", osc7501 = \"done\" },\n",
            "      error = { badge = \"ERROR\", osc7501 = \"error\" },\n",
            "      idle = { badge = \"IDLE\", osc7501 = \"idle\" },\n",
            "      revoked = { badge = \"REVOKED\", kind = \"auth\", osc7501 = \"blocked\" },\n",
            "      working = { badge = \"WORKING\", osc7501 = \"working\" },\n",
            "    },\n",
            "    status_argv = { \"pgaaf\", \"rex\", \"status\", \"--format\", \"json\" },\n",
            "    watch_argv = { \"pgaaf\", \"rex\", \"watch\", \"--contract\", \"all\" },\n",
            "  },\n",
            "}\n",
            "return pgaaf\n",
        );
        assert_eq!(lua1, expected_lua);
        assert_eq!(
            sha1,
            "06accf3d31410764b3ea73def9a89b60e722a949c636e3393ee28f6f7beca304"
        );

        // Pure-Rust Lua AST syntax check (zero C Lua / mlua).
        let parser = luaparse_rs::Parser::<luaparse_rs::Lua54>::new(&lua1)
            .expect("lexer must tokenize emitted init.lua");
        let ast = parser
            .parse()
            .expect("emitted init.lua must parse as valid Lua 5.4");
        assert_eq!(
            ast.block.statements.len(),
            2,
            "parsed Lua AST must contain exactly `local pgaaf = ...` and `return pgaaf`"
        );
    }

    #[test]
    fn emit_lua_adversarial_escape_and_injection_fuzz() {
        let adversarial_inputs = [
            "desk.inject]]os.execute('id')--[[",
            "desk.nul\0byte\x00123",
            "desk.esc\x1b]7501;state=error\x1b\\x",
            "desk.newline\nreturn os.exit(1)\r\t",
            "desk.quotes\"and'and\\backslash",
            "desk.combo\\\"']]\0\x1b\x07\n--[[comment]]",
        ];

        let ops: Vec<DiscoveredOperation> = adversarial_inputs
            .iter()
            .map(|id| sample_operation(id, "command\"';\n]]"))
            .collect();

        let env = DiscoveryEnvelope {
            schema_version: "3.2\n]]\"\\".to_string(),
            surface: "rex".to_string(),
            policy_epoch: 42,
            operations: ops,
            type_catalog: pgaaf_foundation::TypeCatalog::default(),
            error_catalog: Vec::new(),
        };

        let lua = emit_lua(&env).expect("adversarial envelope must emit safely");
        assert!(!lua.contains('\0'), "emitted Lua must never contain raw NUL");
        assert!(
            !lua.contains('\x1b'),
            "emitted Lua must never contain raw ESC"
        );
        assert!(
            !lua.contains('\x07'),
            "emitted Lua must never contain raw BEL"
        );

        // Must still parse cleanly as a single local table assignment + return statement
        // with ZERO injected statements!
        let parser = luaparse_rs::Parser::<luaparse_rs::Lua54>::new(&lua)
            .expect("adversarial escaped Lua must tokenize cleanly");
        let ast = parser
            .parse()
            .expect("adversarial escaped Lua must parse cleanly without syntax breakage");
        assert_eq!(
            ast.block.statements.len(),
            2,
            "adversarial input must NOT inject extra Lua statements (only local + return)"
        );
    }
}
