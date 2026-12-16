# Round-3 tooling (preserved)

These scripts produced the round-3 plan text and the round-3 Goldfish report. They were run from
`/tmp/pgaaf-egm-r3/report`, and their paths still point there, so they are a record, not a
ready-to-run toolkit.

- `r3_patch_lower.py`, `r3_patch_upper.py`: the 95 edits, as `(kind, start, end, anchor, payload, issue, location)`
  tuples against the as-reviewed file in `../baseline/plan.as-reviewed.md`. Source of truth for the applied text.
- `apply.py`, `check.py`, `cites.py`: apply the edits to a copy, check the plan structure, list the citations.
- `gen.py` with `d_*.py`: assemble the open and the resolved report. `gen.py <out.md> [--resolved]`.
  `gen.py` renders each issue's edit from the patch modules, so the proposal is the applied text.
- `churn.py`: replay the round-2 patch and intersect it with the round-3 edits (the churn-scope test).
- `mkmarkers.py`, `verify-plan.template.mjs`, `markers.json`: derive the marker lists for `../scripts/verify-plan.mjs`.
- `rcites.py`: citation gate over the report data modules.

Results and measured facts are in `../GATES.md`, `../gate-run.txt`, and `../evidence/`.
