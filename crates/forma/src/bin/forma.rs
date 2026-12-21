#![forbid(unsafe_code)]

use pgaaf_forma::{FormaIR, FormaPackage, diff_ir, forma_ir_json_schema, lint_sql};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!(
            "usage: forma <build|check|compat|schema-export|lint-sql> [options]\n\
             \n\
             Commands:\n\
               build --manifest <forma.toml> --out <dist_dir> --rust-out <mod.rs> [--sql-bundle-out <file.sql>]\n\
               check --drift --manifest <forma.toml> --out <dist_dir> --rust-out <mod.rs> [--sql-bundle-out <file.sql>]\n\
               compat --from <v1/forma.toml> --to <v2/forma.toml> [--json] [--out <report.json>] [--fail-on-breaking]\n\
               schema-export [--out <schema.json>]\n\
               lint-sql <file.sql>"
        );
        return ExitCode::from(64);
    }

    let result = match args[0].as_str() {
        "build" => cmd_build(&args[1..]),
        "check" => cmd_check(&args[1..]),
        "compat" => cmd_compat(&args[1..]),
        "schema-export" => cmd_schema_export(&args[1..]),
        "lint-sql" => cmd_lint_sql(&args[1..]),
        other => Err(format!("unknown subcommand `{other}`")),
    };

    match result {
        Ok(msg) => {
            if !msg.is_empty() {
                println!("{msg}");
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("forma error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

fn cmd_build(args: &[String]) -> Result<String, String> {
    let manifest = PathBuf::from(flag_value(args, "--manifest").ok_or("missing --manifest")?);
    let out_dir = PathBuf::from(flag_value(args, "--out").ok_or("missing --out")?);
    let rust_out = PathBuf::from(flag_value(args, "--rust-out").ok_or("missing --rust-out")?);
    let sql_bundle = flag_value(args, "--sql-bundle-out").map(PathBuf::from);

    let pkg = FormaPackage::compile_from_manifest(&manifest).map_err(|e| e.to_string())?;
    let written = pkg
        .write_outputs(&out_dir, &rust_out, sql_bundle.as_deref())
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "forma build ok: sha256={} package_dir={}",
        pkg.manifest.package_sha256,
        written.display()
    ))
}

fn cmd_check(args: &[String]) -> Result<String, String> {
    if !args.iter().any(|a| a == "--drift") {
        return Err("check requires --drift".to_string());
    }
    let manifest = PathBuf::from(flag_value(args, "--manifest").ok_or("missing --manifest")?);
    let out_dir = PathBuf::from(flag_value(args, "--out").ok_or("missing --out")?);
    let rust_out = PathBuf::from(flag_value(args, "--rust-out").ok_or("missing --rust-out")?);
    let sql_bundle = flag_value(args, "--sql-bundle-out").map(PathBuf::from);

    let pkg = FormaPackage::compile_from_manifest(&manifest).map_err(|e| e.to_string())?;
    pkg.check_drift(&out_dir, &rust_out, sql_bundle.as_deref())
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "forma check --drift ok: sha256={} (zero drift)",
        pkg.manifest.package_sha256
    ))
}

fn cmd_compat(args: &[String]) -> Result<String, String> {
    let from_path = PathBuf::from(flag_value(args, "--from").ok_or("missing --from")?);
    let to_path = PathBuf::from(flag_value(args, "--to").ok_or("missing --to")?);
    let as_json = args.iter().any(|a| a == "--json");
    let fail_on_breaking = args.iter().any(|a| a == "--fail-on-breaking");
    let out_path = flag_value(args, "--out");

    let from_ir = FormaIR::load_from_manifest(&from_path).map_err(|e| e.to_string())?;
    from_ir.validate().map_err(|e| e.to_string())?;
    let to_ir = FormaIR::load_from_manifest(&to_path).map_err(|e| e.to_string())?;
    to_ir.validate().map_err(|e| e.to_string())?;

    let report = diff_ir(&from_ir, &to_ir).map_err(|e| e.to_string())?;
    let json = report.to_pretty_json().map_err(|e| e.to_string())?;

    if let Some(out) = &out_path {
        fs::write(out, format!("{json}\n")).map_err(|e| format!("write {out}: {e}"))?;
    }

    if fail_on_breaking && report.is_breaking() {
        if as_json {
            println!("{json}");
        }
        return Err(format!(
            "breaking compatibility changes detected for schema `{}` ({} breaking, {} expand_contract, {} non_breaking)",
            report.schema,
            report.breaking_count,
            report.expand_contract_count,
            report.non_breaking_count
        ));
    }

    if as_json {
        Ok(json)
    } else {
        Ok(format!(
            "forma compat ok: schema={} verdict={:?} rollback={:?} breaking={} expand_contract={} non_breaking={}",
            report.schema,
            report.verdict,
            report.rollback_compatibility,
            report.breaking_count,
            report.expand_contract_count,
            report.non_breaking_count
        ))
    }
}

fn cmd_schema_export(args: &[String]) -> Result<String, String> {
    let schema = serde_json::to_string_pretty(&forma_ir_json_schema())
        .map_err(|e| format!("serialize schema: {e}"))?;
    if let Some(out) = flag_value(args, "--out") {
        fs::write(&out, format!("{schema}\n")).map_err(|e| format!("write {out}: {e}"))?;
        Ok(format!("exported FormaIR JSON Schema to {out}"))
    } else {
        Ok(schema)
    }
}

fn cmd_lint_sql(args: &[String]) -> Result<String, String> {
    let path = args.first().ok_or("missing <file.sql>")?;
    let sql = fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    let violations = lint_sql(path, &sql);
    if violations.is_empty() {
        Ok(format!("forma lint-sql ok: {path} (0 violations)"))
    } else {
        let joined = violations
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n  ");
        Err(format!(
            "{} violation(s) in {path}:\n  {joined}",
            violations.len()
        ))
    }
}
