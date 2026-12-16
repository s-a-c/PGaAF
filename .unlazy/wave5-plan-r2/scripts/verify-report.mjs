#!/usr/bin/env node
// Verifies the installed round-2 Goldfish report: resolved, complete, and lossless
// relative to the open report the operator reviewed.
//
// usage: node verify-report.mjs <report.md> <baseline-open-report.md>
// Prints one success-only marker after every assertion passes. Zero dependencies.

import { readFileSync } from "node:fs";

const EXPECTED_IDS = [
  ...Array.from({ length: 5 }, (_, i) => `B-${i + 1}`),
  ...Array.from({ length: 24 }, (_, i) => `M-${i + 1}`),
  ...Array.from({ length: 5 }, (_, i) => `N-${i + 1}`),
];
const REVIEWERS = ["comprehension", "implementation-readiness", "codebase-details", "style", "zoom-out", "structural", "design"];
const APPLIED_LINE = "**Resolution (2026-12-16):** applied.";
const DECLINED_LINE = "**Resolution (2026-12-16):** declined";

function parse(text) {
  const lines = text.split("\n");
  const issues = [];
  let current = null;
  const rows = [];
  lines.forEach((line, index) => {
    const head = line.match(/^### \[Issue ([A-Z]-\d+)\] \[`([^`]+)`\] - Severity: (Blocker|Major|Nit)$/);
    if (head) {
      current = { id: head[1], line: index + 1, applied: false, declined: false, propose: false };
      issues.push(current);
    }
    if (current) {
      if (line.includes(APPLIED_LINE)) current.applied = true;
      if (line.includes(DECLINED_LINE)) current.declined = true;
      if (line.includes("***AI Suggestion:*** PROPOSE FIX")) current.propose = true;
    }
    const row = line.match(/^\| ([a-z-]+)-2-(\d+) \| (Blocker|Major|Nit) \| ([A-Z]-\d+) \| /);
    if (row) rows.push({ reviewer: row[1], n: Number(row[2]), issue: row[4] });
  });
  return { lines, issues, rows };
}

function evaluate(report, open) {
  const fails = [];
  const r = parse(report);
  const o = parse(open);

  // 1. Resolved marker is the first status line, above the findings.
  const statusLine = r.lines.find((l) => l.startsWith("Status:"));
  if (!statusLine) fails.push("no Status line");
  else {
    if (!/^Status: resolved — round 2 \(operator decision: "auto accept", 2026-12-15; fixes applied 2026-12-16\)\.$/.test(statusLine)) {
      fails.push(`Status line is not the round-2 resolution: ${JSON.stringify(statusLine)}`);
    }
    const firstIssue = r.lines.findIndex((l) => l.startsWith("### [Issue "));
    if (r.lines.indexOf(statusLine) > firstIssue) fails.push("Status line sits below the first issue");
  }
  if (open.includes("Status: resolved") && open === report) fails.push("report is the open report");

  // 2. Every issue of the round is present exactly once, none added.
  const ids = r.issues.map((i) => i.id);
  for (const id of EXPECTED_IDS) {
    if (ids.filter((x) => x === id).length !== 1) fails.push(`issue ${id} appears ${ids.filter((x) => x === id).length} times`);
  }
  for (const id of ids) if (!EXPECTED_IDS.includes(id)) fails.push(`unexpected issue ${id}`);
  if (ids.join() !== EXPECTED_IDS.join()) fails.push("issue order differs from B, M, N with ascending numbers");

  // 3. Triage counts: 33 applied, 1 declined, nothing else.
  const applied = r.issues.filter((i) => i.applied);
  const declined = r.issues.filter((i) => i.declined);
  if (applied.length !== 33) fails.push(`${applied.length} issues carry the applied line, expected 33`);
  if (declined.length !== 1 || declined[0]?.id !== "N-5") fails.push("exactly N-5 must carry the declined line");
  for (const issue of r.issues) {
    if (issue.applied === issue.declined) fails.push(`${issue.id} must carry exactly one resolution line`);
    if (issue.propose !== issue.applied) fails.push(`${issue.id}: PROPOSE FIX and the applied line disagree`);
  }
  if (!report.includes("| Suggestions | 33 `PROPOSE FIX`, 1 `DECLINE`, 0 `CONTEST`, 0 `ESCALATE` |")) {
    fails.push("triage row does not state 33 / 1 / 0 / 0");
  }

  // 4. Traceability matrix: 161 raw findings, numbered 1..n per reviewer, all mapped to known issues.
  if (r.rows.length !== 161) fails.push(`${r.rows.length} traceability rows, expected 161`);
  for (const reviewer of REVIEWERS) {
    const mine = r.rows.filter((x) => x.reviewer === reviewer).map((x) => x.n);
    const expected = mine.map((_, k) => k + 1);
    if (mine.join() !== expected.join()) fails.push(`${reviewer} raw ids are not 1..n: ${mine.join(",")}`);
    if (mine.length === 0) fails.push(`${reviewer} has no traceability rows`);
  }
  for (const row of r.rows) if (!EXPECTED_IDS.includes(row.issue)) fails.push(`row ${row.reviewer}-2-${row.n} maps to unknown issue ${row.issue}`);
  if (o.rows.length && o.rows.length !== r.rows.length) fails.push(`traceability rows changed ${o.rows.length} -> ${r.rows.length}`);

  // 5. Resolution notes: five numbered sections, and the deviation list runs 1..16.
  for (const heading of ["## Resolution notes (round 2)", "### 1. Result", "### 2. Verification performed before installation",
    "### 3. Deviations from the proposed edits", "### 4. Declined", "### 5. Remaining unaddressed or unverified"]) {
    if (!report.includes(heading)) fails.push(`missing heading ${JSON.stringify(heading)}`);
  }
  const items = [...report.matchAll(/^(\d+)\. \*\*/gm)].map((m) => Number(m[1]));
  const deviationItems = items.filter((n) => n >= 1 && n <= 16);
  if (deviationItems.join() !== Array.from({ length: 16 }, (_, k) => k + 1).join()) {
    fails.push(`deviation items are not 1..16: ${deviationItems.join(",")}`);
  }

  // 6. Lossless: every line of the open report survives, except its open status row.
  const changedAllowed = (l) => l.startsWith("| Status | **open. Awaiting the operator decision.** |");
  const lost = o.lines.filter((l) => l.trim() && !changedAllowed(l) && !r.lines.includes(l));
  for (const l of lost.slice(0, 5)) fails.push(`open-report line lost: ${JSON.stringify(l.slice(0, 120))}`);
  if (lost.length) fails.push(`${lost.length} open-report line(s) lost`);
  if (!open.split("\n").some(changedAllowed)) fails.push("baseline is not the open report (no open status row)");
  return fails;
}

function main() {
  const [reportPath, openPath] = process.argv.slice(2);
  if (!reportPath || !openPath) {
    console.error("usage: node verify-report.mjs <report.md> <baseline-open-report.md>");
    process.exit(2);
  }
  const report = readFileSync(reportPath, "utf8");
  const open = readFileSync(openPath, "utf8");

  const fails = evaluate(report, open);

  // Negative control: the same evaluation must reject the open report.
  const control = evaluate(open, open);
  if (control.length === 0) fails.push("negative control failed: the evaluation accepted the open report");

  if (fails.length) {
    for (const f of fails) console.error("report verification: " + f);
    console.error(`report verification failed: ${fails.length} problem(s)`);
    process.exit(1);
  }
  const r = parse(report);
  console.log(
    `report verification passed: resolved, ${r.issues.length} issues (33 applied, 1 declined), ` +
    `${r.rows.length} traceability rows, resolution notes 1..16, lossless against the open report, negative control ok`,
  );
}

main();
