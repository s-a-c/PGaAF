#!/usr/bin/env node
// Verifies the installed Wave 5 plan against the round-3 "auto accept" outcome.
//
// usage: node verify-plan.mjs <plan.md> <baseline-plan.md> <raw-report-dir>
//
// Every marker is checked in two directions, so a wrong path, a stale marker, or a
// vacuous matcher cannot pass:
//   PRESENT  must be in the plan and absent from the as-reviewed baseline
//   ABSENT   must be absent from the plan and present in the as-reviewed baseline
//   ERRATA   must be absent from the plan; each has a control text that must exist where it came from
//   KEPT     must be in both plan and baseline (settled items, contested items, round invariants)
// The whole evaluation is then run against the baseline, against a plan with each issue's
// marker reverted, and against a plan with each removed string put back. All must fail.
// Prints one success-only marker after every assertion passes. Zero dependencies.

import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, normalize } from "node:path";

const BASELINE_SHA256 = "26616990d36a8696d3edf95f13395996d87f4b2a15189a707b324fabdf97b561";
const PLAN_SHA256 = "6969bb8fcb07bcbf95d95c54d2fc1e3b6f5647b5c2846e5a9f0fa2f21fad1293";

/*__MARKERS__*/

// Issues that carry a fix. N-7 rides inside the N-16 tail replacement.
const PROPOSE_IDS = ["B-1", "B-2", ...Array.from({ length: 7 }, (_, i) => `M-${i + 1}`), ...Array.from({ length: 22 }, (_, i) => `N-${i + 1}`)];

// [forbidden text, where the control lives, control text, why]. The control proves the check can fail:
// the forbidden text exists where it came from, or its correction exists in the plan.
const ERRATA = [
  ["0598-index.md", "raw:implementation-readiness.raw.md", "0598-index.md", "N-23 is contested: no index entry was written into the plan"],
  ["let dialect =", "raw:codebase-details.raw.md", "bound `dialect`", "N-24 is contested: the plan keeps the inline dialect temporary"],
  ["hold no `migrate` or `dba-ops` reference", "plan", "hold no reference to `dba-ops` and no `migrate apply` invocation", "a wording corrected before install: the tests do mention schema_migrations"],
  ["(not verified against", "base", "(not verified against the axum source in this workspace)", "round-2 hedges removed by N-3: the claims were measured"],
];

// Settled items and invariants of the round.
const KEPT = [
  "**Goal:** Complete the interactive multi-app UX and live `Atelier`",
  "HTTP/SSE wrapper deduplication",
  "`#atelier-preview-form` and `#atelier-preview-result` outside `#app-region`",
  "Parser::new(&PostgreSqlDialect {}).try_with_sql(sql)",
  "DROP ROLE IF EXISTS pgaaf_apply_operator",
  "wave5_dba_ops_apply_atelier_deploys_verified_revision_to_pg19",
];

const STRUCTURE = { lines: 889, tasks: 6, h1: 1, h2: 8, h3: 8, fences: 5, links: 26, jsMaxBytes: 2048, lastTaskSteps: [1, 2, 3, 4, 5, 6, 7] };
const TICKETS = ["S-1031", "S-1032", "S-1033", "S-1034", "S-1035", "S-1036"];

const sha256 = (text) => createHash("sha256").update(text, "utf8").digest("hex");
const links = (text) => [...text.matchAll(/\]\(([^)]+)\)/g)].map((m) => m[1]).sort();

function fences(text) {
  const lines = text.split("\n");
  const out = [];
  let open = null;
  lines.forEach((line, i) => {
    const m = line.match(/^(\s*)```(\S*)\s*$/);
    if (!m) return;
    if (open === null) open = { start: i + 1, lang: m[2] };
    else { out.push({ ...open, end: i + 1, body: lines.slice(open.start, i).map((l) => l.trim()).join("\n") }); open = null; }
  });
  return { blocks: out, unclosed: open !== null };
}

function perTaskSteps(text) {
  const out = [];
  let cur = null;
  for (const line of text.split("\n")) {
    if (line.startsWith("### Task")) { if (cur) out.push(cur); cur = []; }
    const m = line.match(/^- \[ \] \*\*Step (\d+)/);
    if (m && cur) cur.push(Number(m[1]));
  }
  if (cur) out.push(cur);
  return out;
}

function raggedRows(text) {
  const rows = new Map();
  text.split("\n").forEach((line, i) => {
    if (line.startsWith("|")) rows.set(i + 1, line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").length);
  });
  return [...rows.keys()].filter((n) => rows.has(n - 1) && rows.get(n) !== rows.get(n - 1));
}

function evaluate(plan, base, rawDir) {
  const fails = [];
  const covered = new Set();
  for (const [id, marker] of PRESENT) {
    if (plan.includes(marker)) covered.add(id);
    else fails.push(`${id}: approved text missing from the plan: ${JSON.stringify(marker.slice(0, 90))}`);
    if (base.includes(marker)) fails.push(`${id}: marker does not discriminate (already in the baseline): ${JSON.stringify(marker.slice(0, 90))}`);
  }
  for (const id of PROPOSE_IDS) if (!covered.has(id)) fails.push(`${id}: no marker covers this approved issue`);
  for (const [id, marker] of ABSENT) {
    if (plan.includes(marker)) fails.push(`${id}: superseded text still in the plan: ${JSON.stringify(marker.slice(0, 90))}`);
    if (!base.includes(marker)) fails.push(`${id}: negative control broken (not in the baseline): ${JSON.stringify(marker.slice(0, 90))}`);
  }
  for (const [marker, controlFile, controlText, why] of ERRATA) {
    if (plan.includes(marker)) fails.push(`erratum in the plan (${why}): ${JSON.stringify(marker)}`);
    const control = controlFile === "plan" ? plan : controlFile === "base" ? base : readFileSync(join(rawDir, controlFile.slice(4)), "utf8");
    if (!control.includes(controlText)) fails.push(`negative control broken for ${JSON.stringify(marker)}: control text not found`);
  }
  for (const marker of KEPT) {
    if (!plan.includes(marker) || !base.includes(marker)) fails.push(`settled or invariant text changed: ${JSON.stringify(marker)}`);
  }
  for (const ticket of TICKETS) if (!plan.includes(ticket)) fails.push(`ticket ${ticket} no longer referenced`);

  const f = fences(plan);
  const b = fences(base);
  const steps = perTaskSteps(plan);
  const bsteps = perTaskSteps(base);
  if (f.unclosed) fails.push("unclosed code fence");
  if (f.blocks.length !== STRUCTURE.fences) fails.push(`fence count ${f.blocks.length}, expected ${STRUCTURE.fences}`);
  if (f.blocks.map((x) => x.body).join("\u0000") !== b.blocks.map((x) => x.body).join("\u0000")) fails.push("a fence body changed");
  if (b.blocks.map((x) => x.lang).sort().join() !== f.blocks.map((x) => x.lang).sort().join()) fails.push("fence language set changed");
  const lines = plan.split("\n");
  if (lines.length - 1 !== STRUCTURE.lines) fails.push(`plan has ${lines.length - 1} lines, expected ${STRUCTURE.lines}`);
  if (!plan.endsWith("\n")) fails.push("plan does not end with a newline");
  const h = (n) => lines.filter((l) => l.startsWith(`${"#".repeat(n)} `)).length;
  const bh = (n) => base.split("\n").filter((l) => l.startsWith(`${"#".repeat(n)} `)).length;
  if (lines.filter((l) => l.startsWith("### Task")).length !== STRUCTURE.tasks) fails.push("task count changed");
  for (const n of [1, 2, 3]) if (h(n) !== STRUCTURE[`h${n}`] || bh(n) !== STRUCTURE[`h${n}`]) fails.push(`h${n} count ${bh(n)} -> ${h(n)}`);
  steps.forEach((seq, i) => {
    if (seq.join() !== seq.map((_, k) => k + 1).join()) fails.push(`task ${i + 1} step sequence is not contiguous: ${seq.join(",")}`);
  });
  if (steps.length !== bsteps.length) fails.push("task count differs from the baseline");
  else steps.forEach((seq, i) => {
    const expected = i === steps.length - 1 ? STRUCTURE.lastTaskSteps : bsteps[i];
    if (seq.join() !== expected.join()) fails.push(`task ${i + 1} steps ${seq.join(",")} differ from the expected ${expected.join(",")}`);
  });
  const js = f.blocks.filter((x) => x.lang === "js");
  if (js.length !== 1) fails.push(`expected exactly one js fence, found ${js.length}`);
  else if (Buffer.byteLength(js[0].body, "utf8") > STRUCTURE.jsMaxBytes) fails.push("js fence exceeds 2,048 bytes");
  const pl = links(plan);
  const bl = links(base);
  if (pl.length !== STRUCTURE.links) fails.push(`${pl.length} links, expected ${STRUCTURE.links}`);
  const remaining = [...bl];
  for (const l of pl) { const k = remaining.indexOf(l); if (k >= 0) remaining.splice(k, 1); }
  if (remaining.length) fails.push(`links removed: ${remaining.join(", ")}`);
  const planDir = dirname(process.argv[2]);
  for (const l of pl.filter((x) => !bl.includes(x) && !x.startsWith("http"))) {
    if (!existsSync(normalize(join(planDir, l.split("#")[0])))) fails.push(`added link does not resolve: ${l}`);
  }
  const ragged = raggedRows(plan);
  if (ragged.length) fails.push(`ragged table rows: ${ragged.join(", ")}`);
  return fails;
}

function main() {
  const [planPath, basePath, rawDir] = process.argv.slice(2);
  if (!planPath || !basePath || !rawDir) {
    console.error("usage: node verify-plan.mjs <plan.md> <baseline-plan.md> <raw-report-dir>");
    process.exit(2);
  }
  const plan = readFileSync(planPath, "utf8");
  const base = readFileSync(basePath, "utf8");

  const fails = [];
  if (sha256(base) !== BASELINE_SHA256) fails.push("baseline is not the as-reviewed plan (sha256 mismatch)");
  if (sha256(plan) !== PLAN_SHA256) fails.push("plan is not the verified round-3 result (sha256 mismatch)");
  fails.push(...evaluate(plan, base, rawDir));

  // Negative control 1: the same evaluation must reject the as-reviewed plan.
  if (evaluate(base, base, rawDir).length === 0) fails.push("negative control failed: the evaluation accepted the as-reviewed plan");
  // Negative control 2: reverting any one issue's marker must fail.
  for (const [id, marker] of PRESENT) {
    if (!plan.includes(marker)) continue;
    const at = plan.indexOf(marker);
    const mutated = plan.slice(0, at) + "REVERTED-FIX-MARKER" + plan.slice(at + marker.length);
    if (evaluate(mutated, base, rawDir).length === 0) fails.push(`negative control failed: the evaluation accepted a plan without ${id}`);
  }
  // Negative control 3: putting any one removed string back must fail.
  for (const [id, marker] of ABSENT) {
    const mutated = `${plan}${marker}\n`;
    const res = evaluate(mutated, base, rawDir);
    if (!res.some((f) => f.startsWith(`${id}: superseded text`))) fails.push(`negative control failed: the evaluation accepted the plan with the ${id} text restored`);
  }

  if (fails.length) {
    for (const f of fails) console.error("plan verification: " + f);
    console.error(`plan verification failed: ${fails.length} problem(s)`);
    process.exit(1);
  }
  console.log(
    `plan verification passed: ${new Set(PRESENT.map(([id]) => id)).size} approved issues present (${PRESENT.length} markers), ` +
    `${ABSENT.length} superseded strings absent, ${ERRATA.length} errata absent, ${KEPT.length} kept, ` +
    `structure ok (6 tasks, 5 fences, 26 links, 889 lines), 3 negative controls ok`,
  );
}

main();
