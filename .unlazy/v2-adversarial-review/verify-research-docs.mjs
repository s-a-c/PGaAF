import fs from "node:fs";
import path from "node:path";

const args = process.argv.slice(2);
let docsDir = "/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs";
for (let i = 0; i < args.length; i++) {
  if (args[i] === "--docs-dir" && args[i + 1]) {
    docsDir = path.resolve(args[i + 1]);
    i++;
  }
}

const REQUIRED_FILES = [
  "01-contents.md",
  "98-index.md",
  "03-research/0301-contents.md",
  "03-research/0302-v2-archive-adversarial-audit.md",
  "03-research/0304-v2-adr-survival-and-elimination-matrix.md",
  "03-research/0307-pg19-server-only-relational-invariants.md",
  "03-research/0308-rust-only-all-surfaces-contradiction-analysis.md",
  "03-research/0311-irreducible-axiom-core-and-concepts-brief.md",
  "03-research/0313-stage2-grill-and-wayfinder-seed.md",
  "03-research/0398-index.md",
];

const SUBSTANTIVE_DOCS = [
  "03-research/0302-v2-archive-adversarial-audit.md",
  "03-research/0304-v2-adr-survival-and-elimination-matrix.md",
  "03-research/0307-pg19-server-only-relational-invariants.md",
  "03-research/0308-rust-only-all-surfaces-contradiction-analysis.md",
  "03-research/0311-irreducible-axiom-core-and-concepts-brief.md",
  "03-research/0313-stage2-grill-and-wayfinder-seed.md",
];

const VALID_TYPES = new Set([
  "concept",
  "playbook",
  "reference",
  "entity",
  "decision",
  "spec",
  "plan",
  "research",
  "report",
  "index",
  "contents",
  "handoff",
]);

const EXPECTED_FM_KEYS = [
  "type",
  "title",
  "description",
  "tags",
  "timestamp",
  "provenance",
  "status",
];

const errors = [];
function fail(msg) {
  errors.push(msg);
}

function walkFiles(dir, relBase = "") {
  if (!fs.existsSync(dir)) return [];
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name.startsWith(".")) continue;
    const rel = relBase ? `${relBase}/${entry.name}` : entry.name;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push({ type: "dir", rel, name: entry.name, full });
      out.push(...walkFiles(full, rel));
    } else if (entry.isFile()) {
      out.push({ type: "file", rel, name: entry.name, full });
    }
  }
  return out;
}

function githubSlug(headingText) {
  return headingText
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s-]/gu, "")
    .replace(/\s+/g, "-");
}

function stripFences(content) {
  const lines = content.split(/\r?\n/);
  const out = [];
  let inFence = false;
  let fenceChar = "";
  let fenceLen = 0;
  for (const line of lines) {
    const m = line.match(/^ {0,3}(`{3,}|~{3,})/);
    if (!inFence && m) {
      inFence = true;
      fenceChar = m[1][0];
      fenceLen = m[1].length;
      out.push("");
      continue;
    }
    if (inFence) {
      const closeRe = new RegExp(`^ {0,3}${fenceChar}{${fenceLen},}\\s*$`);
      if (closeRe.test(line)) {
        inFence = false;
      }
      out.push("");
      continue;
    }
    out.push(line);
  }
  return out.join("\n");
}

function extractMermaidBlocks(content) {
  const lines = content.split(/\r?\n/);
  const blocks = [];
  for (let i = 0; i < lines.length; i++) {
    const m = lines[i].match(/^ {0,3}(`{3,})mermaid\s*$/);
    if (m) {
      const fenceLen = m[1].length;
      const startLine = i;
      const bodyLines = [];
      let endLine = -1;
      for (let j = i + 1; j < lines.length; j++) {
        if (new RegExp(`^ {0,3}\`{${fenceLen},}\\s*$`).test(lines[j])) {
          endLine = j;
          break;
        }
        bodyLines.push(lines[j]);
      }
      if (endLine === -1) {
        blocks.push({ startLine, endLine: lines.length - 1, body: bodyLines.join("\n"), afterLines: [] });
        break;
      }
      const afterLines = lines.slice(endLine + 1, endLine + 4);
      blocks.push({ startLine, endLine, body: bodyLines.join("\n"), afterLines });
      i = endLine;
    }
  }
  return blocks;
}

if (!fs.existsSync(docsDir)) {
  fail(`docs directory does not exist: ${docsDir}`);
} else {
  // 1. Required files
  for (const rel of REQUIRED_FILES) {
    const full = path.join(docsDir, rel);
    if (!fs.existsSync(full)) {
      fail(`Missing required file: ${rel}`);
    } else if (fs.statSync(full).size === 0) {
      fail(`Empty required file: ${rel}`);
    }
  }

  // 2. Prefix grammar for all entries (exempting docs/agents/ per s-a-c-doc-tree-prefixes §6.1)
  const entries = walkFiles(docsDir);
  for (const entry of entries) {
    if (entry.rel === "agents" || entry.rel.startsWith("agents/")) continue;
    const parts = entry.rel.split("/");
    let expectedParentPrefix = "";
    for (let i = 0; i < parts.length - 1; i++) {
      const m = parts[i].match(/^(\d+)-/);
      if (m) expectedParentPrefix = m[1];
    }
    const m = entry.name.match(/^(\d+)-/);
    if (!m) {
      fail(`Missing numeric prefix: ${entry.rel}`);
      continue;
    }
    const prefix = m[1];
    if (expectedParentPrefix && !prefix.startsWith(expectedParentPrefix)) {
      fail(`Prefix ${prefix} does not inherit parent prefix ${expectedParentPrefix}: ${entry.rel}`);
    }
    const tailStr = prefix.slice(expectedParentPrefix.length);
    if (tailStr.length !== 2) {
      fail(`Appended tail must be 2 digits (got "${tailStr}"): ${entry.rel}`);
      continue;
    }
    const tail = Number.parseInt(tailStr, 10);
    if (tail === 0) {
      fail(`Reserved tail 00 used: ${entry.rel}`);
    }
    const div3or5 = tail % 3 === 0 || tail % 5 === 0;
    if (entry.type === "dir" && !div3or5) {
      fail(`Folder tail ${tailStr} must be divisible by 3 or 5: ${entry.rel}`);
    }
    if (entry.type === "file" && div3or5) {
      fail(`File tail ${tailStr} must not be divisible by 3 or 5: ${entry.rel}`);
    }
  }

  // Build heading anchor map for all markdown files first
  const fileAnchors = new Map();
  const fileContents = new Map();

  for (const entry of entries) {
    if (entry.type !== "file" || !entry.name.endsWith(".md")) continue;
    const raw = fs.readFileSync(entry.full, "utf8");
    fileContents.set(entry.rel, raw);
    const bodyNoFm = raw.replace(/^---\r?\n[\s\S]*?\r?\n---\r?\n?/, "");
    const stripped = stripFences(bodyNoFm);
    const anchors = new Set();
    for (const line of stripped.split(/\r?\n/)) {
      const hm = line.match(/^(#{1,6})\s+(.+)$/);
      if (hm) {
        anchors.add(githubSlug(hm[2]));
      }
    }
    fileAnchors.set(entry.rel, anchors);
  }

  // 3-6. Per-file frontmatter, headings, TOC, Mermaid, links
  for (const [rel, raw] of fileContents.entries()) {
    const fmMatch = raw.match(/^---\r?\n([\s\S]*?)\r?\n---\r?\n?([\s\S]*)$/);
    if (!fmMatch) {
      fail(`Missing YAML frontmatter: ${rel}`);
      continue;
    }
    const fmText = fmMatch[1];
    const body = fmMatch[2];
    if (/\\\[/.test(fmText)) {
      fail(`Backslash-escaped YAML list in frontmatter: ${rel}`);
    }
    const fmLines = fmText.split(/\r?\n/).filter((l) => l.trim().length > 0);
    const fmKeys = [];
    const fmMap = new Map();
    for (const l of fmLines) {
      const km = l.match(/^([a-zA-Z0-9_]+):\s*(.*)$/);
      if (km) {
        fmKeys.push(km[1]);
        fmMap.set(km[1], km[2].trim().replace(/^["']|["']$/g, ""));
      }
    }
    for (let i = 0; i < EXPECTED_FM_KEYS.length; i++) {
      if (fmKeys[i] !== EXPECTED_FM_KEYS[i]) {
        fail(`Frontmatter key #${i + 1} expected "${EXPECTED_FM_KEYS[i]}", got "${fmKeys[i] ?? "missing"}": ${rel}`);
        break;
      }
    }
    const docType = fmMap.get("type");
    if (!VALID_TYPES.has(docType)) {
      fail(`Invalid frontmatter type "${docType}": ${rel}`);
    }
    const ts = fmMap.get("timestamp") ?? "";
    if (!/^\d{4}-\d{2}-\d{2}$/.test(ts)) {
      fail(`Invalid timestamp "${ts}": ${rel}`);
    }
    const title = fmMap.get("title") ?? "";

    // Headings and TOC
    const stripped = stripFences(body);
    const lines = stripped.split(/\r?\n/);
    const h1s = [];
    const subHeadings = [];
    for (const line of lines) {
      const hm = line.match(/^(#{1,4})\s+(.+)$/);
      if (!hm) continue;
      const level = hm[1].length;
      const text = hm[2].trim();
      if (/[\uFE0E\uFE0F]/.test(text)) {
        fail(`Emoji variation selector in heading "${text}": ${rel}`);
      }
      if (level === 1) {
        h1s.push(text);
      } else {
        subHeadings.push({ level, text, slug: githubSlug(text) });
        if (level === 2 && !/^\d+\.\s+/.test(text)) {
          fail(`H2 heading not numbered ("${text}"): ${rel}`);
        }
        if (level === 3 && !/^\d+\.\d+\.\s+/.test(text)) {
          fail(`H3 heading not numbered ("${text}"): ${rel}`);
        }
        if (level === 4 && !/^\d+\.\d+\.\d+\.\s+/.test(text)) {
          fail(`H4 heading not numbered ("${text}"): ${rel}`);
        }
      }
    }
    if (h1s.length !== 1) {
      fail(`Expected exactly 1 H1, found ${h1s.length}: ${rel}`);
    } else if (h1s[0] !== title) {
      fail(`H1 "${h1s[0]}" does not match frontmatter title "${title}": ${rel}`);
    }

    // Collapsible TOC immediately after H1 (exempt for docs/agents/ per §6.1)
    if (subHeadings.length > 0 && !rel.startsWith("agents/")) {
      const detailsMatch = body.match(/<details>[\s\S]*?<\/details>/);
      if (!detailsMatch) {
        fail(`Missing collapsible <details> TOC: ${rel}`);
      } else {
        const tocBlock = detailsMatch[0];
        for (const h of subHeadings) {
          if (!tocBlock.includes(`(#${h.slug})`)) {
            fail(`TOC missing link (#${h.slug}) for heading "${h.text}": ${rel}`);
          }
        }
      }
    }

    // Mermaid checks
    const mermaidBlocks = extractMermaidBlocks(body);
    if (SUBSTANTIVE_DOCS.includes(rel) && mermaidBlocks.length < 3) {
      fail(`Expected >= 3 Mermaid diagrams, found ${mermaidBlocks.length}: ${rel}`);
    }
    for (let idx = 0; idx < mermaidBlocks.length; idx++) {
      const b = mermaidBlocks[idx];
      if (!b.body.trimStart().startsWith("---")) {
        fail(`Mermaid block #${idx + 1} missing YAML frontmatter: ${rel}`);
      }
      if (!/theme:\s*redux-dark-color/.test(b.body)) {
        fail(`Mermaid block #${idx + 1} missing theme redux-dark-color: ${rel}`);
      }
      if (!/fontSize:\s*16px/.test(b.body)) {
        fail(`Mermaid block #${idx + 1} missing fontSize 16px: ${rel}`);
      }
      if (!/background:\s*"#1e1e2e"/.test(b.body)) {
        fail(`Mermaid block #${idx + 1} missing Catppuccin Mocha background #1e1e2e: ${rel}`);
      }
      const hasSummary = b.afterLines.some((l) => l.trim().length > 0 && !l.trim().startsWith("#") && !l.trim().startsWith("```"));
      if (!hasSummary) {
        fail(`Mermaid block #${idx + 1} missing nearby text summary/caption: ${rel}`);
      }
    }

    // Relative link checks
    const linkRe = /(?<!!)\[[^\]]+\]\(([^)]+)\)/g;
    let lm;
    while ((lm = linkRe.exec(stripped)) !== null) {
      const target = lm[1].trim();
      if (/^(https?:|mailto:|file:)/i.test(target)) continue;
      const [filePart, anchorPart] = target.split("#");
      if (!filePart && anchorPart) {
        const anchors = fileAnchors.get(rel);
        if (!anchors?.has(anchorPart)) {
          fail(`Broken internal anchor "#${anchorPart}" in ${rel}`);
        }
        continue;
      }
      const resolved = path.posix.normalize(path.posix.join(path.posix.dirname(rel), filePart));
      const fullTarget = path.join(docsDir, resolved);
      if (!fs.existsSync(fullTarget)) {
        fail(`Broken relative link "${target}" (resolved "${resolved}") in ${rel}`);
      } else if (anchorPart) {
        const targetAnchors = fileAnchors.get(resolved);
        if (!targetAnchors?.has(anchorPart)) {
          fail(`Broken cross-file anchor "${target}" in ${rel}`);
        }
      }
    }
  }

  // 7. Navigation completeness
  const rootContents = fileContents.get("01-contents.md") ?? "";
  if (!rootContents.includes("03-research/0301-contents.md")) {
    fail("01-contents.md missing link to 03-research/0301-contents.md");
  }
  if (!rootContents.includes("98-index.md")) {
    fail("01-contents.md missing link to 98-index.md");
  }
  const rootIndex = fileContents.get("98-index.md") ?? "";
  if (!rootIndex.includes("03-research/0398-index.md")) {
    fail("98-index.md missing link to 03-research/0398-index.md");
  }
  const resContents = fileContents.get("03-research/0301-contents.md") ?? "";
  if (!resContents.includes("../01-contents.md")) {
    fail("03-research/0301-contents.md missing parent link ../01-contents.md");
  }
  for (const sib of [
    "0302-v2-archive-adversarial-audit.md",
    "0304-v2-adr-survival-and-elimination-matrix.md",
    "0307-pg19-server-only-relational-invariants.md",
    "0308-rust-only-all-surfaces-contradiction-analysis.md",
    "0311-irreducible-axiom-core-and-concepts-brief.md",
    "0313-stage2-grill-and-wayfinder-seed.md",
    "0398-index.md",
  ]) {
    if (!resContents.includes(sib)) {
      fail(`03-research/0301-contents.md missing sibling link ${sib}`);
    }
  }
  const resIndex = fileContents.get("03-research/0398-index.md") ?? "";
  for (const sub of [
    "0302-v2-archive-adversarial-audit.md",
    "0304-v2-adr-survival-and-elimination-matrix.md",
    "0307-pg19-server-only-relational-invariants.md",
    "0308-rust-only-all-surfaces-contradiction-analysis.md",
    "0311-irreducible-axiom-core-and-concepts-brief.md",
    "0313-stage2-grill-and-wayfinder-seed.md",
  ]) {
    if (!resIndex.includes(sub)) {
      fail(`03-research/0398-index.md missing index link to ${sub}`);
    }
  }

  // 8. 58-ADR coverage in 0304
  const adrDoc = fileContents.get("03-research/0304-v2-adr-survival-and-elimination-matrix.md") ?? "";
  const adrLines = adrDoc.split(/\r?\n/);
  for (let n = 1; n <= 58; n++) {
    const id = `ADR-${String(n).padStart(3, "0")}`;
    const row = adrLines.find((l) => l.includes(`| ${id}`) && /\b(KEEP|REDUCE|REPLACE|DROP)\b/.test(l));
    if (!row) {
      fail(`0304 missing disposition table row for ${id}`);
    }
  }
}

if (errors.length > 0) {
  console.error(`RESEARCH_DOCS_FAILED (${errors.length} errors):`);
  for (const e of errors) console.error(`  - ${e}`);
  process.exit(1);
}

console.log("RESEARCH_DOCS_VERIFIED");
