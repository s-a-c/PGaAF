"""Mechanical churn-scope check.

A round-3 finding is "at the scope of an applied fix" when the lines its fix changes were written by a
round-2 fix. This replays the round-2 patch forward on the round-2 as-reviewed file, records which lines
of the result (the round-3 as-reviewed file, 842 lines) each round-2 edit wrote, and intersects that with
the as-reviewed ranges of the round-3 edits.

Forward replay: edits are grouped by original range and applied top to bottom with a running offset, so
every recorded line number is a FINAL position. Groups of identical-range `sub` edits are applied in
module order, as the round-2 applier does.

Usage: python3 churn.py     (run from /tmp/pgaaf-egm-r3/report)
"""
import difflib
import json
import sys
from collections import defaultdict

sys.path.insert(0, "/tmp/pgaaf-egm-r3/report")
sys.path.insert(0, "/tmp/pgaaf-egm-r2/report")
import r2_patch_lower as R2L  # noqa: E402
import r2_patch_upper as R2U  # noqa: E402
import r3_patch_lower as LOW  # noqa: E402
import r3_patch_upper as UP  # noqa: E402

R2_BEFORE = "/tmp/pgaaf-egm-r2/plan.before-r2-apply.md"
R2_AFTER = "/Users/s-a-c/Projects/s-a-c/PGaAF/main/.unlazy/wave5-plan-r3/baseline/plan.as-reviewed.md"


def apply_one(kind, span, payload):
    """Return (new_span, written_offsets_relative_to_new_span)."""
    if kind == "replace":
        new = payload.split("\n")
        return new, list(range(len(new)))
    if kind == "append":
        add = payload.split("\n")
        return span + add, list(range(len(span), len(span) + len(add)))
    if kind == "prepend":
        add = payload.split("\n")
        return add + span, list(range(len(add)))
    if kind == "sub":
        old, new_s = payload
        joined = "\n".join(span)
        assert joined.count(old) == 1, old[:60]
        new = joined.replace(old, new_s).split("\n")
        sm = difflib.SequenceMatcher(a=span, b=new, autojunk=False)
        written = []
        for tag, _a1, _a2, b1, b2 in sm.get_opcodes():
            if tag != "equal":
                written.extend(range(b1, b2))
        return new, written
    raise ValueError(kind)


def main():
    before = open(R2_BEFORE, encoding="utf-8").read()
    lines = before.split("\n")
    assert lines[-1] == "", "plan must end with a newline"
    r2_all = R2L.EDITS + R2U.EDITS
    index = {id(e): i for i, e in enumerate(r2_all)}
    order = {id(e): i for i, e in enumerate(r2_all)}
    # the round-2 applier's order: bottom-up, same start by -end, then module order
    bottom_up = sorted(r2_all, key=lambda e: (-e[1], order[id(e)]))
    groups = defaultdict(list)
    for e in bottom_up:
        groups[(e[1], e[2])].append(e)
    # identical ranges are the only allowed overlap, so a group is one (start, end)
    for key in groups:
        assert len({(e[1], e[2]) for e in groups[key]}) == 1

    offset = 0
    written_by = defaultdict(set)
    r2_info = []
    for (s, e) in sorted(groups):
        lo = s - 1 + offset
        hi = e + offset
        span = lines[lo:hi]
        original = list(span)
        cur = list(span)
        per_edit = []
        for edit in groups[(s, e)]:
            kind, _s, _e, _anchor, payload = edit
            cur, written = apply_one(kind, cur, payload)
            per_edit.append((index[id(edit)], kind, payload, written))
        # a later sub in the same group may rewrite lines an earlier one wrote: the group is the unit
        lines[lo:hi] = cur
        sm = difflib.SequenceMatcher(a=original, b=cur, autojunk=False)
        written = []
        for tag, _a1, _a2, b1, b2 in sm.get_opcodes():
            if tag != "equal":
                written.extend(range(s + offset + b1, s + offset + b2))
        members = [p[0] for p in per_edit]
        for ln in written:
            written_by[ln].update(members)
        r2_info.append({
            "members": members,
            "kinds": [p[1] for p in per_edit],
            "orig": [s, e],
            "final": [s + offset, s + offset + len(cur) - 1],
            "written": written,
            "first": per_edit[-1][2].strip().split("\n")[0][:100] if per_edit[-1][1] != "sub" else ("~ " + per_edit[-1][2][1].strip().split("\n")[0][:96]),
        })
        offset += len(cur) - (e - s + 1)

    after = "\n".join(lines)
    assert after == open(R2_AFTER, encoding="utf-8").read(), "round-2 replay does not reproduce the round-3 as-reviewed file"
    n_r2 = len(after.split("\n")) - 1

    r3 = LOW.EDITS + UP.EDITS
    out = []
    for n, (kind, s, e, anchor, payload, issue, loc) in enumerate(r3):
        if kind == "append":
            touched = [e, e + 1]
        elif kind == "prepend":
            touched = [s - 1, s]
        else:
            touched = list(range(s, e + 1))
        hit = defaultdict(int)
        for ln in touched:
            for i in written_by.get(ln, ()):
                hit[i] += 1
        if hit:
            out.append({"n": n, "issue": issue, "kind": kind, "range": [s, e], "loc": loc[:80], "r2": sorted(hit)})

    print(f"round-2 replay: {len(r2_all)} edits in {len(groups)} groups, {n_r2} lines, matches the round-3 as-reviewed file")
    print(f"lines written by round 2: {len(written_by)} of {n_r2}")
    print()
    print("round-2 groups (members, kinds, original range -> final range, lines written, first line):")
    for g in sorted(r2_info, key=lambda g: g["final"][0]):
        print(f"  r2{g['members']!s:9s} {'/'.join(g['kinds']):15s} {g['orig'][0]:3d}-{g['orig'][1]:3d} -> {g['final'][0]:3d}-{g['final'][1]:3d} w={len(g['written']):3d} | {g['first'][:84]}")
    print()
    issues = sorted({h["issue"] for h in out})
    print(f"round-3 edits that change lines written by round 2: {len(out)} of {len(r3)}, in {len(issues)} issues: {issues}")
    for h in out:
        print(f"  {h['issue']:4s} edit#{h['n']:2d} {h['kind']:7s} L{h['range'][0]}-{h['range'][1]} <- r2 {h['r2']} | {h['loc']}")
    json.dump({"r2": r2_info, "out": out}, open("/tmp/pgaaf-egm-r3/report/churn.json", "w"), indent=1)


if __name__ == "__main__":
    main()
