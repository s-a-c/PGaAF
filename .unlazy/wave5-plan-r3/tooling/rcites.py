"""Citation gate for the round-3 report data.

Extracts every `path:line[-line]` citation (and the `:line` continuations that follow one) from the
report data modules and prints the cited source lines, so each can be eyeballed against the claim.

Usage: python3 rcites.py [module ...]     (run from /tmp/pgaaf-egm-r3/report)
Exit status 1 when a citation does not resolve.
"""
import os
import re
import sys

REPO = "/Users/s-a-c/Projects/s-a-c/PGaAF/main"
REG = os.path.expanduser("~/.cargo/registry/src")
CIT = re.compile(r"((?:REG/)?[A-Za-z0-9_.\-/]+\.(?:rs|sql|toml|md|slint|json|sh|mjs|py))(?::((?:\d+(?:-\d+)?)(?:, ?\d+(?:-\d+)?)*)|:\S*)?")
CONT = re.compile(r":(\d+(?:-\d+)?(?:, ?\d+(?:-\d+)?)*)")


def resolve(path):
    if path.startswith("REG/"):
        hits = [os.path.join(REG, d, path[4:]) for d in os.listdir(REG)]
        hits = [h for h in hits if os.path.exists(h)]
        return hits[0] if hits else None
    if path.startswith("~"):
        return os.path.expanduser(path)
    for cand in (os.path.join(REPO, path), os.path.join(REPO, "docs", path), os.path.join(REPO, "docs", "superpowers", "plans", path)):
        if os.path.exists(cand):
            return cand
    return None


BASE = {}
for root, _dirs, files in os.walk(REPO):
    if "/target" in root or "/.git" in root or "/node_modules" in root:
        continue
    for f in files:
        BASE.setdefault(f, []).append(os.path.join(root, f))


def main(mods):
    bad = 0
    seen = 0
    for mod in mods:
        text = open(mod, encoding="utf-8").read()
        last_path = None
        # a bare `name.ext:NN` after a full path with the same basename refers to that file
        last_full = {}
        for m in re.finditer(r"`[^`\n]+`", text):
            tok = m.group(0)[1:-1]
            cm = CIT.fullmatch(tok)
            if cm:
                path, spec = cm.group(1), cm.group(2)
                full = resolve(path)
                if not full and "/" not in path and not path.startswith("REG/"):
                    full = last_full.get(path)
                    if full:
                        path = os.path.relpath(full, REPO)
                if full and not path.startswith("REG/"):
                    last_full[os.path.basename(path)] = full
                if spec is None:
                    # a bare path: must exist, and it is the referent for a following `:NNN`
                    print(f"{'OK ' if full else 'MISSING'} {path} (no line)")
                    if not full:
                        bad += 1
                    last_path = (path, full) if full else None
                    continue
                last_path = (path, full)
            else:
                km = CONT.fullmatch(tok)
                if tok.startswith(":") and not tok.startswith("://"):
                    if not km:
                        print(f"BAD REF {tok!r}")
                        bad += 1
                    elif not last_path:
                        print(f"ORPHAN REF {tok!r} (no preceding path)")
                        bad += 1
                    else:
                        path, full = last_path
                        spec = km.group(1)
                        print(f"--- (continuation) {path}")
                if not (tok.startswith(":") and not tok.startswith("://")) or not km or not last_path:
                    continue
                path, full = last_path
                spec = km.group(1)
            if not full:
                print(f"MISSING {path}")
                bad += 1
                continue
            lines = open(full, encoding="utf-8", errors="replace").read().split("\n")
            for part in spec.split(","):
                a, _, b = part.partition("-")
                a = int(a)
                b = int(b) if b else a
                seen += 1
                if b > len(lines):
                    print(f"OUT OF RANGE {path}:{a}-{b} (file has {len(lines)} lines)")
                    bad += 1
                    continue
                print(f"--- {path}:{a}-{b}")
                for n in range(a, b + 1):
                    print(f"{n:5d}| {lines[n - 1][:170]}")
    print(f"\nchecked {seen} line ranges, {bad} unresolved")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:] or ["d_issues.py"]))
