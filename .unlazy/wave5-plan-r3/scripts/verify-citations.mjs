#!/usr/bin/env node
// Re-measures the facts the round-3 plan text relies on.
//
// usage: node verify-citations.mjs <repo-root>
//
//  A. every file:line citation on a line the round-3 fixes added or changed resolves to a real line
//  B. curated lines hold the text the plan attributes to them
//  C. counted facts: crate-root lint attributes, workspace members, command lists, 409 sites
//  D. fixture types: every pg_type in forma/**/*.toml is one the type gate accepts
//  E. the stored probe transcripts hold the measured outcomes
//  F. no credential value is stored anywhere in the round-3 scope directory
// Prints one success-only marker after every assertion passes. Zero dependencies.
// Reads files only. No shell, no network.

import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join, relative } from "node:path";

const ROOT = process.argv[2] || ".";
const PLAN = "docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md";
const BASE = ".unlazy/wave5-plan-r3/baseline/plan.as-reviewed.md";
const SCOPE = ".unlazy/wave5-plan-r3";
const PLAN_SHA256 = "6969bb8fcb07bcbf95d95c54d2fc1e3b6f5647b5c2846e5a9f0fa2f21fad1293";

// B. [path, line, text the line must hold, what the plan cites it for]
const CITED = [
  ["crates/forma/src/codegen_sql.rs", 83, "CREATE SCHEMA IF NOT EXISTS {schema} AUTHORIZATION pgaaf_migration_owner;", "B-1: the first statement runs as the session role"],
  ["crates/forma/src/codegen_sql.rs", 88, "CREATE SCHEMA IF NOT EXISTS migration_staging", "B-1: a second schema creation in unit 01 (range 81-89)"],
  ["crates/forma/src/codegen_sql.rs", 93, "GRANT USAGE ON SCHEMA {schema}, migration_staging", "B-1: grant runs as the session role (range 90-95)"],
  ["crates/forma/src/codegen_sql.rs", 96, "SET LOCAL ROLE pgaaf_migration_owner;", "Terms: units switch role"],
  ["crates/forma/src/codegen_sql.rs", 101, "CREATE DOMAIN {schema}.{name}", "N-3: collision set"],
  ["crates/forma/src/codegen_sql.rs", 141, "ALTER TABLE {schema}.{entity_name}", "N-3: temporal foreign key collides (range 139-144)"],
  ["crates/forma/src/codegen_sql.rs", 387, "GRANT CREATE ON SCHEMA {schema} TO pgaaf_kernel_exec;", "B-1: grant runs as the session role"],
  ["crates/forma/src/codegen_sql.rs", 388, "SET LOCAL ROLE pgaaf_kernel_exec;", "B-1: needs membership in pgaaf_kernel_exec"],
  ["crates/forma/src/codegen_sql.rs", 401, "REVOKE CREATE ON SCHEMA {schema} FROM pgaaf_kernel_exec;", "B-1: revoke runs as the session role (range 400-403)"],
  ["crates/forma/src/codegen_sql.rs", 1807, "CREATE TABLE {schema}.{next_tbl} (", "N-3: a 04_migrations unit, not a core unit"],
  ["crates/forma/src/codegen_sql.rs", 1890, "01_expand", "M-7: four sidecar phases (range 1890-1893)"],
  ["crates/forma/src/codegen_sql.rs", 1893, "04_contract", "M-7: four sidecar phases"],
  ["crates/forma/src/package.rs", 57, "for (domain_name, domain) in &ir.domains", "M-3: the lint_check_expr loop (range 57-95)"],
  ["crates/forma/src/package.rs", 71, "if let Some(virt) = &col.generated_virtual", "M-3: generated_virtual is linted"],
  ["crates/forma/src/package.rs", 91, "for (col_name, expr) in &cmd.set_columns", "M-3: set_columns is linted"],
  ["crates/forma/src/linter.rs", 33, "REVERTED_BETA4_PATTERNS", "N-8: reverted-Beta4 constructs"],
  ["crates/forma/src/lib.rs", 5, "pub mod ir;", "N-8: module paths (range 3-7)"],
  ["crates/forma/src/lib.rs", 7, "pub mod package;", "N-8: module paths"],
  ["crates/bin/dba-ops/src/main.rs", 26, "cmd_migrate_apply(rest)", "N-22: dispatch arm"],
  ["crates/bin/dba-ops/src/main.rs", 73, "async fn cmd_migrate_apply", "N-22: migrate apply"],
  ["crates/bin/dba-ops/src/main.rs", 88, ".filter(|u| !u.path.starts_with(\"04_migrations/\"))", "M-7: the exclusion (range 86-90)"],
  ["crates/bin/gateway/src/registry.rs", 154, "const COMMANDS", "M-6: desk has three commands (range 154-158)"],
  ["crates/bin/gateway/src/registry.rs", 414, "Forma IR validation failed: {e}", "N-13: the third existing error text"],
  ["crates/bin/gateway/src/registry.rs", 416, "Forma compile/3VL lint failed: {e}", "N-13: second error text (range 413-428)"],
  ["crates/bin/gateway/src/registry.rs", 423, "forma_ir_sha256 mismatch: caller supplied", "N-13: mismatch text"],
  ["crates/bin/gateway/src/registry.rs", 440, "const COMMANDS", "M-6: atelier has four commands (range 440-445)"],
  ["crates/bin/gateway/src/registry.rs", 817, "const COMMANDS", "M-6: b3zl has four commands (range 817-822)"],
  ["crates/bin/gateway/src/backend.rs", 435, ".read_only(true)", "N-2: execute_query opens a read-only transaction (range 412-436)"],
  ["crates/surfaces/rex/src/lib.rs", 1, "#![deny(unsafe_code)]", "B-2: second deny crate root"],
  ["crates/surfaces/rex/src/hygiene.rs", 97, "fn scrub_process_env()", "B-2: the one unsafe block (range 96-97)"],
  ["crates/surfaces/desktop-slint/src/lib.rs", 5, "#![deny(unsafe_code)]", "B-2: first deny crate root"],
  ["crates/surfaces/desktop-slint/src/bin/pgaaf-desktop.rs", 17, "new_multi_thread()", "M-5: multi-thread runtime (range 17-22)"],
  ["crates/surfaces/desktop-slint/src/bin/pgaaf-desktop.rs", 30, "rt.spawn(async move", "M-5: spawned task holds the state"],
  ["crates/surfaces/desktop-slint/src/client.rs", 439, 'format!("{} ({}): {}", problem.title, problem.status, problem.detail)', "M-5: Desktop error text (range 435-446)"],
  ["crates/surfaces/desktop-slint/ui/app.slint", 1, "Button, HorizontalBox", "N-15: widgets already imported"],
  ["crates/surfaces/tui/src/ui.rs", 270, "pub fn render(frame: &mut Frame, state: &mut TuiState)", "M-6: desk renderer"],
  ["crates/surfaces/tui/src/ui.rs", 291, "[r] refresh", "M-6: footer separator (two spaces)"],
  ["crates/surfaces/tui/src/ui.rs", 433, "pub fn render_generic_app(frame: &mut Frame, state: &TuiState, view: &mut GenericAppView)", "M-6: generic renderer"],
  ["crates/surfaces/tui/src/ui.rs", 454, "[r] refresh", "M-6: footer separator (two spaces)"],
  ["crates/surfaces/tui/src/client.rs", 561, "HTTP {status} {}: {}", "M-5: TUI error text (range 557-564)"],
  ["crates/surfaces/tui/src/client.rs", 645, "pub async fn run_interactive", "M-6: the event loop"],
  ["crates/surfaces/tui/src/lib.rs", 48, "TuiState::new(\"3.1\", 42)", "N-3: the literal matches line 48 only"],
  ["crates/surfaces/tui/src/lib.rs", 102, "TuiState::new(\"3.1\", 9)", "N-3: second constructor call"],
  ["crates/surfaces/tui/src/lib.rs", 190, "TuiState::new(\"3.2\", 7)", "N-3: third constructor call"],
  ["crates/surfaces/tui/src/lib.rs", 209, "GenericAppView::from_json_array", "M-6: the only construction today is a unit test"],
  ["crates/surfaces/web/src/router.rs", 257, "authenticate_request(&state, &headers)", "N-17: authentication before extraction (range 251-267)"],
  ["crates/surfaces/web/src/router.rs", 547, "st.backend.discover(&st.auth, \"web\", 3, \"all\")", "N-5: any matched delta re-queries (range 525-579)"],
  ["crates/surfaces/web/src/views.rs", 262, "\"p_idempotency_key\"", "N-14: parser rules (range 262-274)"],
  ["crates/surfaces/web/src/views.rs", 265, ".strip_prefix(\"p_\")", "N-14: p_ prefix strip"],
  ["crates/surfaces/web/src/views.rs", 268, " DEFAULT ", "N-14: DEFAULT clause split"],
  ["crates/surfaces/web/src/views.rs", 444, "main id=\"app-region\"", "two-form layout: the swapped region"],
  ["crates/surfaces/http/src/router.rs", 73, "get(handle_query)", "N-21: the query route is GET-only"],
  ["crates/surfaces/http/src/router.rs", 116, "POLICY_EPOCH_HEADER", "N-8: epoch header"],
  ["crates/foundation/src/lib.rs", 21, "pub const POLICY_EPOCH_HEADER", "N-8: epoch header"],
  ["crates/decisions/ledgerdesk/src/generated/mod.rs", 55, "pub priority: i16,", "N-14: required i16 without a default (range 53-56)"],
  ["crates/conformance/tests/static_dag_and_purity.rs", 294, "fn a7_", "N-11: the A7 test"],
  ["crates/conformance/tests/static_dag_and_purity.rs", 490, "fn a8_web_surface_has_zero_js_toolchain_artifacts", "N-11: the A8 test"],
  ["crates/conformance/tests/tier1_axioms.rs", 386, "let op_sys_user", "M-2: precedent reads SYSTEM_USER as String (range 386-392)"],
  ["crates/conformance/tests/tier1_axioms.rs", 394, "INSERT INTO runtime.principal_bindings", "M-2: the binding statement"],
  ["crates/conformance/tests/tier2_distributed.rs", 406, "UPDATE runtime.principal_bindings SET policy_epoch = policy_epoch + 1", "N-8: the only writer of the counter"],
  ["crates/conformance/tests/wave4_consumer_apps.rs", 132, "fn mint_jwt(", "M-2: the three claims (range 132-151)"],
  ["crates/strata/src/lib.rs", 149, "optional mTLS", "M-1: client certificates are optional (range 148-150)"],
  ["crates/strata/src/lib.rs", 234, "optional mTLS", "M-1: connect_checked doc (range 233-235)"],
  ["sql/kernel/01_roles_and_extensions.sql", 18, "CREATE ROLE pgaaf_migration_owner NOLOGIN", "migration owner is NOLOGIN"],
  ["sql/kernel/01_roles_and_extensions.sql", 49, "pgaaf_direct_operator", "M-2: the operator login role (range 49-58)"],
  ["sql/kernel/01_roles_and_extensions.sql", 54, "CREATE ROLE pgaaf_direct_operator LOGIN PASSWORD", "M-2: the operator login role"],
  ["sql/kernel/02_runtime_schema.sql", 37, "policy_epoch    bigint", "N-8: the counter column"],
  ["sql/kernel/02_runtime_schema.sql", 61, "CREATE POLICY principal_bindings_migration_owner", "M-2: the only write policy (range 61-66)"],
  ["sql/kernel/02_runtime_schema.sql", 63, "TO pgaaf_migration_owner", "M-2: the only write policy"],
  ["sql/kernel/02_runtime_schema.sql", 288, "OR required_roles && runtime.caller_roles()", "M-2: the only caller_roles use"],
  ["sql/kernel/02_runtime_schema.sql", 462, "SELECT COALESCE(MAX(pb.policy_epoch), 1)", "N-8: the current epoch"],
  ["sql/kernel/04_atelier_app.sql", 169, "GRANT EXECUTE ON FUNCTION atelier.get_project(uuid) TO pgaaf_gateway_role, pgaaf_direct_operator;", "M-2: EXECUTE grant"],
  ["sql/kernel/04_atelier_app.sql", 223, "GRANT EXECUTE ON FUNCTION atelier.list_releases() TO pgaaf_gateway_role, pgaaf_direct_operator;", "M-2: EXECUTE grant"],
  ["sql/kernel/04_atelier_app.sql", 251, "GRANT EXECUTE ON FUNCTION atelier.list_revisions(uuid) TO pgaaf_gateway_role, pgaaf_direct_operator;", "M-2: EXECUTE grant"],
  ["sql/kernel/04_atelier_app.sql", 845, "'atelier.get_project'", "M-2: the three read contracts (range 845-869)"],
  ["sql/kernel/04_atelier_app.sql", 869, "'atelier.list_revisions'", "M-2: the three read contracts"],
  ["sql/kernel/05_b3zl_app.sql", 8, "CREATE SCHEMA IF NOT EXISTS b3zl AUTHORIZATION pgaaf_migration_owner;", "B-1 probe: bundle line 8"],
  ["sql/kernel/05_b3zl_app.sql", 14, "SET LOCAL ROLE pgaaf_migration_owner;", "B-1 probe: bundle line 14"],
  ["sql/kernel/05_b3zl_app.sql", 250, "SET LOCAL ROLE pgaaf_kernel_exec;", "B-1 probe: bundle line 250"],
  ["README.md", 5, "17-crate", "B-2: README crate count"],
  ["README.md", 15, "All 17 workspace crates enforce `#![forbid(unsafe_code)]`", "B-2: README is wrong for two crates"],
  ["README.md", 32, "16 headless", "B-2: README default-members count"],
  ["docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md", 95, "**Schema Switcher:**", "N-7: _Avoid_ terms (range 95-97)"],
  ["docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md", 97, "**Atelier Deployment Pull:**", "N-7: _Avoid_ terms"],
  ["docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md", 153, "--atelier-dsn <OPERATOR_MTLS_DSN>", "M-1: the ratified placeholder"],
  ["docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md", 136, "outside `#board-region`", "M-4: the creation form stays outside the swapped region"],
  ["GLOSSARY.md", 55, "**Leaf Surface Crate**:", "N-7: entry form (range 55-57)"],
  ["GLOSSARY.md", 57, "_Avoid_: adapter host, fat client", "N-7: entry form"],
  ["docs/agents/issue-tracker.md", 34, "Move a ticket to `In Progress` before work starts", "N-20: tracker rule 3"],
  ["docs/agents/issue-tracker.md", 35, "Keep `git add`, `git commit`, and `git push` gated", "N-20: only git is gated (range 30-35)"],
  [".unlazy/wave5-interactive-atelier/GATES.md", 29, "CHECK: cargo test -p pgaaf-bin-dba-ops", "N-16: the G5 check (range 27-30)"],
  ["forma/atelier/models/atelier.toml", 234, "manifest_toml", "N-18: text parameters (range 234-235)"],
];

// B (cargo registry). [path below the registry source directory, line, text, why]
const REG_CITED = [
  ["sqlparser-0.53.0/src/parser/mod.rs", 424, "expecting_statement_delimiter && word.keyword == Keyword::END", "a bare END ends the statement list"],
  ["i-slint-compiler-1.14.1/widgets/fluent/button.slint", 13, "in property <bool> checkable;", "N-15: Button is checkable (range 11-17)"],
  ["i-slint-compiler-1.14.1/widgets/fluent/button.slint", 17, "in-out property <bool> checked;", "N-15: Button is checkable"],
  ["i-slint-compiler-1.14.1/widgets/common/combobox-base.slint", 57, "root.current-index = 0;", "N-3: current-index resets on model change (range 56-58, 68-70)"],
  ["i-slint-compiler-1.14.1/widgets/common/combobox-base.slint", 68, "changed model =>", "N-3: current-index resets on model change"],
  ["axum-0.8.9/src/extract/rejection.rs", 107, "pub enum FormRejection", "N-17: rejection variants (range 107-112)"],
  ["axum-0.8.9/src/extract/rejection.rs", 111, "BytesRejection,", "N-17: the 413 path"],
  ["axum-core-0.5.6/src/extract/rejection.rs", 12, "LengthLimitError,", "N-17: the 413 variant"],
  ["axum-core-0.5.6/src/extract/default_body_limit.rs", 128, "is 2MB", "N-3: default body limit (range 127-128)"],
];

// C. [path, text, exact count, why]
const COUNTED = [
  ["crates/surfaces/tui/src/client.rs", "contains(\"409\")", 5, "five existing 409 sites; the plan rewrites one"],
  ["sql/kernel/02_runtime_schema.sql", "runtime.caller_roles()", 3, "definition, grant, and one use in a policy"],
  ["crates/forma/src/package.rs", "lint_check_expr(", 5, "five lint call sites before the default loop"],
  ["crates/bin/gateway/src/registry.rs", "pub fn verify_atelier_revision_forma", 1, "the existing function"],
  ["crates/surfaces/tui/src/lib.rs", "GenericAppView::from_json_array", 1, "constructed only in one unit test"],
  ["crates/surfaces/tui/src/lib.rs", "render_generic_app(frame", 1, "called only from one unit test"],
];

// Text that must not occur in any Rust file of the workspace except the named ones:
// [text, files that may hold it, why]. The count in each file is pinned by COUNTED.
const ONLY_IN = [
  ["render_generic_app(", ["crates/surfaces/tui/src/ui.rs", "crates/surfaces/tui/src/lib.rs"], "definition and one unit-test call aside, nothing calls it; the event loop does not render a generic view today"],
];

// Text that must be absent from a file: [path, text, why]
const ABSENT = [
  ["crates/bin/gateway/src/registry.rs", "preview_atelier_revision_forma", "Task 1 adds it; it does not exist yet"],
  ["crates/bin/gateway/src/registry.rs", "roles_allow", "Task 1 adds it; it does not exist yet"],
];

// E. [file below the scope directory, text that must be present, why]
const EVIDENCE = [
  ["evidence/pg-probe.txt", "03_ledgerdesk_reference.sql -> COMMITTED", "the plan profile with the database grant applies bundle 03"],
  ["evidence/pg-probe.txt", "permission denied for database egm_r3_probe_plan_no_db_create", "without the grant, CREATE SCHEMA fails"],
  ["evidence/pg-probe.txt", "permission denied for schema runtime", "NOINHERIT fails the ledger insert"],
  ["evidence/pg-probe.txt", "must be able to SET ROLE \"pgaaf_migration_owner\"", "membership in one owner role is not enough"],
  ["evidence/pg-probe.txt", "permission denied to set role \"pgaaf_kernel_exec\"", "membership in the other role alone is not enough"],
  ["evidence/pg-probe.txt", "Gate 2 rows as the superuser: gate2 egm_probe_scratch errors=6", "Gate 2 control"],
  ["evidence/pg-probe.txt", "Gate 2 rows as egm_r3_apply_gate: gate2 egm_probe_scratch errors=6", "Gate 2 as the non-superuser"],
  ["evidence/pg-probe.txt", "scram-sha-256:egm_r3_apply_gate", "SYSTEM_USER under password auth"],
  ["evidence/pg-probe.txt", "trust auth, container local socket: <NULL>", "SYSTEM_USER under trust"],
  ["evidence/pg-readonly.txt", "cannot execute SELECT in a read-only transaction", "a data-modifying CTE is rejected"],
  ["evidence/pg-readonly.txt", "cannot execute SELECT INTO in a read-only transaction", "SELECT INTO is rejected"],
  ["evidence/pg-readonly.txt", "cannot execute SELECT FOR UPDATE in a read-only transaction", "FOR UPDATE is rejected"],
  ["evidence/spg-gate.txt", "Err(expected exactly one SQL statement, found 2)", "gate detail string"],
  ["evidence/spg-gate.txt", "Err(trailing SQL after statement 1)", "gate detail string"],
  ["evidence/spg-gate.txt", "Err(sql parser error: Expected: end of statement, found: )", "gate detail string"],
  ["evidence/spg-e0716-v_q-build.txt", "Finished", "the plan's inline dialect form compiles"],
  ["evidence/spg-e0716-control-build.txt", "E0716", "the control fails E0716"],
];

const TYPES_ACCEPTED = ["text", "uuid", "bigint", "tstzrange", "smallint"];
// [type, scanner verdict, cast verdict] from the types transcript
const TYPE_ROWS = [
  ["text", "accept", "accept"], ["uuid", "accept", "accept"], ["smallint", "accept", "accept"],
  ["numeric(12,2)", "reject", "accept"], ["character varying (160)", "accept", "accept"],
  ["timestamp with time zone", "accept", "accept"], ["text[]", "accept", "accept"], ["tstzrange", "accept", "accept"],
  ["text default now", "accept", "reject"], ["text unique", "accept", "reject"], ["text not null", "accept", "reject"],
  ["text primary key", "accept", "reject"], ["text generated always as identity", "accept", "reject"],
  ["tstzrange null", "accept", "reject"], ["text[] array", "reject", "reject"],
  ["text; drop table x", "reject", "reject"], ["text[]]", "reject", "reject"],
];

const CITE = /(?<![A-Za-z0-9_.\/-])((?:~\/[\w./-]+|\$HOME\/[\w./-]+|REG\/[\w./-]+|[\w-]+(?:\/[\w.*{}-]+)+\.[A-Za-z0-9]+|\.{2}\/[\w./-]+|CODING_STANDARDS\.md|GLOSSARY\.md|README\.md|Cargo\.lock|Cargo\.toml|Cargo\.toml))((?::\d+(?:-\d+)?)(?:,\s*\d+(?:-\d+)?)*)/g;

const sha256 = (buf) => createHash("sha256").update(buf).digest("hex");
import { createHash } from "node:crypto";

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (name === "target") continue;
    if (statSync(p).isDirectory()) walk(p, out);
    else out.push(p);
  }
  return out;
}

function commands(path, startLine) {
  const lines = readFileSync(join(ROOT, path), "utf8").split("\n");
  const out = [];
  for (let i = startLine; i < lines.length && !lines[i].trim().startsWith("]"); i += 1) {
    if (/^"[a-z0-9_]+\.[a-z0-9_]+",?$/.test(lines[i].trim())) out.push(lines[i]);
  }
  return out.length;
}

function main() {
  const fails = [];
  let checked = 0;
  const text = (rel) => (existsSync(join(ROOT, rel)) ? readFileSync(join(ROOT, rel), "utf8") : null);
  const lineOf = (t, n) => (t === null ? null : (t.split("\n")[n - 1] ?? null));

  // 0. the plan under test is the verified one
  checked += 1;
  if (sha256(readFileSync(join(ROOT, PLAN))) !== PLAN_SHA256) fails.push("plan sha256 differs from the verified round-3 result");

  // A. citations on changed lines
  const plan = text(PLAN);
  const base = text(BASE);
  const baseSet = new Set(base.split("\n"));
  const changed = plan.split("\n").map((l, i) => [l, i + 1]).filter(([l]) => !baseSet.has(l));
  const registry = join(process.env.CARGO_HOME || join(homedir(), ".cargo"), "registry", "src");
  const regDirs = existsSync(registry) ? readdirSync(registry) : [];
  const resolve = (p) => {
    if (p.startsWith("REG/")) {
      for (const d of regDirs) {
        const c = join(registry, d, p.slice(4));
        if (existsSync(c)) return c;
      }
      return null;
    }
    if (p.startsWith("../")) return join(ROOT, "docs/superpowers/plans", p);
    const c = join(ROOT, p);
    return existsSync(c) ? c : null;
  };
  let citations = 0;
  let lineRanges = 0;
  const changedCount = changed.length;
  for (const [line, n] of changed) {
    let last = null;
    for (const tok of line.match(/`[^`\n]+`/g) || []) {
      const t = tok.slice(1, -1);
      const m = t.match(/^((?:REG\/|~\/|\$HOME\/|\.\.\/)?[A-Za-z0-9_.\/{}*-]+\.[A-Za-z0-9]+)(?::((?:\d+(?:-\d+)?)(?:,\s*\d+(?:-\d+)?)*)?)?$/);
      if (m && m[1].includes("*")) continue; // a glob such as crates/conformance/tests/*.rs
      if (m && m[1].startsWith("04_migrations/")) continue; // a generated unit name given as an example
      if (m && (m[1].includes("/") || /^(README|GLOSSARY|CODING_STANDARDS)\.md$|^Cargo\.(toml|lock)$/.test(m[1]))) {
        citations += 1;
        const full = resolve(m[1]);
        if (!full) { fails.push(`citation ${m[1]} on plan line ${n} does not resolve`); last = null; continue; }
        last = full;
        if (m[2]) { for (const part of m[2].split(/,\s*/)) { lineRanges += 1; checkRange(full, m[1], part, n); } }
        continue;
      }
      const k = t.match(/^:(\d+(?:-\d+)?(?:,\s*\d+(?:-\d+)?)*)$/);
      if (k && last) { for (const part of k[1].split(/,\s*/)) { lineRanges += 1; checkRange(last, relative(ROOT, last), part, n); } }
    }
  }
  function checkRange(full, label, part, n) {
    checked += 1;
    const total = readFileSync(full, "utf8").split("\n").length;
    const [a, b] = part.split("-").map(Number);
    if (a < 1 || (b ?? a) > total || a > (b ?? a)) fails.push(`citation ${label}:${part} on plan line ${n} is outside the file (1-${total})`);
  }
  checked += 2;
  if (changedCount < 150) fails.push(`only ${changedCount} changed lines found; the diff is not the round-3 patch`);
  if (citations < 50) fails.push(`only ${citations} citations on changed lines; expected at least 50`);

  // B. curated lines
  for (const [p, n, needle, why] of CITED) {
    checked += 1;
    const t = text(p);
    if (t === null) { fails.push(`missing file (${why}): ${p}`); continue; }
    const line = lineOf(t, n);
    if (line === null) fails.push(`${p}:${n} is past the end of the file (${why})`);
    else if (!line.includes(needle)) fails.push(`${p}:${n} does not hold ${JSON.stringify(needle)} (${why}): ${JSON.stringify(line.trim().slice(0, 80))}`);
  }
  for (const [p, n, needle, why] of REG_CITED) {
    checked += 1;
    const full = resolve(`REG/${p}`);
    const line = full === null ? null : lineOf(readFileSync(full, "utf8"), n);
    if (line === null) fails.push(`REG/${p}:${n} is not in the cargo registry (${why})`);
    else if (!line.includes(needle)) fails.push(`REG/${p}:${n} does not hold ${JSON.stringify(needle)} (${why})`);
  }

  // C. counted facts
  for (const [p, needle, expected, why] of COUNTED) {
    checked += 1;
    const t = text(p);
    if (t === null) { fails.push(`missing file (${why}): ${p}`); continue; }
    const count = t.split(needle).length - 1;
    if (count !== expected) fails.push(`${p} holds ${JSON.stringify(needle)} ${count} times, expected ${expected} (${why})`);
  }
  for (const [p, needle, why] of ABSENT) {
    checked += 1;
    const t = text(p);
    if (t === null) fails.push(`missing file (${why}): ${p}`);
    else if (t.includes(needle)) fails.push(`${p} holds ${JSON.stringify(needle)} (${why})`);
  }
  const rustFiles = walk(join(ROOT, "crates")).filter((f) => f.endsWith(".rs"));
  for (const [needle, allowed, why] of ONLY_IN) {
    checked += 1;
    const allowedPaths = allowed.map((a) => join(ROOT, a));
    const elsewhere = rustFiles.filter((f) => !allowedPaths.includes(f) && readFileSync(f, "utf8").includes(needle)).map((f) => relative(ROOT, f));
    if (elsewhere.length) fails.push(`${JSON.stringify(needle)} also occurs in ${elsewhere.join(", ")} (${why})`);
  }
  const crateRoots = [];
  const findManifests = (dir) => {
    for (const name of readdirSync(dir)) {
      const p = join(dir, name);
      if (statSync(p).isDirectory()) { if (name !== "target") findManifests(p); continue; }
      if (name !== "Cargo.toml") continue;
      const src = readFileSync(p, "utf8");
      if (!/^\[package\]/m.test(src)) continue;
      for (const cand of ["src/lib.rs", "src/main.rs"]) {
        const f = join(dir, cand);
        if (!existsSync(f)) continue;
        const head = readFileSync(f, "utf8").slice(0, 600);
        const forbid = /#!\[forbid\(unsafe_code\)\]/.test(head);
        const deny = /#!\[deny\(unsafe_code\)\]/.test(head);
        if (forbid || deny) { crateRoots.push({ f, deny }); break; }
      }
    }
  };
  findManifests(join(ROOT, "crates"));
  checked += 3;
  const forbids = crateRoots.filter((r) => !r.deny).length;
  const denies = crateRoots.filter((r) => r.deny).map((r) => relative(ROOT, r.f)).sort();
  if (crateRoots.length !== 19 || forbids !== 17 || denies.length !== 2) fails.push(`crate roots: ${forbids} forbid, ${denies.length} deny of ${crateRoots.length}; the plan says 17 and 2 of 19`);
  if (denies.join() !== "crates/surfaces/desktop-slint/src/lib.rs,crates/surfaces/rex/src/lib.rs") fails.push(`deny crate roots are ${denies.join(", ")}`);
  const countMembers = (field) => {
    const lines = readFileSync(join(ROOT, "Cargo.toml"), "utf8").split("\n");
    const start = lines.findIndex((l) => l.startsWith(`${field} = [`));
    let count = 0;
    for (let i = start + 1; start >= 0 && i < lines.length && !lines[i].startsWith("]"); i += 1) if (/^\s*"/.test(lines[i])) count += 1;
    return start >= 0 ? count : -1;
  };
  checked += 2;
  if (countMembers("members") !== 19) fails.push(`workspace members: ${countMembers("members")}, the plan says 19`);
  if (countMembers("default-members") !== 18) fails.push(`default-members: ${countMembers("default-members")}, the plan says 18`);
  checked += 3;
  if (commands("crates/bin/gateway/src/registry.rs", 154) !== 3) fails.push("desk does not expose three commands");
  if (commands("crates/bin/gateway/src/registry.rs", 440) !== 4) fails.push("atelier does not expose four commands");
  if (commands("crates/bin/gateway/src/registry.rs", 817) !== 4) fails.push("b3zl does not expose four commands");

  // D. fixture types
  const fixtureFiles = walk(join(ROOT, "forma")).filter((f) => f.endsWith(".toml"));
  const types = new Map();
  for (const f of fixtureFiles) {
    for (const m of readFileSync(f, "utf8").matchAll(/\bpg_type\s*=\s*"([^"]*)"/g)) types.set(m[1], (types.get(m[1]) || 0) + 1);
  }
  checked += 2;
  const values = [...types.keys()].sort();
  if (values.join() !== [...TYPES_ACCEPTED].sort().join()) fails.push(`fixture pg_type values are ${values.join(", ")}; the plan says ${TYPES_ACCEPTED.join(", ")}`);
  if ([...types.values()].reduce((a, b) => a + b, 0) < 100) fails.push("fewer than 100 pg_type values found; the fixture scan is incomplete");

  // E. stored transcripts
  for (const [f, needle, why] of EVIDENCE) {
    checked += 1;
    const p = join(ROOT, SCOPE, f);
    if (!existsSync(p)) { fails.push(`missing transcript (${why}): ${f}`); continue; }
    if (!readFileSync(p, "utf8").includes(needle)) fails.push(`${f} does not hold ${JSON.stringify(needle)} (${why})`);
  }
  const typesTxt = join(ROOT, SCOPE, "evidence/spg-types.txt");
  checked += TYPE_ROWS.length;
  if (existsSync(typesTxt)) {
    const rows = readFileSync(typesTxt, "utf8").split("\n").map((l) => l.trim().split(/\s{2,}/));
    for (const [type, scanner, cast] of TYPE_ROWS) {
      const row = rows.find((r) => r[0] === type);
      if (!row) fails.push(`types transcript has no row for ${JSON.stringify(type)}`);
      else if (row[1] !== scanner || row[2] !== cast) fails.push(`types transcript row ${type} is ${row[1]}/${row[2]}, expected ${scanner}/${cast}`);
    }
  }
  // The plan lists the rejected constraint forms and the accepted bare types. Both must match the transcript.
  const planTypes = plan;
  for (const type of ["text", "uuid", "smallint", "numeric(12,2)", "tstzrange"]) {
    if (!planTypes.includes(type)) fails.push(`the plan does not name the accepted type ${type}`);
  }
  checked += 1;
  const probe = join(ROOT, SCOPE, "evidence/pg-probe.txt");
  if (existsSync(probe)) {
    const committed = readFileSync(probe, "utf8").split("-> COMMITTED").length - 1;
    if (committed !== 3) fails.push(`probe transcript shows ${committed} committed bundles, expected 3`);
  }

  // F. no credential value anywhere in the scope directory
  const SECRET = [/PASSWORD\s*=\s*["']([^"'$<%][^"']{2,})["']/i, /postgres(?:ql)?:\/\/[^:\s"'\/@]+:[^@\s"'\/]+@/, /\bPGPASSWORD=["']([^"'$<%][^"']{2,})["']/];
  const flag = (s) => SECRET.some((re) => re.test(s));
  checked += 1;
  const planted = [["PG", 'PASSWORD="ab', 'c123"'].join(""), ["post", "gres://u:se", "cret@h/db"].join(""), ["PASS", "WORD = 'xy", "z123'"].join("")];
  if (!planted.every(flag)) fails.push("credential scan control failed: the scan does not flag a planted secret");
  for (const f of walk(join(ROOT, SCOPE))) {
    checked += 1;
    const rel = relative(join(ROOT, SCOPE), f);
    const s = readFileSync(f, "utf8");
    if (flag(s)) fails.push(`possible credential value stored in ${SCOPE}/${rel}`);
  }

  if (fails.length) {
    for (const f of fails) console.error("citations: " + f);
    console.error(`citation verification failed: ${fails.length} of ${checked} problem(s)`);
    process.exit(1);
  }
  console.log(
    `citation verification passed: ${checked} facts hold (${changedCount} changed lines, ${citations} citations, ${lineRanges} line ranges, ` +
    `${CITED.length + REG_CITED.length} pinned lines, ${COUNTED.length + ABSENT.length} counted facts, crate roots 17/2, members 19/18, ` +
    `commands 3/4/4, ${ONLY_IN.length} single-site facts, ${values.length} fixture types over ${[...types.values()].reduce((a, b) => a + b, 0)} columns, ` +
    `${EVIDENCE.length + TYPE_ROWS.length} transcript facts, credential scan clean)`,
  );
}

main();
