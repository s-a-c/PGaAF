import fs from "node:fs";
import path from "node:path";

const docsDir = "/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/03-research";
const errors = [];

const files = [
  "0302-v2-archive-adversarial-audit.md",
  "0304-v2-adr-survival-and-elimination-matrix.md",
  "0307-pg19-server-only-relational-invariants.md",
  "0308-rust-only-all-surfaces-contradiction-analysis.md",
  "0311-irreducible-axiom-core-and-concepts-brief.md",
  "0313-stage2-grill-and-wayfinder-seed.md",
];

const BANNED_GLAZING = /\b(brilliant|spot-on|seamless|seamlessly|blazingly|effortlessly)\b/i;

for (const f of files) {
  const full = path.join(docsDir, f);
  if (!fs.existsSync(full)) {
    errors.push(`Missing file: ${f}`);
    continue;
  }
  const text = fs.readFileSync(full, "utf8");
  const citeMatches = text.match(/(?:ADR-\d{3}|repos\/pgaaf-[a-z0-9-]+|docs\/[a-z0-9/_.-]+|237b530|c047c9c)/g) ?? [];
  if (citeMatches.length < 3) {
    errors.push(`Insufficient archive citations in ${f} (found ${citeMatches.length}, need >= 3)`);
  }
  const glaze = text.match(BANNED_GLAZING);
  if (glaze) {
    errors.push(`Banned promotional or glazing term "${glaze[0]}" in ${f}`);
  }
}

const surfPath = path.join(docsDir, "0308-rust-only-all-surfaces-contradiction-analysis.md");
if (fs.existsSync(surfPath)) {
  const surfText = fs.readFileSync(surfPath, "utf8");
  for (const s of ["CLI", "TUI", "Web", "Native", "HTTP", "MCP", "Rex"]) {
    if (!surfText.includes(s)) {
      errors.push(`0308 missing UI surface coverage: ${s}`);
    }
  }
}

const briefPath = path.join(docsDir, "0311-irreducible-axiom-core-and-concepts-brief.md");
if (fs.existsSync(briefPath)) {
  const briefText = fs.readFileSync(briefPath, "utf8");
  for (const sec of ["Overview", "Analysis", "Goals", "Alternatives", "Key Decisions"]) {
    if (!briefText.includes(sec)) {
      errors.push(`0311 missing EGM concepts_brief section: ${sec}`);
    }
  }
}

const seedPath = path.join(docsDir, "0313-stage2-grill-and-wayfinder-seed.md");
if (fs.existsSync(seedPath)) {
  const seedText = fs.readFileSync(seedPath, "utf8");
  if (!seedText.includes("Linear") || !seedText.includes("wayfinder:map")) {
    errors.push("0313 missing Linear Initiative / wayfinder:map seed coverage");
  }
}

if (errors.length > 0) {
  console.error(`ADVERSARIAL_EVIDENCE_FAILED (${errors.length} errors):`);
  for (const e of errors) console.error(`  - ${e}`);
  process.exit(1);
}

console.log("ADVERSARIAL_EVIDENCE_VERIFIED");
