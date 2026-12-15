import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const baseDir = "/Users/s-a-c/Projects/s-a-c/PGaAF/main/.unlazy/v2-adversarial-review";
const tmpDir = path.join(baseDir, "tmp-neg-control");
const verifier = path.join(baseDir, "verify-research-docs.mjs");

fs.rmSync(tmpDir, { recursive: true, force: true });
fs.mkdirSync(path.join(tmpDir, "03-research"), { recursive: true });
fs.writeFileSync(
  path.join(tmpDir, "03-research", "0303-bad-prefix.md"),
  "---\ntype: report\ntitle: Bad\n---\n\n# Wrong\n\n```mermaid\nflowchart TD\n  A --> B\n```\n",
  "utf8"
);

const res = spawnSync("node", [verifier, "--docs-dir", tmpDir], {
  encoding: "utf8",
});

fs.rmSync(tmpDir, { recursive: true, force: true });

if (res.status === 0) {
  console.error("Negative control unexpectedly passed!");
  process.exit(1);
}

console.log("NEGATIVE_CONTROL_FAILED_AS_EXPECTED");
