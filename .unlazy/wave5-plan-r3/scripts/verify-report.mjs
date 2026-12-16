#!/usr/bin/env node
// Verifies the installed round-3 Goldfish report: resolved, complete, and lossless relative to the
// open report the operator reviewed.
//
// usage: node verify-report.mjs <report.md> <baseline-open-report.md>
// Prints one success-only marker after every assertion passes. Zero dependencies.

import { readFileSync } from "node:fs";

const EXPECTED_IDS = [
  ...Array.from({ length: 2 }, (_, i) => `B-${i + 1}`),
  ...Array.from({ length: 7 }, (_, i) => `M-${i + 1}`),
  ...Array.from({ length: 24 }, (_, i) => `N-${i + 1}`),
];
const CONTEST_IDS = ["N-23", "N-24"];
const REVIEWERS = ["comprehension", "implementation-readiness", "codebase-details", "style", "zoom-out", "structural", "design"];
const RAW_COUNTS = { comprehension: 10, "implementation-readiness": 15, "codebase-details": 13, style: 16, "zoom-out": 11, structural: 9, design: 12 };
const APPLIED_LINE = "**Resolution (2026-12-16):** applied.";
const CONTEST_LINE = "**Resolution (2026-12-16):** contested on evidence. No edit.";
const RANK = { Blocker: 0, Major: 1, Nit: 2 };

function parse(text) {
  const lines = text.split("\n");
  const issues = [];
  let current = null;
  const rows = [];
  lines.forEach((line, index) => {
    const head = line.match(/^### \[Issue ([A-Z]-\d+)\] \[`([^`]+)`\] - Severity: (Blocker|Major|Nit)$/);
    if (head) {
      current = { id: head[1], line: index + 1, severity: head[3], applied: false, contested: false, propose: false, contest: false, reviewers: head[2].split(" + ") };
      issues.push(current);
    }
    if (current) {
      if (line.includes(APPLIED_LINE)) current.applied = true;
      if (line.includes(CONTEST_LINE)) current.contested = true;
      if (line.includes("***AI Suggestion:*** PROPOSE FIX")) current.propose = true;
      if (line.includes("***AI Suggestion:*** CONTEST")) current.contest = true;
    }
    const row = line.match(/^\| ([a-z-]+)-3-(\d+)( \(part\))? \| (Blocker|Major|Nit) \| ([^|]+?) \| ([^|]+?) \| /);
    if (row) rows.push({ reviewer: row[1], n: Number(row[2]), part: Boolean(row[3]), raw: row[4], issue: row[5].trim(), issueSev: row[6].trim() });
  });
  return { lines, issues, rows };
}

function evaluate(report, open) {
  const fails = [];
  const r = parse(report);
  const o = parse(open);

  // 1. The resolved marker is the first status line, above the findings.
  const statusLine = r.lines.find((l) => l.startsWith("Status:"));
  if (!statusLine) fails.push("no Status line");
  else {
    if (!/^Status: resolved — round 3 \(operator decision: "auto accept, with verification gates", 2026-12-16\)\.$/.test(statusLine)) {
      fails.push(`Status line is not the round-3 resolution: ${JSON.stringify(statusLine)}`);
    }
    const firstIssue = r.lines.findIndex((l) => l.startsWith("### [Issue "));
    if (r.lines.indexOf(statusLine) > firstIssue) fails.push("Status line sits below the first issue");
  }
  if (!open.includes("| Status | **open. Awaiting the operator decision.** |")) fails.push("baseline is not the open report (no open status row)");

  // 2. Every issue of the round is present exactly once, in order, none added.
  const ids = r.issues.map((i) => i.id);
  for (const id of EXPECTED_IDS) {
    if (ids.filter((x) => x === id).length !== 1) fails.push(`issue ${id} appears ${ids.filter((x) => x === id).length} times`);
  }
  for (const id of ids) if (!EXPECTED_IDS.includes(id)) fails.push(`unexpected issue ${id}`);
  if (ids.join() !== EXPECTED_IDS.join()) fails.push("issue order differs from B, M, N with ascending numbers");

  // 3. Triage: 31 applied, exactly N-23 and N-24 contested, nothing else.
  const applied = r.issues.filter((i) => i.applied);
  const contested = r.issues.filter((i) => i.contested);
  if (applied.length !== 31) fails.push(`${applied.length} issues carry the applied line, expected 31`);
  if (contested.map((i) => i.id).join() !== CONTEST_IDS.join()) fails.push(`contested issues are ${contested.map((i) => i.id).join(",")}, expected N-23, N-24`);
  for (const issue of r.issues) {
    if (issue.applied === issue.contested) fails.push(`${issue.id} must carry exactly one resolution line`);
    if (issue.propose !== issue.applied) fails.push(`${issue.id}: PROPOSE FIX and the applied line disagree`);
    if (issue.contest !== issue.contested) fails.push(`${issue.id}: CONTEST and its resolution line disagree`);
  }
  if (!report.includes("| Suggestions | 31 `PROPOSE FIX`, 2 `CONTEST`, 0 `ESCALATE`, 0 `DECLINE` |")) {
    fails.push("triage row does not state 31 / 2 / 0 / 0");
  }
  const sevCount = (s) => r.issues.filter((i) => i.severity === s).length;
  if (sevCount("Blocker") !== 2 || sevCount("Major") !== 7 || sevCount("Nit") !== 24) fails.push(`severity counts ${sevCount("Blocker")}/${sevCount("Major")}/${sevCount("Nit")}, expected 2/7/24`);
  if (!report.includes("Issues: 33 (2 Blockers, 7 Majors, 24 Nit bundles)")) fails.push("summary line does not state 2 / 7 / 24");

  // 4. Severity discipline: an issue is exactly as severe as its most severe raw finding.
  const highest = {};
  for (const row of r.rows) {
    if (RANK[row.raw] < (RANK[highest[row.issue]] ?? Infinity)) highest[row.issue] = row.raw;
  }
  for (const issue of r.issues) {
    if (highest[issue.id] === undefined) { fails.push(`${issue.id} has no traceability row`); continue; }
    if (highest[issue.id] !== issue.severity) fails.push(`${issue.id} is ${issue.severity}, its most severe raw finding is ${highest[issue.id]}`);
  }
  const dropped = r.rows.filter((x) => x.issue.startsWith("—"));
  if (dropped.length !== 4) fails.push(`${dropped.length} settled-drop rows, expected 4`);

  // 5. Traceability matrix: 86 raw findings, 1..n per reviewer, plus exactly two "(part)" rows.
  const primary = r.rows.filter((x) => !x.part);
  if (primary.length !== 86) fails.push(`${primary.length} primary traceability rows, expected 86`);
  for (const reviewer of REVIEWERS) {
    const mine = primary.filter((x) => x.reviewer === reviewer).map((x) => x.n);
    if (mine.length !== RAW_COUNTS[reviewer]) fails.push(`${reviewer} has ${mine.length} raw findings, expected ${RAW_COUNTS[reviewer]}`);
    if (mine.join() !== mine.map((_, k) => k + 1).join()) fails.push(`${reviewer} raw ids are not 1..n: ${mine.join(",")}`);
  }
  for (const row of r.rows) {
    if (!EXPECTED_IDS.includes(row.issue) && !row.issue.startsWith("—")) fails.push(`row ${row.reviewer}-3-${row.n} maps to unknown issue ${row.issue}`);
  }
  const parts = r.rows.filter((x) => x.part).map((x) => `${x.reviewer}->${x.issue}`).sort();
  if (parts.join() !== "design->N-2,zoom-out->N-16") fails.push(`(part) rows are ${parts.join(",")}`);
  if (!report.includes("## Traceability Matrix (86 / 86 raw findings mapped)")) fails.push("matrix heading does not state 86 / 86");
  if (o.rows.length !== r.rows.length) fails.push(`traceability rows changed ${o.rows.length} -> ${r.rows.length}`);

  // 6. The loop decision states the churn test, and the record of the demoted issue is present.
  for (const text of [
    "**Round verdict** | **NOT CLEAN.**",
    "69 of the 95 round-3 edits do, in 26 of the 33 issues",
    "Severity discipline: each issue carries the highest severity among its raw findings.",
    "**Corrections made during verification, before anything was installed**",
  ]) {
    if (!report.includes(text)) fails.push(`loop decision or verification log lacks ${JSON.stringify(text)}`);
  }

  // 7. Resolution notes: six numbered sections.
  for (const heading of ["**1. What was applied**", "**2. Not adopted, recorded with the issue that absorbed the finding**",
    "**3. Contested on evidence**", "**4. Operator decisions**", "**5. Verification**", "**6. Revert path**"]) {
    if (!report.includes(heading)) fails.push(`missing heading ${JSON.stringify(heading)}`);
  }
  if (!report.includes("| Total | 33 | 31 | 2 | 95 |")) fails.push("the applied-counts table does not total 33 / 31 / 2 / 95");

  // 8. Lossless: every line of the open report survives, except its open status row.
  const changedAllowed = (l) => l.startsWith("| Status | **open. Awaiting the operator decision.** |");
  const lost = o.lines.filter((l) => l.trim() && !changedAllowed(l) && !r.lines.includes(l));
  for (const l of lost.slice(0, 5)) fails.push(`open-report line lost: ${JSON.stringify(l.slice(0, 120))}`);
  if (lost.length) fails.push(`${lost.length} open-report line(s) lost`);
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

  // Negative control 1: the same evaluation must reject the open report.
  if (evaluate(open, open).length === 0) fails.push("negative control failed: the evaluation accepted the open report");
  // Negative control 2: one removed resolution line must fail.
  if (report.includes(APPLIED_LINE)) {
    const at = report.indexOf(APPLIED_LINE);
    const mutated = report.slice(0, at) + report.slice(at + APPLIED_LINE.length);
    if (evaluate(mutated, open).length === 0) fails.push("negative control failed: the evaluation accepted a report with an applied line removed");
  }
  // Negative control 3: a promoted severity must fail (the defect this round actually had).
  const promoted = report.replace(/^### \[Issue N-22\] \[`([^`]+)`\] - Severity: Nit$/m, "### [Issue N-22] [`$1`] - Severity: Major");
  if (promoted !== report && evaluate(promoted, open).length === 0) fails.push("negative control failed: the evaluation accepted a promoted severity");

  if (fails.length) {
    for (const f of fails) console.error("report verification: " + f);
    console.error(`report verification failed: ${fails.length} problem(s)`);
    process.exit(1);
  }
  const r = parse(report);
  console.log(
    `report verification passed: resolved, ${r.issues.length} issues (31 applied, 2 contested), severities 2/7/24 match the raw findings, ` +
    `${r.rows.filter((x) => !x.part).length} traceability rows plus 2 part rows, resolution notes 1..6, ` +
    `lossless against the open report, 3 negative controls ok`,
  );
}

main();
