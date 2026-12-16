"""List every file:line citation on the lines that the round-3 patch added or changed.

Usage: python3 cites.py <before.md> <after.md>
Prints one block per unique citation with the cited source lines, so each can be checked by eye.
Exits 1 when a cited file or line range does not resolve.
"""
import difflib
import os
import re
import sys

REPO = "/Users/s-a-c/Projects/s-a-c/PGaAF/main"
REG = os.path.expanduser("~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f")

CITE = re.compile(r"(?<![A-Za-z0-9_./-])((?:~/[\w./-]+|\$HOME/[\w./-]+|REG/[\w./-]+|[\w-]+(?:/[\w.*{}-]+)+\.[A-Za-z0-9]+|\.{2}/[\w./-]+|CODING_STANDARDS\.md|GLOSSARY\.md|README\.md|Cargo\.lock|Cargo\.toml))((?::\d+(?:-\d+)?)(?:,\s*\d+(?:-\d+)?)*)")
BARE = re.compile(r"(?<![\w.)])(`\s?)(:\d+(?:-\d+)?(?:,\s*\d+(?:-\d+)?)*)")


def resolve(path):
    if path.startswith("~/"):
        return os.path.expanduser(path)
    if path.startswith("$HOME/"):
        return os.path.expanduser(path)
    if path.startswith("REG/"):
        return os.path.join(REG, path[4:])
    if path.startswith("../"):
        return os.path.normpath(os.path.join(REPO, "docs/superpowers/plans", path))
    return os.path.join(REPO, path)


def spans(nums):
    for part in re.split(r",\s*", nums.lstrip(":")):
        a, _, b = part.partition("-")
        yield int(a), int(b or a)


def main():
    before = open(sys.argv[1], encoding="utf-8").read().split("\n")
    after = open(sys.argv[2], encoding="utf-8").read().split("\n")
    changed = []
    sm = difflib.SequenceMatcher(None, before, after, autojunk=False)
    for tag, _i1, _i2, j1, j2 in sm.get_opcodes():
        if tag in ("replace", "insert"):
            changed.extend(range(j1, j2))

    seen = {}
    bad = 0
    for j in changed:
        line = after[j]
        for m in CITE.finditer(line):
            key = (m.group(1), m.group(2))
            seen.setdefault(key, []).append(j + 1)
        for m in BARE.finditer(line):
            if ":" not in m.group(2):
                continue
    print(f"changed lines: {len(changed)}; unique citations: {len(seen)}")
    for (path, nums), plan_lines in sorted(seen.items()):
        full = resolve(path)
        if not os.path.isfile(full):
            print(f"\n✗ {path}{nums}  (plan L{sorted(set(plan_lines))})  FILE NOT FOUND -> {full}")
            bad += 1
            continue
        src = open(full, encoding="utf-8", errors="replace").read().split("\n")
        out = []
        ok = True
        for a, b in spans(nums):
            if b > len(src) or a < 1 or a > b:
                ok = False
                out.append(f"   ✗ range {a}-{b} outside file (1-{len(src)})")
                continue
            for n in range(a, min(b, a + 3) + 1):
                out.append(f"   {n}: {src[n - 1][:150]}")
            if b > a + 3:
                out.append(f"   … ({b - a - 3} more lines to {b})")
        mark = "✓" if ok else "✗"
        bad += 0 if ok else 1
        print(f"\n{mark} {path}{nums}  (plan L{sorted(set(plan_lines))[:4]})")
        print("\n".join(out))
    print(f"\nunresolved: {bad}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
