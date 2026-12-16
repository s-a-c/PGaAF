"""Assemble the round-3 Goldfish report from the data modules.

The proposed edits are not stored in the report data. They are taken from the round-3 patch modules and
grouped by the issue id on each edit tuple, so the report's proposals are the text that was applied.

Usage: python3 gen.py <out.md> [--resolved]
"""

import sys
from collections import Counter, defaultdict

sys.path.insert(0, "/tmp/pgaaf-egm-r3/report")

import d_issues  # noqa: E402
import d_map  # noqa: E402
import d_head  # noqa: E402
import r3_patch_lower as LOW  # noqa: E402
import r3_patch_upper as UP  # noqa: E402

OUT = sys.argv[1]
RESOLVED = "--resolved" in sys.argv[2:]
if RESOLVED:
    import d_res

ISSUES = d_issues.ISSUES
BY_ID = {i["id"]: i for i in ISSUES}
EDITS = LOW.EDITS + UP.EDITS
BY_ISSUE = defaultdict(list)
for e in EDITS:
    BY_ISSUE[e[5]].append(e)
RANK = {"Blocker": 0, "Major": 1, "Nit": 2}


def check_map():
    """Every raw finding maps to an existing issue (or is a settled drop); no severity was changed."""
    total = 0
    raised = defaultdict(set)
    highest = {}
    for reviewer, rows in d_map.MAP.items():
        assert len(rows) == d_map.COUNTS[reviewer], (reviewer, len(rows), d_map.COUNTS[reviewer])
        for n, (issue, sev, _note) in enumerate(rows, 1):
            total += 1
            if issue is None:
                continue
            assert issue in BY_ID, (reviewer, n, issue)
            raised[issue].add(reviewer)
            prev = RANK[highest[issue]] if issue in highest else RANK["Nit"]
            if RANK[sev] < prev:
                highest[issue] = sev
    for (reviewer, n), (issue, _note) in d_map.ALSO.items():
        assert d_map.MAP[reviewer][n - 1][0] != issue, (reviewer, n)
        raised[issue].add(reviewer)
    for issue in BY_ID:
        if issue not in highest:
            continue  # a contest carries its own severity
        assert BY_ID[issue]["severity"] == highest[issue], (issue, BY_ID[issue]["severity"], highest[issue])
        assert set(BY_ID[issue]["reviewers"]) == raised[issue], (issue, sorted(raised[issue]), BY_ID[issue]["reviewers"])
    return total


def indent(text, spaces):
    pad = " " * spaces
    return "\n".join(pad + line if line.strip() else "" for line in text.split("\n"))


def render_change(e):
    kind, s, en, _anchor, payload = e[0], e[1], e[2], e[3], e[4]
    if kind == "sub":
        old, new = payload
        if new == "":
            return "Change: remove:\n" + indent(old, 12)
        return "Change: replace:\n" + indent(old, 12) + "\nwith:\n" + indent(new, 12)
    if kind == "replace" and payload == "":
        return f"Change: remove lines {s}–{en}." if s != en else f"Change: remove line {s}."
    verb = {"replace": "replace with", "append": "append after", "prepend": "insert before"}[kind]
    return f"Change: {verb}:\n" + indent(payload, 12)


def render_issue(i):
    out = []
    out.append(f"### [Issue {i['id']}] [`{' + '.join(sorted(i['reviewers']))}`] - Severity: {i['severity']}")
    out.append(f"*   **Title:** {i['title']}")
    out.append(f"*   **Affected Scope:** {i['scope']}. Line numbers are as reviewed.")
    out.append(f"*   **Loop status:** {i['status']}")
    out.append(f"*   **Discrepancy Description:** {i['discrepancy']}")
    out.append(f"*   **Rationale:** {i['rationale']}")
    out.append(f"*   ***AI Suggestion:*** {i['suggestion']}")
    out.append(f"*   ***Justification:*** {i['justification']}")
    edits = BY_ISSUE.get(i["id"], [])
    if i.get("folded"):
        out.append(f"*   ***Proposed Edit:*** none of its own. Applied inside the edit of {i['folded']} (Task 6 tail).")
    elif edits:
        out.append(f"*   ***Proposed Edit:*** {len(edits)} edit{'s' if len(edits) != 1 else ''}.")
        for n, e in enumerate(edits, 1):
            out.append(f"    *   Location {n}: {e[6]} (as-reviewed L{e[1]}–{e[2]}, `{e[0]}`).")
            out.append(indent(render_change(e), 12))
    else:
        out.append("*   ***Proposed Edit:*** none.")
    if RESOLVED:
        if i["suggestion"] == "PROPOSE FIX":
            line = f"*   **Resolution ({d_res.APPLIED}):** applied."
            if i.get("folded"):
                line += f" The text rides inside the applied edit of {i['folded']}."
            out.append(line)
        elif i["suggestion"] == "CONTEST":
            out.append(f"*   **Resolution ({d_res.APPLIED}):** contested on evidence. No edit.")
    return "\n".join(out)


def counts_table():
    rows = ["| Severity | Issues | `PROPOSE FIX` | `CONTEST` | Edits |", "| --- | --- | --- | --- | --- |"]
    for sev in ("Blocker", "Major", "Nit"):
        iss = [i for i in ISSUES if i["severity"] == sev]
        n_edit = sum(len(BY_ISSUE.get(i["id"], [])) for i in iss)
        rows.append(f"| {sev} | {len(iss)} | {sum(i['suggestion'] == 'PROPOSE FIX' for i in iss)} | "
                    f"{sum(i['suggestion'] == 'CONTEST' for i in iss)} | {n_edit} |")
    rows.append(f"| Total | {len(ISSUES)} | {sum(i['suggestion'] == 'PROPOSE FIX' for i in ISSUES)} | "
                f"{sum(i['suggestion'] == 'CONTEST' for i in ISSUES)} | {len(EDITS)} |")
    return "\n".join(rows)


def main():
    total = check_map()
    blockers = [i for i in ISSUES if i["severity"] == "Blocker"]
    majors = [i for i in ISSUES if i["severity"] == "Major"]
    nits = [i for i in ISSUES if i["severity"] == "Nit"]
    propose = [i for i in ISSUES if i["suggestion"] == "PROPOSE FIX"]
    contest = [i for i in ISSUES if i["suggestion"] == "CONTEST"]
    assert [e[5] for e in EDITS if e[5] not in BY_ID] == []
    issues_with_edits = {e[5] for e in EDITS}
    assert issues_with_edits <= {i["id"] for i in propose}, sorted(issues_with_edits - {i["id"] for i in propose})
    dropped = sum(1 for rows in d_map.MAP.values() for r in rows if r[0] is None)

    o = []
    o.append("# Goldfish Annotated Review Report")
    o.append("")
    if RESOLVED:
        o.append(f"{d_res.STATUS_LINE} — round 3 (operator decision: \"auto accept, with verification gates\", {d_res.APPLIED}).")
        o.append(d_res.RESOLUTION_LINE)
        o.append(d_res.NEXT_LINE)
        o.append("")
    o.append("**Round verdict: NOT CLEAN.**")
    o.append("")
    o.append("The round-2 resolved report is archived as `goldfish_review_report.resolved-round2.md`. "
             "Line numbers below refer to the target as reviewed in this round.")
    if RESOLVED:
        o.append("")
        o.append(f"The target now has {d_res.AFTER[0]} lines (sha256 `{d_res.AFTER[1][:16]}…`) after the fixes. "
                 "The resolution notes at the end of this report give the details.")
    o.append("")
    o.append("| Field | Value |")
    o.append("| --- | --- |")
    o.append(f"| Target | `{d_head.TARGET}` |")
    o.append(f"| Line range | full file, {d_head.LINES} lines, sha256 `{d_head.SHA}…` |")
    o.append("| Round | 3 of 5 |")
    o.append(f"| Status | {d_res.TABLE_STATUS if RESOLVED else '**open. Awaiting the operator decision.**'} |")
    o.append("| Panel | 7 of 7 reviewers completed |")
    o.append(f"| Suggestions | {len(propose)} `PROPOSE FIX`, {len(contest)} `CONTEST`, 0 `ESCALATE`, 0 `DECLINE` |")
    o.append("")
    o.append(f"Raw findings: {total}. Issues: {len(ISSUES)} "
             f"({len(blockers)} Blockers, {len(majors)} Majors, {len(nits)} Nit bundles). "
             f"{len(EDITS)} scripted edits for {len(issues_with_edits)} issues.")
    o.append("")
    o.append(d_head.LOOP_DECISION)
    o.append("")
    o.append("## Prioritized Findings & AI Suggestions")
    o.append("")
    for sev, emoji in (("Blocker", "🔴"), ("Major", "🟡"), ("Nit", "🟢")):
        o.append(f"## {emoji} {sev}" + ("s" if sev != "Nit" else " bundles"))
        o.append("")
        for i in ISSUES:
            if i["severity"] == sev:
                o.append(render_issue(i))
                o.append("")
    o.append("---")
    o.append("")
    o.append(d_head.VERIFICATION_LOG)
    if RESOLVED:
        o.append("")
        o.append("---")
        o.append("")
        folded = ("`N-7` has no edit of its own. Its text rides inside the Task 6 tail replacement counted under `N-16`.")
        o.append(d_res.NOTES.format(counts_table=counts_table(), folded=folded))
    o.append("")
    o.append(f"## Traceability Matrix ({total} / {total} raw findings mapped)")
    o.append("")
    o.append("| Raw id | Raw severity | Issue | Issue severity | Note |")
    o.append("| --- | --- | --- | --- | --- |")
    n_dropped = 0
    for reviewer, rows in d_map.MAP.items():
        for n, (issue, sev, note) in enumerate(rows, 1):
            if issue is None:
                n_dropped += 1
                o.append(f"| {reviewer}-3-{n} | {sev} | — (settled, dropped) | — | {note} |")
            else:
                o.append(f"| {reviewer}-3-{n} | {sev} | {issue} | {BY_ID[issue]['severity']} | {note} |")
    for (reviewer, n), (issue, note) in d_map.ALSO.items():
        o.append(f"| {reviewer}-3-{n} (part) | {d_map.MAP[reviewer][n - 1][1]} | {issue} | {BY_ID[issue]['severity']} | {note} |")
    o.append("")
    assert n_dropped == dropped
    with open(OUT, "w", encoding="utf-8") as fh:
        fh.write("\n".join(o) + "\n")
    print(f"wrote {OUT}: {len(ISSUES)} issues, {total} raw findings mapped ({n_dropped} settled drops), "
          f"{len(EDITS)} edits, {'resolved' if RESOLVED else 'open'}")


if __name__ == "__main__":
    main()
