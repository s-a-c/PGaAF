import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const docsDir = path.resolve("/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs");
const steLint = "/Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py";

function findMd(dir) {
  if (!fs.existsSync(dir)) return [];
  const out = [];
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    if (e.name.startsWith(".")) continue;
    const full = path.join(dir, e.name);
    if (e.isDirectory()) out.push(...findMd(full));
    else if (e.isFile() && e.name.endsWith(".md")) out.push(full);
  }
  return out.sort();
}

const files = findMd(docsDir);
if (files.length === 0) {
  console.error("No markdown files found under", docsDir);
  process.exit(1);
}

try {
  execFileSync("python3", [steLint, "--baseline", "0", ...files], {
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  });
} catch (err) {
  if (err.stdout) process.stderr.write(err.stdout);
  if (err.stderr) process.stderr.write(err.stderr);
  process.exit(1);
}

console.log("STE_LINT_ALL_CLEAN");
