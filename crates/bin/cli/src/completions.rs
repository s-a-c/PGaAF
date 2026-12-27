#![forbid(unsafe_code)]

use clap::{Args, ValueEnum};
use clap_complete::env::{Bash, CompleteEnv, Elvish, EnvCompleter, Fish, Powershell, Zsh};
use clap_complete::{Shell, generate};
use pgaaf_foundation::DiscoveryEnvelope;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub const CLI_BIN_NAME: &str = "pgaaf";

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CompletionShell {
    Bash,
    Zsh,
    Fish,
    #[value(name = "powershell")]
    PowerShell,
    Elvish,
}

impl From<CompletionShell> for Shell {
    fn from(shell: CompletionShell) -> Self {
        match shell {
            CompletionShell::Bash => Shell::Bash,
            CompletionShell::Zsh => Shell::Zsh,
            CompletionShell::Fish => Shell::Fish,
            CompletionShell::PowerShell => Shell::PowerShell,
            CompletionShell::Elvish => Shell::Elvish,
        }
    }
}

#[derive(Args, Debug, Clone)]
pub struct CompletionsArgs {
    /// Target shell for completion script generation
    pub shell: CompletionShell,
    /// Emit a clap_complete CompleteEnv registration hook that reads surface.json on Tab
    #[arg(long)]
    pub dynamic: bool,
    /// Optional local DiscoveryEnvelope JSON fixture path (skips <state_dir>/surface.json)
    #[arg(long, conflicts_with = "dynamic")]
    pub surface_json: Option<PathBuf>,
}

fn prescan_state_dir_os(args: &[OsString]) -> PathBuf {
    let mut iter = args.iter().skip(1);
    while let Some(arg) = iter.next() {
        let s = arg.to_string_lossy();
        if s == "--state-dir"
            && let Some(val) = iter.next()
        {
            return PathBuf::from(val);
        }
        if let Some(val) = s.strip_prefix("--state-dir=") {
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

fn load_optional_surface(state_dir: &Path) -> Option<DiscoveryEnvelope> {
    let raw = std::fs::read_to_string(state_dir.join("surface.json")).ok()?;
    serde_json::from_str::<DiscoveryEnvelope>(&raw).ok()
}

fn load_explicit_surface(path: &Path) -> Result<DiscoveryEnvelope, ExitCode> {
    let raw = std::fs::read_to_string(path).map_err(|err| {
        eprintln!("failed to read {}: {err}", path.display());
        ExitCode::from(66)
    })?;
    serde_json::from_str(&raw).map_err(|err| {
        eprintln!("invalid discovery envelope JSON {}: {err}", path.display());
        ExitCode::from(65)
    })
}

/// Handles `COMPLETE=<shell>` dynamic completion invocations using only local `<state_dir>/surface.json`.
/// Returns `None` when `COMPLETE` is unset, empty, or `"0"`.
pub fn try_handle_dynamic_complete_env(
    build_cmd: impl Fn(Option<&DiscoveryEnvelope>) -> clap::Command,
) -> Option<ExitCode> {
    let raw_env = std::env::var_os("COMPLETE")?;
    if raw_env.is_empty() || raw_env == "0" {
        return None;
    }

    let args: Vec<OsString> = std::env::args_os().collect();
    let state_dir = prescan_state_dir_os(&args);
    let cached = load_optional_surface(&state_dir);
    let current_dir = std::env::current_dir().ok();

    let result = CompleteEnv::with_factory(|| build_cmd(cached.as_ref()))
        .bin(CLI_BIN_NAME)
        .try_complete(args, current_dir.as_deref());

    match result {
        Ok(true) => Some(ExitCode::SUCCESS),
        Ok(false) => None,
        Err(err) => {
            eprintln!("dynamic completion failed: {err}");
            Some(ExitCode::from(64))
        }
    }
}

/// Renders a static `clap_complete` script for `shell` into a `String`.
pub fn render_static_completion(shell: CompletionShell, cmd: &mut clap::Command) -> String {
    let mut buf = Vec::new();
    generate(Shell::from(shell), cmd, CLI_BIN_NAME, &mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

/// Renders a `clap_complete::env::CompleteEnv` dynamic shell registration script for `shell`.
pub fn render_dynamic_registration(shell: CompletionShell, bin_name: &str) -> String {
    let mut buf = Vec::new();
    let completer: &dyn EnvCompleter = match shell {
        CompletionShell::Bash => &Bash,
        CompletionShell::Zsh => &Zsh,
        CompletionShell::Fish => &Fish,
        CompletionShell::PowerShell => &Powershell,
        CompletionShell::Elvish => &Elvish,
    };
    let _ = completer.write_registration("COMPLETE", bin_name, bin_name, bin_name, &mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

fn render_completions_script(
    args: &CompletionsArgs,
    state_dir: &Path,
    build_cmd: impl Fn(Option<&DiscoveryEnvelope>) -> clap::Command,
) -> Result<String, ExitCode> {
    if args.dynamic {
        return Ok(render_dynamic_registration(args.shell, CLI_BIN_NAME));
    }

    let explicit_env = match args.surface_json.as_deref() {
        Some(path) => Some(load_explicit_surface(path)?),
        None => None,
    };
    let fallback_env = if explicit_env.is_none() {
        load_optional_surface(state_dir)
    } else {
        None
    };
    let active_env = explicit_env.as_ref().or(fallback_env.as_ref());
    let mut cmd = build_cmd(active_env);
    Ok(render_static_completion(args.shell, &mut cmd))
}

/// Executes `pgaaf completions <shell> [--dynamic] [--surface-json <PATH>]`.
pub fn handle_completions(
    args: CompletionsArgs,
    state_dir: &Path,
    build_cmd: impl Fn(Option<&DiscoveryEnvelope>) -> clap::Command,
) -> ExitCode {
    let script = match render_completions_script(&args, state_dir, build_cmd) {
        Ok(s) => s,
        Err(code) => return code,
    };
    if let Err(err) = std::io::stdout().write_all(script.as_bytes()) {
        if err.kind() == std::io::ErrorKind::BrokenPipe {
            return ExitCode::SUCCESS;
        }
        eprintln!("failed to write completion script: {err}");
        return ExitCode::from(74);
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_foundation::{
        DiscoveredOperation, OperationArgSpec, TypeCatalog, TypeCatalogEntry,
    };
    use pgaaf_surface_cli::{
        STATIC_RESERVED_SUBCOMMANDS, augment_with_dynamic_subcommands_for_completion,
    };
    use serde_json::Map;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    const ALL_SHELLS: [CompletionShell; 5] = [
        CompletionShell::Bash,
        CompletionShell::Zsh,
        CompletionShell::Fish,
        CompletionShell::PowerShell,
        CompletionShell::Elvish,
    ];

    fn unique_tmp(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("pgaaf-completions-{label}-{nanos}"));
        fs::create_dir_all(&dir).expect("mkdir tmp");
        dir
    }

    fn fixture_envelope() -> DiscoveryEnvelope {
        let mut catalog = TypeCatalog::new();
        catalog.insert(
            "desk.work_status",
            TypeCatalogEntry {
                kind: "enum".into(),
                base: None,
                enum_labels: Some(vec!["open".into(), "closed".into()]),
                facets: Map::new(),
            },
        );
        DiscoveryEnvelope {
            schema_version: "3.3".into(),
            surface: "cli".into(),
            policy_epoch: 1,
            operations: vec![DiscoveredOperation {
                contract_id: "desk.create_work_item".into(),
                schema: "desk".into(),
                proc: "create_work_item".into(),
                primitive: "command".into(),
                summary: "Create work item".into(),
                args: "".into(),
                arg_specs: vec![
                    OperationArgSpec {
                        name: "idempotency_key".into(),
                        type_ref: "text".into(),
                        required: true,
                    },
                    OperationArgSpec {
                        name: "title".into(),
                        type_ref: "text".into(),
                        required: true,
                    },
                    OperationArgSpec {
                        name: "item_status".into(),
                        type_ref: "desk.work_status".into(),
                        required: false,
                    },
                ],
                returns: "runtime.strict_command_receipt_v1".into(),
                idempotent: true,
                read_only: false,
                is_resource: false,
                resource_key_columns: vec![],
                is_task: false,
                mcp_tier: "core".into(),
            }],
            type_catalog: catalog,
            error_catalog: vec![],
        }
    }

    fn test_cmd(env: Option<&DiscoveryEnvelope>) -> clap::Command {
        let root = clap::Command::new(CLI_BIN_NAME)
            .subcommand(clap::Command::new("surface"))
            .subcommand(clap::Command::new("completions"));
        match env {
            Some(e) => augment_with_dynamic_subcommands_for_completion(
                root,
                e,
                STATIC_RESERVED_SUBCOMMANDS,
            ),
            None => root,
        }
    }

    #[test]
    fn static_scripts_cover_all_five_shells_with_dynamic_subcommands() {
        let env = fixture_envelope();
        for shell in ALL_SHELLS {
            let mut cmd = test_cmd(Some(&env));
            let script = render_static_completion(shell, &mut cmd);
            assert!(
                !script.trim().is_empty(),
                "empty static completion for {shell:?}"
            );
            assert!(
                script.contains(CLI_BIN_NAME),
                "missing binary name for {shell:?}"
            );
            assert!(
                script.contains("desk"),
                "missing dynamic schema 'desk' for {shell:?}"
            );
            assert!(
                script.contains("create_work_item") || script.contains("create-work-item"),
                "missing dynamic proc for {shell:?}"
            );
        }
    }

    #[test]
    fn dynamic_registration_scripts_cover_all_five_shells() {
        for shell in ALL_SHELLS {
            let script = render_dynamic_registration(shell, CLI_BIN_NAME);
            assert!(
                !script.trim().is_empty(),
                "empty dynamic registration for {shell:?}"
            );
            assert!(
                script.contains(CLI_BIN_NAME),
                "missing binary name in dynamic script for {shell:?}"
            );
            assert!(
                script.contains("COMPLETE"),
                "missing COMPLETE env trigger in dynamic script for {shell:?}"
            );
        }
    }

    #[test]
    fn dynamic_engine_completes_from_local_surface_json_without_network() {
        let tmp = unique_tmp("dyn-engine");
        let env = fixture_envelope();
        let json = serde_json::to_string(&env).expect("serialize fixture");
        fs::write(tmp.join("surface.json"), json).expect("write surface.json");

        let cached = load_optional_surface(&tmp);
        assert!(cached.is_some());
        let mut cmd = test_cmd(cached.as_ref());

        // Complete top-level schema name
        let top = clap_complete::engine::complete(
            &mut cmd,
            vec!["pgaaf".into(), "de".into()],
            1,
            None,
        )
        .expect("complete top-level");
        assert!(top.iter().any(|c| c.get_value() == "desk"));

        // Complete nested proc name (clap_complete deduplicates name + visible_alias by id,
        // keeping the lexicographically first match "create-work-item" for prefix "create",
        // while "create_" resolves to the canonical snake_case subcommand name).
        let mut cmd = test_cmd(cached.as_ref());
        let procs = clap_complete::engine::complete(
            &mut cmd,
            vec!["pgaaf".into(), "desk".into(), "create".into()],
            2,
            None,
        )
        .expect("complete proc alias");
        assert!(procs.iter().any(|c| c.get_value() == "create-work-item"));

        let mut cmd = test_cmd(cached.as_ref());
        let snake_procs = clap_complete::engine::complete(
            &mut cmd,
            vec!["pgaaf".into(), "desk".into(), "create_".into()],
            2,
            None,
        )
        .expect("complete snake proc");
        assert!(
            snake_procs
                .iter()
                .any(|c| c.get_value() == "create_work_item")
        );

        // Complete enum flag values attached via PossibleValuesParser
        let mut cmd = test_cmd(cached.as_ref());
        let vals = clap_complete::engine::complete(
            &mut cmd,
            vec![
                "pgaaf".into(),
                "desk".into(),
                "create_work_item".into(),
                "--item-status".into(),
                "".into(),
            ],
            4,
            None,
        )
        .expect("complete enum values");
        let names: Vec<String> = vals
            .iter()
            .map(|c| c.get_value().to_string_lossy().into_owned())
            .collect();
        assert!(names.contains(&"open".to_string()));
        assert!(names.contains(&"closed".to_string()));

        // Verify CompleteEnv is a no-op when COMPLETE is unset
        if std::env::var_os("COMPLETE").is_none() {
            assert_eq!(try_handle_dynamic_complete_env(test_cmd), None);
        }

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn explicit_surface_json_fails_closed_with_66_and_65() {
        let tmp = unique_tmp("fail-closed");

        let missing = tmp.join("does-not-exist.json");
        let missing_args = CompletionsArgs {
            shell: CompletionShell::Bash,
            dynamic: false,
            surface_json: Some(missing),
        };
        assert_eq!(
            render_completions_script(&missing_args, &tmp, test_cmd),
            Err(ExitCode::from(66))
        );
        assert_eq!(
            handle_completions(missing_args, &tmp, test_cmd),
            ExitCode::from(66)
        );

        let bad = tmp.join("bad.json");
        fs::write(&bad, "{ not valid json").expect("write bad json");
        let bad_args = CompletionsArgs {
            shell: CompletionShell::Zsh,
            dynamic: false,
            surface_json: Some(bad),
        };
        assert_eq!(
            render_completions_script(&bad_args, &tmp, test_cmd),
            Err(ExitCode::from(65))
        );
        assert_eq!(
            handle_completions(bad_args, &tmp, test_cmd),
            ExitCode::from(65)
        );

        // Missing default <state_dir>/surface.json gracefully falls back to static root
        let default_args = CompletionsArgs {
            shell: CompletionShell::Fish,
            dynamic: false,
            surface_json: None,
        };
        let rendered =
            render_completions_script(&default_args, &tmp, test_cmd).expect("fallback ok");
        assert!(rendered.contains(CLI_BIN_NAME));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn powershell_value_enum_name_is_lowercase() {
        let parsed = <CompletionShell as ValueEnum>::from_str("powershell", false);
        assert_eq!(parsed, Ok(CompletionShell::PowerShell));
    }
}
