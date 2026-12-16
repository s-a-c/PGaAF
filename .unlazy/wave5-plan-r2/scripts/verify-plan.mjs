#!/usr/bin/env node
// Verifies the installed Wave 5 plan against the round-2 "auto accept" outcome.
//
// usage: node verify-plan.mjs <plan.md> <baseline-plan.md> <baseline-open-report.md>
//
// Every marker is checked in two directions so that a wrong path, a stale marker,
// or a vacuous matcher cannot pass:
//   PRESENT  must be in the plan and absent from the as-reviewed baseline
//   ABSENT   must be absent from the plan and present in the as-reviewed baseline
//   ERRATA   must be absent from the plan and present in the open report's proposals
//   KEPT     must be in both plan and baseline (declined N-5 and untouched invariants)
// The whole evaluation is then run against the baseline and must fail.
// Prints one success-only marker after every assertion passes. Zero dependencies.

import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

const BASELINE_SHA256 = "ac16f04d7024b5038e030985c95fde1519d885985a877fde9437a2075ec11623";

// Approved round-2 edits: [issue id, text that must be in the plan].
const PRESENT = [
  ["B-1", "`parser.peek_token().token == Token::EOF`"],
  ["B-1", "fn lint_single_statement(context: &str, sql: &str) -> Vec<LintViolation>` runs `lint_sql(context, sql)` unchanged"],
  ["B-1", "fn parse_single_statement(sql: &str) -> Result<Statement, String>` builds the parser with `Parser::new(&PostgreSqlDialect {}).try_with_sql(sql).map_err(|e| e.to_string())?`"],
  ["B-2", "validate_rejects_breakout_payload_in_every_string_field"],
  ["B-2", "The table omits three groups."],
  ["B-2", "`pg_type` passes the `is_bare_pg_type` scanner (Task 5 Step 3)"],
  ["B-3", "Keep `is_integer_sql_type` and `is_boolean_sql_type`."],
  ["B-4", "This changes the `400` detail text."],
  ["B-5", "`EventNotification` carries no `policy_epoch` field. Wave 5 changes none of this."],
  ["M-1", "The public `lint_sql` stays multi-statement tolerant for `forma lint-sql`"],
  ["M-2", "must be exactly one SQL statement: expected exactly one SQL statement, found 2"],
  ["M-2", "must be exactly one SQL statement: sql parser error"],
  ["M-3", "one new `#[cfg(test)] mod tests` block at the end of each owned file"],
  ["M-4", "`is_bare_pg_type(s: &str) -> bool` is a hand-written scanner in `ir.rs` with no new dependency"],
  ["M-5", "`DesktopClient::execute_command_raw(&self, contract_id: &str, payload: &Value) -> Result<CommandCallResult, String>`"],
  ["M-6", "`DesktopState` gains `pub synced_commands: Vec<String>` (default empty)"],
  ["M-7", "[2020-01-01 00:00:00+00, 9999-01-01 00:00:00+00)"],
  ["M-8", "docker build -f infra/pg19-harness/Dockerfile.pg19 -t pgaaf/postgres19-plpgsql-check:19.0-2.11.1 infra/pg19-harness"],
  ["M-9", "register_inventory_revision(&env, &author_jwt) -> (Uuid, Uuid)"],
  ["M-9", "{\"label\":\"wave5-bead\",\"owner\":\"alice\"}"],
  ["M-10", "### Declared deviations from the tickets and `0523`"],
  ["M-11", "Doc-sync before closing (Task 6 owns all of it):"],
  ["M-12", "`GenericAppView::apply_envelope(&mut self, envelope: &DiscoveryEnvelope)`"],
  ["M-12", "`TuiState::open_command_prompt(&mut self) -> bool`"],
  ["M-13", "`c` opens the prompt on every schema, `desk` included."],
  ["M-14", "In `crates/bin/cli/src/main.rs` `mod tests`, add test 8:"],
  ["M-15", "*(Pinned at the predicate and route level in Tasks 2, 3, and 4:"],
  ["M-15", "`TuiClient::subscribe_events(\"all\", tx)`"],
  ["M-16", "No automated test asserts the rendered elision. Inspect wide cells in the GUI lane."],
  ["M-17", "Before Task 1, move `S-1031`–`S-1036` to `In Progress` in Linear"],
  ["M-18", "run the occupancy probe through `pgaaf_strata::verify_schema_hash(client, &schema, &package_sha256)`"],
  ["M-18", "`atelier.list_releases()` returns every release"],
  ["M-19", "| Author-DDL safety (`q4`) |"],
  ["M-19", "DROP ROLE IF EXISTS pgaaf_apply_operator"],
  ["M-19", "CREATE ROLE pgaaf_apply_operator LOGIN PASSWORD '<operator password>' NOSUPERUSER NOBYPASSRLS;"],
  ["M-20", "It splits the argument list on top-level commas only: parenthesis depth `0` and outside single quotes."],
  ["M-21", "confirm that the --atelier-dsn SYSTEM_USER is bound in runtime.principal_bindings"],
  ["M-21", "That role needs `EXECUTE` on `atelier.get_project`, `atelier.list_releases`, and `atelier.list_revisions`."],
  ["M-22", "> - `DomainModule`: the trait a compiled first-party schema implements for the gateway"],
  ["M-23", "> - `DiscoveryEnvelope::default_list_query(&self, schema) -> Option<&DiscoveredOperation>`"],
  ["M-24", "> - *Sidecar*: an entity attribute that lives in its own `migration_staging.<entity>__<attribute>` table"],
  ["N-1", "Required `INLINE_JS` text (about 1,000 bytes):"],
  ["N-1", "Its value is `FORMA_IR_SHA256` in `crates/decisions/b3zl/src/generated/mod.rs:6`"],
  ["N-2", "5. `web_events_terminates_with_revoked_on_401_and_409`"],
  ["N-3", "> - `M7`: the Linear milestone for Wave 5."],
  ["N-4", "## Risks & Mitigations"],
  ["N-4", "`crates/bin/dba-ops/src/main.rs:26, 73`"],
];

// Superseded as-reviewed text: must be gone from the plan.
const ABSENT = [
  "## Risks & Limits",
  "The function body repeats the predicate at `backend.rs:221` verbatim.",
  "Headers are the union of keys across all object rows, in `serde_json::Map` iteration order.",
  "`c` is a no-op on `desk`",
  "atelier-dsn <OPERATOR_MTLS_DSN>",
  "No Wave 2 `TuiClient`/`DesktopClient`",
  "`SurfaceBackend` HTTP/SSE wire contract",
  "with Slint cell elision)",
  "(failing closed if absent)",
  "The probe serves both",
  "**Step 2b: Wire the Wave 5 conformance step into CI**",
  "Step 2: Run Wave 5 live PG 19 conformance test",
  "Step 4: Handoff (Git Write Gate)",
  "After any rebuild, the rebuilt view carries over an open `command_prompt`.",
  "Behavior change: `migrate apply",
  "with a diagnostic containing `exactly one SQL statement`",
  "Embed `B3ZL_IR_SHA256` as a test constant copied from",
];

// Text the open report proposed that source verification proved wrong.
// It must not have leaked into the plan.
const ERRATA = [
  "The SQL already filters by channel (`:568`)",
  "`crates/bin/dba-ops/src/main.rs:26, 200`",
  "The coverage test fails on any unclassified field",
  "about 950 bytes",
  "occupancy check through",
];

// Declined N-5 items and invariants the round must not have changed.
const KEPT = [
  "**Goal:** Complete the interactive multi-app UX and live `Atelier`",
  "- Add `uuid = \"1\"` to `[dependencies]` in `crates/bin/dba-ops/Cargo.toml`",
  "HTTP/SSE wrapper deduplication:**",
  "`B3ZL_IR_SHA256`",
];

const EXPECTED_IDS = [
  ...Array.from({ length: 5 }, (_, i) => `B-${i + 1}`),
  ...Array.from({ length: 24 }, (_, i) => `M-${i + 1}`),
  ...Array.from({ length: 4 }, (_, i) => `N-${i + 1}`),
];

const sha256 = (text) => createHash("sha256").update(text, "utf8").digest("hex");
const links = (text) => [...text.matchAll(/\]\(([^)]+)\)/g)].map((m) => m[1]).sort();

function structure(text) {
  const lines = text.split("\n");
  const out = { fences: 0, unclosed: false, tasks: 0, stepSequences: [], h2: 0, h3: 0, mermaid: false };
  let open = false;
  let current = null;
  for (const line of lines) {
    if (/^\s*```/.test(line)) {
      if (open) out.fences += 1;
      open = !open;
    }
    if (line.startsWith("## ")) out.h2 += 1;
    if (line.startsWith("### ")) out.h3 += 1;
    if (line.startsWith("### Task")) {
      out.tasks += 1;
      current = [];
      out.stepSequences.push(current);
    }
    const step = line.match(/^- \[ \] \*\*Step (\d+)/);
    if (step && current) current.push(Number(step[1]));
  }
  out.unclosed = open;
  out.mermaid = /```mermaid/.test(text);
  return out;
}

function evaluate(plan, base, openReport) {
  const fails = [];
  for (const [id, marker] of PRESENT) {
    if (!plan.includes(marker)) fails.push(`${id}: approved text missing from the plan: ${JSON.stringify(marker)}`);
    if (base.includes(marker)) fails.push(`${id}: marker does not discriminate (already in the baseline): ${JSON.stringify(marker)}`);
  }
  const ids = new Set(PRESENT.map(([id]) => id));
  for (const id of EXPECTED_IDS) {
    if (!ids.has(id)) fails.push(`${id}: no marker covers this approved issue`);
  }
  for (const marker of ABSENT) {
    if (plan.includes(marker)) fails.push(`superseded text still in the plan: ${JSON.stringify(marker)}`);
    if (!base.includes(marker)) fails.push(`negative control broken (not in the baseline): ${JSON.stringify(marker)}`);
  }
  for (const marker of ERRATA) {
    if (plan.includes(marker)) fails.push(`report erratum leaked into the plan: ${JSON.stringify(marker)}`);
    if (!openReport.includes(marker)) fails.push(`negative control broken (erratum not in the open report): ${JSON.stringify(marker)}`);
  }
  for (const marker of KEPT) {
    if (!plan.includes(marker) || !base.includes(marker)) fails.push(`declined or invariant text changed: ${JSON.stringify(marker)}`);
  }
  const s = structure(plan);
  const b = structure(base);
  if (s.unclosed) fails.push("unclosed code fence");
  if (s.mermaid) fails.push("a diagram was added although N-5 declined it");
  if (s.tasks !== 6 || b.tasks !== 6) fails.push(`task count ${b.tasks} -> ${s.tasks}`);
  if (s.h2 !== b.h2) fails.push(`h2 count ${b.h2} -> ${s.h2}`);
  if (s.h3 !== b.h3 + 1) fails.push(`h3 count ${b.h3} -> ${s.h3} (expected exactly one new subsection)`);
  if (s.fences !== b.fences + 1) fails.push(`fence count ${b.fences} -> ${s.fences} (expected exactly one new block)`);
  s.stepSequences.forEach((seq, i) => {
    const expected = seq.map((_, k) => k + 1);
    if (seq.join() !== expected.join()) fails.push(`task ${i + 1} step sequence is not contiguous: ${seq.join(",")}`);
  });
  if (links(plan).join("\n") !== links(base).join("\n")) fails.push("link target set changed");
  for (const ticket of ["S-1031", "S-1032", "S-1033", "S-1034", "S-1035", "S-1036"]) {
    if (!plan.includes(ticket)) fails.push(`ticket ${ticket} no longer referenced`);
  }
  if (!plan.endsWith("\n")) fails.push("plan does not end with a newline");
  return { fails, s };
}

function main() {
  const [planPath, basePath, openReportPath] = process.argv.slice(2);
  if (!planPath || !basePath || !openReportPath) {
    console.error("usage: node verify-plan.mjs <plan.md> <baseline-plan.md> <baseline-open-report.md>");
    process.exit(2);
  }
  const plan = readFileSync(planPath, "utf8");
  const base = readFileSync(basePath, "utf8");
  const openReport = readFileSync(openReportPath, "utf8");

  const fails = [];
  if (sha256(base) !== BASELINE_SHA256) fails.push("baseline is not the as-reviewed plan (sha256 mismatch)");

  const { fails: planFails, s } = evaluate(plan, base, openReport);
  fails.push(...planFails);

  // Negative control: the same evaluation must reject the as-reviewed plan.
  const baselineRun = evaluate(base, base, openReport);
  if (baselineRun.fails.length === 0) fails.push("negative control failed: the evaluation accepted the as-reviewed plan");
  // And it must reject a plan with one approved edit reverted. The PRESENT checks
  // already reject a plan that lacks the marker, so the mutation needs a plan that has it.
  const [sampleId, sampleMarker] = PRESENT.find(([id]) => id === "B-1");
  if (plan.includes(sampleMarker)) {
    const mutated = plan.replace(sampleMarker, "REVERTED");
    if (evaluate(mutated, base, openReport).fails.length === 0) {
      fails.push(`negative control failed: the evaluation accepted a plan without ${sampleId}`);
    }
  }

  if (fails.length) {
    for (const f of fails) console.error("plan verification: " + f);
    console.error(`plan verification failed: ${fails.length} problem(s)`);
    process.exit(1);
  }
  const covered = new Set(PRESENT.map(([id]) => id)).size;
  console.log(
    `plan verification passed: ${covered} approved issues present (${PRESENT.length} markers), ` +
    `${ABSENT.length} superseded strings absent, ${ERRATA.length} errata absent, ${KEPT.length} kept, ` +
    `structure ok (${s.tasks} tasks, ${s.fences} fences), negative controls ok`,
  );
}

main();
