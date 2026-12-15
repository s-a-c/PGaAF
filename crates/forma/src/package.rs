use crate::codegen_rust::generate_rust_module;
use crate::codegen_sql::{GeneratedSqlUnit, bundle_core_sql, generate_sql_units};
use crate::ir::{COMPILER_VERSION, FormaError, FormaIR};
use crate::linter::{lint_check_expr, lint_sql};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestSqlUnit {
    pub order: usize,
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestRustUnit {
    #[serde(rename = "crate")]
    pub crate_path: String,
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormaManifest {
    pub forma_ir_version: String,
    pub compiler_version: String,
    pub package_sha256: String,
    pub schema: String,
    pub sql_units: Vec<ManifestSqlUnit>,
    pub rust_units: Vec<ManifestRustUnit>,
}

/// Content-addressed deterministic bundle emitted by `crates/forma` (`0508` §6.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormaPackage {
    pub manifest: FormaManifest,
    pub sql_units: Vec<GeneratedSqlUnit>,
    pub core_sql_bundle: String,
    pub rust_module: String,
}

impl FormaPackage {
    /// Parses, validates, SQL-lints, and compiles a `forma.toml` manifest (plus `models/*.toml`)
    /// into one deterministic `FormaPackage`.
    pub fn compile_from_manifest(manifest_path: &Path) -> Result<Self, FormaError> {
        let ir = FormaIR::load_from_manifest(manifest_path)?;
        Self::compile_ir(&ir)
    }

    pub fn compile_ir(ir: &FormaIR) -> Result<Self, FormaError> {
        ir.validate()?;

        // Stage 1: pure-Rust SQL 3VL + Beta-4 + dynamic EXECUTE lint across all IR SQL expressions
        let mut all_violations = Vec::new();
        for (domain_name, domain) in &ir.domains {
            all_violations.extend(lint_check_expr(
                &format!("domain.{domain_name}.check"),
                &domain.check,
            ));
        }
        for (entity_name, entity) in &ir.entities {
            for col in &entity.columns {
                if let Some(chk) = &col.check {
                    all_violations.extend(lint_check_expr(
                        &format!("entity.{entity_name}.{}.check", col.name),
                        chk,
                    ));
                }
                if let Some(virt) = &col.generated_virtual {
                    all_violations.extend(lint_check_expr(
                        &format!("entity.{entity_name}.{}.generated_virtual", col.name),
                        virt,
                    ));
                }
            }
            for sc in &entity.sidecars {
                if let Some(chk) = &sc.check {
                    all_violations.extend(lint_check_expr(
                        &format!("sidecar.{entity_name}__{}.check", sc.attribute),
                        chk,
                    ));
                }
            }
        }
        for (query_name, query) in &ir.queries {
            all_violations.extend(lint_sql(&format!("query.{query_name}"), &query.sql_body));
        }
        for (cmd_name, cmd) in &ir.commands {
            for (col_name, expr) in &cmd.set_columns {
                all_violations.extend(lint_check_expr(
                    &format!("command.{cmd_name}.set_columns.{col_name}"),
                    expr,
                ));
            }
        }
        if !all_violations.is_empty() {
            return Err(FormaError::SqlLint(all_violations));
        }

        let package_sha256 = ir.ir_sha256(COMPILER_VERSION)?;
        let sql_units = generate_sql_units(ir, &package_sha256);
        let core_sql_bundle = bundle_core_sql(&sql_units, &package_sha256);
        let rust_module = generate_rust_module(ir, &package_sha256);

        let manifest_sql_units = sql_units
            .iter()
            .map(|u| ManifestSqlUnit {
                order: u.order,
                path: u.path.clone(),
                sha256: sha256_hex(u.content.as_bytes()),
            })
            .collect();

        let manifest_rust_units = vec![ManifestRustUnit {
            crate_path: ir.package.rust_crate.clone(),
            path: "src/generated/mod.rs".to_string(),
            sha256: sha256_hex(rust_module.as_bytes()),
        }];

        let manifest = FormaManifest {
            forma_ir_version: ir.package.forma_ir_version.clone(),
            compiler_version: COMPILER_VERSION.to_string(),
            package_sha256,
            schema: ir.package.schema.clone(),
            sql_units: manifest_sql_units,
            rust_units: manifest_rust_units,
        };

        Ok(Self {
            manifest,
            sql_units,
            core_sql_bundle,
            rust_module,
        })
    }

    /// Writes `forma/dist/<package_sha256>/`, committed Rust output, and optional SQL bundle.
    pub fn write_outputs(
        &self,
        dist_root: &Path,
        rust_out: &Path,
        sql_bundle_out: Option<&Path>,
    ) -> Result<PathBuf, FormaError> {
        let pkg_dir = dist_root.join(&self.manifest.package_sha256);
        fs::create_dir_all(&pkg_dir)
            .map_err(|e| FormaError::Io(format!("create_dir_all {}: {e}", pkg_dir.display())))?;

        for unit in &self.sql_units {
            let dest = pkg_dir.join(&unit.path);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    FormaError::Io(format!("create_dir_all {}: {e}", parent.display()))
                })?;
            }
            fs::write(&dest, &unit.content)
                .map_err(|e| FormaError::Io(format!("write {}: {e}", dest.display())))?;
        }

        let rust_dist = pkg_dir.join("rust").join("generated.rs");
        if let Some(parent) = rust_dist.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                FormaError::Io(format!("create_dir_all {}: {e}", parent.display()))
            })?;
        }
        fs::write(&rust_dist, &self.rust_module)
            .map_err(|e| FormaError::Io(format!("write {}: {e}", rust_dist.display())))?;

        let manifest_json = serde_json::to_string_pretty(&self.manifest)
            .map_err(|e| FormaError::Validation(format!("serialize manifest: {e}")))?;
        let manifest_path = pkg_dir.join("manifest.json");
        fs::write(&manifest_path, format!("{manifest_json}\n"))
            .map_err(|e| FormaError::Io(format!("write {}: {e}", manifest_path.display())))?;

        if let Some(parent) = rust_out.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                FormaError::Io(format!("create_dir_all {}: {e}", parent.display()))
            })?;
        }
        fs::write(rust_out, &self.rust_module)
            .map_err(|e| FormaError::Io(format!("write {}: {e}", rust_out.display())))?;

        if let Some(bundle_path) = sql_bundle_out {
            if let Some(parent) = bundle_path.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    FormaError::Io(format!("create_dir_all {}: {e}", parent.display()))
                })?;
            }
            fs::write(bundle_path, &self.core_sql_bundle)
                .map_err(|e| FormaError::Io(format!("write {}: {e}", bundle_path.display())))?;
        }

        Ok(pkg_dir)
    }

    /// Verifies zero byte drift between compiled outputs and on-disk package, Rust file, and optional SQL bundle (`0508` §4.2).
    pub fn check_drift(
        &self,
        dist_root: &Path,
        rust_out: &Path,
        sql_bundle_out: Option<&Path>,
    ) -> Result<(), FormaError> {
        let pkg_dir = dist_root.join(&self.manifest.package_sha256);
        let manifest_path = pkg_dir.join("manifest.json");
        let expected_manifest = format!(
            "{}\n",
            serde_json::to_string_pretty(&self.manifest)
                .map_err(|e| FormaError::Validation(format!("serialize manifest: {e}")))?
        );
        check_file_exact(&manifest_path, &expected_manifest)?;

        for unit in &self.sql_units {
            check_file_exact(&pkg_dir.join(&unit.path), &unit.content)?;
        }

        check_file_exact(&pkg_dir.join("rust").join("generated.rs"), &self.rust_module)?;
        check_file_exact(rust_out, &self.rust_module)?;

        if let Some(bundle_path) = sql_bundle_out {
            check_file_exact(bundle_path, &self.core_sql_bundle)?;
        }

        Ok(())
    }
}

fn check_file_exact(path: &Path, expected: &str) -> Result<(), FormaError> {
    let actual = fs::read_to_string(path).map_err(|e| {
        FormaError::Drift(format!(
            "missing or unreadable generated artifact {}: {e}",
            path.display()
        ))
    })?;
    if actual != expected {
        return Err(FormaError::Drift(format!(
            "artifact {} does not match compiled FormaIR output (expected sha256 {}, found {})",
            path.display(),
            sha256_hex(expected.as_bytes()),
            sha256_hex(actual.as_bytes()),
        )));
    }
    Ok(())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}
