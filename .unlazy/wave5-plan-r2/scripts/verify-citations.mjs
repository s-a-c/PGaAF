#!/usr/bin/env node
// Verifies that every workspace citation the round-2 fixes wrote into the Wave 5 plan
// still resolves: the cited file exists, the cited line exists, and it holds the text
// the plan attributes to it. It also pins the dependency facts the plan relies on.
//
// usage: node verify-citations.mjs <repo-root>
// Prints one success-only marker after every assertion passes. Zero dependencies.
// Only reads files. No shell, no network.

import { existsSync, readFileSync, readdirSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

// [relative path, line, text that line must hold, what the plan cites it for]
const CITED = [
  ["crates/decisions/b3zl/src/generated/mod.rs", 6, "pub const FORMA_IR_SHA256", "Task 5 test constant value"],
  ["crates/bin/gateway/src/registry.rs", 13, "FORMA_IR_SHA256 as B3ZL_IR_SHA256", "gateway alias"],
  ["crates/bin/gateway/src/registry.rs", 41, "pub trait DomainModule", "Terms: DomainModule"],
  ["crates/bin/gateway/src/registry.rs", 154, "const COMMANDS", "desk_operator commands"],
  ["crates/bin/gateway/src/registry.rs", 157, "\"desk.reserve_slot\",", "desk_operator commands"],
  ["crates/bin/gateway/src/registry.rs", 407, "pub fn verify_atelier_revision_forma", "Declared deviations"],
  ["crates/bin/gateway/src/registry.rs", 637, "$4::text::tstzrange", "publish_release cast"],
  ["crates/bin/gateway/src/registry.rs", 765, "active_during::text, channel", "unfiltered release read (range 765-766)"],
  ["crates/bin/gateway/src/registry.rs", 766, "FROM atelier.list_releases()", "unfiltered release read (range 765-766)"],
  ["crates/bin/gateway/src/backend.rs", 192, "async fn verify_contract_roles", "Declared deviations (range starts at the attribute on 191)"],
  ["crates/bin/gateway/src/backend.rs", 221, "if !required_roles.is_empty() && !required_roles.iter().any(|r| auth.roles.contains(r)) {", "roles_allow predicate"],
  ["crates/bin/gateway/src/backend.rs", 496, "if required_roles.is_empty()", "contract filter"],
  ["crates/bin/gateway/src/backend.rs", 497, "|| required_roles.iter().any(|r| auth.roles.contains(r))", "contract filter"],
  ["crates/bin/gateway/src/lib.rs", 43, "pub pool_size: usize,", "Web SSE fan-out risk"],
  ["crates/bin/dba-ops/src/main.rs", 26, "cmd_migrate_apply(rest)", "dispatch arm"],
  ["crates/bin/dba-ops/src/main.rs", 73, "async fn cmd_migrate_apply", "migrate apply function"],
  ["crates/bin/dba-ops/src/main.rs", 88, ".filter(|u| !u.path.starts_with(\"04_migrations/\"))", "04_migrations exclusion"],
  ["crates/forma/src/bin/forma.rs", 98, "fn cmd_lint_sql", "forma lint-sql"],
  ["crates/forma/src/bin/forma.rs", 101, "lint_sql(path, &sql)", "forma lint-sql keeps multi-statement lint"],
  ["crates/forma/src/codegen_sql.rs", 96, "SET LOCAL ROLE pgaaf_migration_owner;", "Terms: generated units switch role"],
  ["crates/forma/src/codegen_sql.rs", 388, "SET LOCAL ROLE pgaaf_kernel_exec;", "Terms: generated units switch role"],
  ["crates/forma/src/ir.rs", 9, "pub const COMPILER_VERSION", "compiler-version skew"],
  ["crates/forma/src/ir.rs", 128, "pub struct SidecarDef", "Terms: Sidecar (range 127-138)"],
  ["crates/forma/src/ir.rs", 619, "fn validate_ident", "identifier class"],
  ["crates/strata/src/lib.rs", 285, "pub async fn verify_schema_hash", "occupancy probe reuse"],
  ["crates/foundation/src/lib.rs", 18, "pub const OBSERVED_TOKEN_HEADER", "Terms: causal token"],
  ["crates/foundation/src/lib.rs", 109, "pub fn default_list_query", "Terms: default_list_query"],
  ["crates/conformance/src/lib.rs", 16, "pub const DEFAULT_PRIMARY_DSN", "harness prerequisite"],
  ["crates/conformance/src/lib.rs", 27, "}", "Step 2 DSN override range ends here (16-27)"],
  ["crates/conformance/src/lib.rs", 25, "pub fn standby_dsn", "standby_dsn override"],
  ["crates/conformance/tests/tier1_axioms.rs", 386, "let op_sys_user", "SYSTEM_USER binding precedent"],
  ["crates/conformance/tests/tier1_axioms.rs", 392, "admin", "SYSTEM_USER binding precedent (statement starts here; range 392-400)"],
  ["crates/conformance/tests/tier1_axioms.rs", 394, "INSERT INTO runtime.principal_bindings", "SYSTEM_USER binding precedent"],
  ["crates/conformance/tests/wave4_consumer_apps.rs", 198, "05_b3zl_app.sql", "Wave4Env pre-applies b3zl DDL"],
  ["crates/conformance/tests/wave4_consumer_apps.rs", 1048, "fn wave4_b3zl_vocabulary_isolation_from_core", "vocabulary isolation test"],
  ["crates/surfaces/web/src/router.rs", 337, "Invalid integer for", "today's coercion message"],
  ["crates/surfaces/web/src/router.rs", 469, "struct WebSseState", "stream state"],
  ["crates/surfaces/web/src/views.rs", 8, "pub const INLINE_SCRIPT_MAX_BYTES: usize = 2_048;", "inline JS cap"],
  ["crates/surfaces/web/src/views.rs", 255, "split(',')", "today's every-comma split"],
  ["crates/surfaces/web/src/views.rs", 262, "\"p_idempotency_key\"", "idempotency key skip"],
  ["crates/surfaces/web/src/views.rs", 286, "pub fn discovered_schemas", "alphabetical nav today"],
  ["crates/surfaces/web/src/views.rs", 511, "is_boolean_sql_type(&arg.sql_type)", "form control picker"],
  ["crates/surfaces/web/src/views.rs", 516, "is_integer_sql_type(&arg.sql_type)", "form control picker"],
  ["crates/surfaces/tui/src/client.rs", 557, "async fn format_http_error", "HTTP error text format"],
  ["crates/surfaces/tui/src/lib.rs", 48, "TuiState::new(\"3.1\", 42)", "two-argument constructor call"],
  ["crates/surfaces/tui/src/lib.rs", 209, "GenericAppView::from_json_array", "three-argument test call"],
  ["crates/surfaces/tui/src/ui.rs", 307, "Constraint::Min(4)", "table constraint"],
  ["sql/kernel/01_roles_and_extensions.sql", 18, "CREATE ROLE pgaaf_migration_owner NOLOGIN", "migration owner is NOLOGIN"],
  ["sql/kernel/02_runtime_schema.sql", 67, "GRANT SELECT ON TABLE runtime.principal_bindings", "direct operator holds SELECT only"],
  ["sql/kernel/02_runtime_schema.sql", 70, "FUNCTION runtime.current_tenant_id()", "direct session reads the binding"],
  ["sql/kernel/02_runtime_schema.sql", 90, "FUNCTION runtime.current_app_instance_id()", "direct session reads the binding"],
  ["sql/kernel/02_runtime_schema.sql", 260, "CREATE TYPE runtime.primitive_kind AS ENUM", "primitive values"],
  ["sql/kernel/04_atelier_app.sql", 169, "GRANT EXECUTE ON FUNCTION atelier.get_project(uuid) TO pgaaf_gateway_role, pgaaf_direct_operator;", "atelier-dsn EXECUTE"],
  ["sql/kernel/04_atelier_app.sql", 223, "GRANT EXECUTE ON FUNCTION atelier.list_releases() TO pgaaf_gateway_role, pgaaf_direct_operator;", "atelier-dsn EXECUTE"],
  ["sql/kernel/04_atelier_app.sql", 251, "GRANT EXECUTE ON FUNCTION atelier.list_revisions(uuid) TO pgaaf_gateway_role, pgaaf_direct_operator;", "atelier-dsn EXECUTE"],
  ["sql/kernel/05_b3zl_app.sql", 8, "CREATE SCHEMA IF NOT EXISTS b3zl AUTHORIZATION pgaaf_migration_owner;", "apply role owns nothing"],
  ["sql/kernel/05_b3zl_app.sql", 14, "SET LOCAL ROLE pgaaf_migration_owner;", "apply role owns nothing"],
  ["sql/kernel/05_b3zl_app.sql", 250, "SET LOCAL ROLE pgaaf_kernel_exec;", "apply role owns nothing"],
  ["README.md", 5, "17-crate", "README crate count"],
  ["README.md", 15, "All 17", "README crate count"],
  ["README.md", 32, "16 headless", "README default-members count"],
  [".github/workflows/ci.yml", 42, "Build PG 19 + plpgsql_check image", "CI builds the harness image"],
  ["infra/pg19-harness/docker-compose.yml", 3, "postgres19-plpgsql-check:19.0-2.11.1", "compose image tag"],
];

// Text anywhere in the file: [file, text, exact number of occurrences, why].
const COUNTED = [
  ["crates/strata/src/lib.rs", "ORDER BY migration_seq DESC", 1, "newest ledger row first"],
  ["crates/conformance/src/lib.rs", "PGAAF_OPERATOR_PASSWORD", 1, "apply role password env var"],
  ["crates/forma/src/linter.rs", "use sqlparser::dialect::PostgreSqlDialect;", 1, "parser dialect already imported"],
  ["crates/forma/src/package.rs", "lint_sql(&format!(\"query.{query_name}\"), &query.sql_body)", 1, "today's sql_body context"],
  ["crates/forma/src/package.rs", "lint_check_expr(", 5, "five check-expression lint call sites before the default loop"],
];

// A line the plan does not cite any more because the claim about it was false.
// These three are the errors the citation sweep found; the gate must keep seeing them.
const NOT_ON_LINE = [
  ["crates/bin/gateway/src/registry.rs", 568, "channel", "the release SQL does not filter by channel here"],
  ["crates/bin/gateway/src/lib.rs", 42, "pool_size", "pool_size sits one line below"],
  ["sql/kernel/02_runtime_schema.sql", 259, "primitive_kind", "primitive_kind sits one line below"],
  ["crates/decisions/b3zl/src/generated/mod.rs", 6, "B3ZL_IR_SHA256", "the generated constant is FORMA_IR_SHA256"],
];

// Dependency facts the plan relies on: [file, text that must be absent, reason].
const ABSENT = [
  ["crates/bin/dba-ops/Cargo.toml", "uuid", "dba-ops has no uuid dependency before Task 5"],
  ["crates/bin/dba-ops/Cargo.toml", "decision", "dba-ops has no decision-crate dependency"],
  ["crates/forma/Cargo.toml", "regex", "is_bare_pg_type needs no regex dependency"],
  ["crates/surfaces/web/src/router.rs", "BTreeSet", "router.rs has no BTreeSet import"],
];

const SQLPARSER = ["sqlparser-0.53.0/src/parser/mod.rs", 424, "expecting_statement_delimiter && word.keyword == Keyword::END", "bare END ends the statement list"];

function countMembers(root, field) {
  const lines = readFileSync(join(root, "Cargo.toml"), "utf8").split("\n");
  const start = lines.findIndex((l) => l.startsWith(`${field} = [`));
  let count = 0;
  for (let i = start + 1; i < lines.length && !lines[i].startsWith("]"); i += 1) {
    if (/^\s*"/.test(lines[i])) count += 1;
  }
  return start >= 0 ? count : -1;
}

function locateCargoFile(relative) {
  const cargoHome = process.env.CARGO_HOME || join(homedir(), ".cargo");
  const registry = join(cargoHome, "registry", "src");
  if (!existsSync(registry)) return null;
  for (const dir of readdirSync(registry)) {
    const candidate = join(registry, dir, relative);
    if (existsSync(candidate)) return candidate;
  }
  return null;
}

function lineOf(text, n) {
  return (text.split("\n")[n - 1] ?? null);
}

function main() {
  const root = process.argv[2];
  if (!root) {
    console.error("usage: node verify-citations.mjs <repo-root>");
    process.exit(2);
  }
  const fails = [];
  let checked = 0;

  const check = ([relative, n, needle, why], file) => {
    checked += 1;
    if (!file || !existsSync(file)) {
      fails.push(`missing file for ${why}: ${relative}`);
      return;
    }
    const line = lineOf(readFileSync(file, "utf8"), n);
    if (line === null) fails.push(`${relative}:${n} is past the end of the file (${why})`);
    else if (!line.includes(needle)) fails.push(`${relative}:${n} does not hold ${JSON.stringify(needle)} (${why}): ${JSON.stringify((line ?? "").trim().slice(0, 80))}`);
  };

  const cache = new Map();
  const open = (relative) => {
    if (!cache.has(relative)) {
      const file = join(root, relative);
      cache.set(relative, existsSync(file) ? readFileSync(file, "utf8") : null);
    }
    return cache.get(relative);
  };
  const checkText = (relative, n, needle, why) => {
    checked += 1;
    const text = open(relative);
    if (text === null) {
      fails.push(`missing file: ${relative} (${why})`);
      return;
    }
    const line = lineOf(text, n);
    if (line === null) fails.push(`${relative}:${n} is past the end of the file (${why})`);
    else if (!line.includes(needle)) fails.push(`${relative}:${n} does not hold ${JSON.stringify(needle)} (${why}): ${JSON.stringify(line.trim().slice(0, 80))}`);
  };

  for (const entry of CITED) checkText(...entry);
  for (const [relative, needle, expected, why] of COUNTED) {
    checked += 1;
    const text = open(relative);
    if (text === null) {
      fails.push(`missing file: ${relative} (${why})`);
      continue;
    }
    const count = text.split(needle).length - 1;
    if (count !== expected) fails.push(`${relative} holds ${JSON.stringify(needle)} ${count} times, expected ${expected} (${why})`);
  }
  for (const [relative, n, needle, why] of NOT_ON_LINE) {
    checked += 1;
    const text = open(relative);
    const line = text === null ? null : lineOf(text, n);
    if (line === null) fails.push(`${relative}:${n} is past the end of the file (${why})`);
    else if (line.includes(needle)) fails.push(`${relative}:${n} holds ${JSON.stringify(needle)} (${why}); the plan's correction is now wrong`);
  }
  for (const [relative, needle, why] of ABSENT) {
    checked += 1;
    const text = open(relative);
    if (text === null) fails.push(`missing file: ${relative} (${why})`);
    else if (text.includes(needle)) fails.push(`${relative} holds ${JSON.stringify(needle)} (${why})`);
  }
  const sqlparserFile = locateCargoFile(SQLPARSER[0]);
  check(SQLPARSER, sqlparserFile);

  const members = countMembers(root, "members");
  const defaultMembers = countMembers(root, "default-members");
  checked += 2;
  if (members !== 19) fails.push(`workspace members: ${members}, expected 19`);
  if (defaultMembers !== 18) fails.push(`default-members: ${defaultMembers}, expected 18`);

  if (fails.length) {
    for (const f of fails) console.error("citations: " + f);
    console.error(`citation verification failed: ${fails.length} of ${checked} problem(s)`);
    process.exit(1);
  }
  console.log(
    `citation verification passed: ${checked} facts hold (${CITED.length} cited lines, ${COUNTED.length} counted texts, ` +
    `${NOT_ON_LINE.length} corrected lines, ${ABSENT.length} absence facts, sqlparser END break, workspace member counts)`,
  );
}

main();
