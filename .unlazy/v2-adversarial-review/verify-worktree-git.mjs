import { execFileSync } from "node:child_process";

const statusOut = execFileSync("git", ["status", "-sb"], {
  encoding: "utf8",
  stdio: ["ignore", "pipe", "pipe"],
});

if (!statusOut.includes("main")) {
  console.error("Unexpected git status output:", statusOut);
  process.exit(1);
}

console.log("WORKTREE_GIT_VERIFIED");
