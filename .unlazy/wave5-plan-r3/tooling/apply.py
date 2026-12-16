"""Apply the round-3 edits to a copy of the plan. Never writes the plan in place.

Usage: python3 apply.py <as-reviewed-plan.md> <output.md>
Edits are 7-tuples (kind, start, end, anchor, payload, issue, location) with line numbers in the
as-reviewed file. They are applied bottom-up, so earlier ranges keep their numbers.
"""
import sys

sys.path.insert(0, "/tmp/pgaaf-egm-r3/report")
import r3_patch_lower as LOW  # noqa: E402
import r3_patch_upper as UP  # noqa: E402

src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
lines = text.split("\n")
assert lines[-1] == "", "plan must end with a newline"
n_orig = len(lines) - 1

ALL = LOW.EDITS + UP.EDITS
order = {id(e): i for i, e in enumerate(ALL)}
edits = sorted(ALL, key=lambda e: (-e[1], -e[2], order[id(e)]))

# Overlap check. Two edits may share a range only when the ranges are identical and neither is a
# replace; both then address the same original lines by index.
ranges = sorted(((e[1], e[2], e[0], i) for i, e in enumerate(edits)))
for (a1, b1, k1, _), (a2, b2, k2, _) in zip(ranges, ranges[1:]):
    if a2 <= b1:
        ok = a1 == a2 and b1 == b2 and "replace" not in (k1, k2)
        assert ok, f"overlap {a1}-{b1} ({k1}) and {a2}-{b2} ({k2})"

errors = []
applied = 0
for kind, start, end, anchor, payload, _issue, _loc in edits:
    assert 1 <= start <= end <= n_orig, (start, end, n_orig)
    lo, hi = start - 1, end  # python slice
    span = lines[lo:hi]
    if anchor == "":
        if any(l.strip() for l in span):
            errors.append(f"L{start}-{end}: expected a blank line, got {span!r}")
            continue
    elif not any(anchor in l for l in span):
        errors.append(f"L{start}-{end}: anchor not found: {anchor!r}")
        continue
    if kind == "replace":
        lines[lo:hi] = [] if payload == "" else payload.split("\n")
    elif kind == "append":
        lines[lo:hi] = span + payload.split("\n")
    elif kind == "prepend":
        lines[lo:hi] = payload.split("\n") + span
    elif kind == "sub":
        old, new = payload
        joined = "\n".join(span)
        c = joined.count(old)
        if c != 1:
            errors.append(f"L{start}-{end}: old substring occurs {c} times: {old[:70]!r}")
            continue
        lines[lo:hi] = joined.replace(old, new).split("\n")
    else:
        raise ValueError(kind)
    applied += 1

if errors:
    print("\n".join(errors))
    sys.exit(1)

open(dst, "w", encoding="utf-8").write("\n".join(lines))
print(f"applied {applied} of {len(edits)} edits: {n_orig} -> {len(lines) - 1} lines")
