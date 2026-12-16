"""Re-apply the round-3 patch to a copy and compare structural invariants with the as-reviewed plan.

Usage: python3 check.py <before.md> <after.md>
Exits 1 when a structural check fails.
"""

import os
import re
import subprocess
import sys

sys.path.insert(0, "/tmp/pgaaf-egm-r3/report")

LINT = "/Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py"
REPO = "/Users/s-a-c/Projects/s-a-c/PGaAF/main"


def load(path):
    text = open(path, encoding="utf-8").read()
    return text, text.split("\n")


def links(lines):
    return sorted(m for line in lines for m in re.findall(r"\]\(([^)]+)\)", line))


def fences(lines):
    out, open_at, lang = [], None, None
    for n, line in enumerate(lines, 1):
        m = re.match(r"^(\s*)```(\S*)\s*$", line)
        if not m:
            continue
        if open_at is None:
            open_at, lang = n, m.group(2)
        else:
            out.append((open_at, n, lang))
            open_at = None
    return out, open_at


def fence_bodies(lines, blocks):
    return ["\n".join(l.strip() for l in lines[s:e - 1]) for (s, e, _lang) in blocks]


def heads(lines):
    return {h: sum(1 for l in lines if l.startswith("#" * h + " ")) for h in (1, 2, 3, 4)}


def tasks(lines):
    return [l for l in lines if l.startswith("### Task")]


def steps(lines):
    return re.findall(r"^- \[ \] \*\*Step (\d+)", "\n".join(lines), flags=re.M)


def checkbox_lines(lines):
    return sum(1 for l in lines if l.startswith("- [ ]") or l.startswith("- [x]"))


def tables(lines):
    """Return a list of (n_columns) per table row, so ragged tables show up."""
    out = []
    for n, line in enumerate(lines, 1):
        if line.startswith("|"):
            cells = line.strip().strip("|").split("|")
            out.append((n, len(cells)))
    return out


def main():
    before, after = sys.argv[1], sys.argv[2]
    rc = subprocess.run(
        [sys.executable, "/tmp/pgaaf-egm-r3/report/apply.py", before, after],
        capture_output=True, text=True,
    )
    print(rc.stdout.strip() or rc.stderr.strip())
    if rc.returncode != 0:
        return 1

    bt, bl = load(before)
    at, al = load(after)
    failures = []

    bf, bopen = fences(bl)
    af, aopen = fences(al)
    print(f"fences: {len(bf)} -> {len(af)} blocks; unclosed fence: {aopen}")
    if aopen is not None:
        failures.append("unclosed code fence")
    if sorted(l for (_s, _e, l) in bf) != sorted(l for (_s, _e, l) in af):
        failures.append("fence language set changed")

    # Fence bodies must be identical after indentation is stripped (the TOML fixtures moved, not changed).
    if fence_bodies(bl, bf) != fence_bodies(al, af):
        failures.append("a fence body changed")

    blinks, alinks = links(bl), links(al)
    missing = [l for l in blinks if l not in alinks]
    added = [l for l in alinks if l not in blinks]
    print(f"links: {len(blinks)} -> {len(alinks)}; removed {len(missing)}; added {len(added)}")
    if missing:
        failures.append(f"links removed: {missing}")
    plan_dir = os.path.join(REPO, "docs/superpowers/plans")
    for l in added:
        if l.startswith("http"):
            continue
        target = os.path.normpath(os.path.join(plan_dir, l.split("#")[0]))
        if not os.path.exists(target):
            failures.append(f"added link does not resolve: {l}")

    print(f"headings: {heads(bl)} -> {heads(al)}")
    print(f"tasks: {len(tasks(bl))} -> {len(tasks(al))}")
    if tasks(bl) != tasks(al):
        failures.append("task headings changed")

    # Step numbering must stay contiguous 1..n inside every task.
    per_task, cur = [], []
    for line in al:
        if line.startswith("### Task"):
            if cur:
                per_task.append(cur)
            cur = []
        m = re.match(r"^- \[ \] \*\*Step (\d+)", line)
        if m:
            cur.append(int(m.group(1)))
    if cur:
        per_task.append(cur)
    bad = [s for s in per_task if s != list(range(1, len(s) + 1))]
    print(f"step sequences: {per_task}")
    if bad:
        failures.append(f"non-contiguous step numbering: {bad}")

    print(f"checkbox lines: {checkbox_lines(bl)} -> {checkbox_lines(al)}")

    # Tables: every row carries the same number of cells as the row above it inside one table.
    rows = dict(tables(al))
    ragged = [n for n in sorted(rows) if (n - 1) in rows and rows[n] != rows[n - 1]]
    print(f"table rows: {len(rows)}; ragged rows: {ragged}")
    if ragged:
        failures.append(f"ragged table rows: {ragged}")

    # JS fence must fit the inline-script cap the plan pins (2,048 bytes).
    js = [(s, e) for (s, e, lang) in af if lang == "js"]
    if len(js) != 1:
        failures.append(f"expected exactly one js fence, found {len(js)}")
    else:
        body = "\n".join(al[js[0][0]:js[0][1] - 1])
        print(f"js fence: lines {js[0][0]+1}-{js[0][1]}, {len(body.encode('utf-8'))} bytes (cap 2048)")
        if len(body.encode("utf-8")) > 2048:
            failures.append("js fence exceeds 2048 bytes")
        for needle in ("EventSource('/web/events?schema='", "X-Requested-With", "r.textContent=t",
                       "commandForElement", "es.close()"):
            if needle not in body:
                failures.append(f"js fence lacks {needle!r}")

    # Every cross-reference that names a Task 6 step must point at an existing step.
    refs = sorted(set(int(n) for n in re.findall(r"Task 6 Step (\d+)", at)))
    print(f"Task 6 Step cross-references: {refs}")
    if any(r > len(per_task[-1]) for r in refs):
        failures.append("Task 6 step cross-reference out of range")

    lint = subprocess.run([sys.executable, LINT, "--disable", "synonym-rotation", after],
                          capture_output=True, text=True)
    tail = [l for l in (lint.stdout + lint.stderr).splitlines() if l.strip()]
    print("STE lint:", " | ".join(tail[-2:]))
    if lint.returncode != 0 or "0 violations" not in (lint.stdout + lint.stderr):
        failures.append("STE lint not at 0 violations")
        print(lint.stdout[-3000:])

    print("RESULT:", "OK" if not failures else "FAIL " + "; ".join(failures))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
