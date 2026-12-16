# Round 6 Plan Verification Gates

SCOPE: wave5-plan-r6
OWNS: docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md, build/egm_artefacts/goldfish_review_report.md

- [x] G1: All 3 Round 6 Major fixes (M-1 lines 189/204 BEGIN; alignment, M-2 caller-opened BEGIN; for apply_compiled_sql_units, M-3 cross-schema 404 stale-row clearing in TUI and Desktop) are present and absent from the Round 6 baseline
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const cur=fs.readFileSync("docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md","utf8"); const base=fs.readFileSync(".unlazy/wave5-plan-r6/baseline/plan.as-reviewed.md","utf8"); const mustHave = ["Both `cmd_migrate_apply` and `cmd_migrate_apply_atelier` open `BEGIN;` before calling it.", "On any failure, it issues `ROLLBACK;` before returning `Err`.", "clears `generic_headers` and `generic_rows` whenever `active_schema` changes", "replace `generic_view` with an empty `GenericAppView` for `active_schema`", "Each pre-transaction case must fail closed before opening the migration transaction on `--dsn`."]; const mustNotHave = ["refuses a different-SHA revision for an occupied schema before `BEGIN;`", "runs inside the caller'\''s open transaction or opens one for `cmd_migrate_apply`"]; const ok = mustHave.every(s => cur.includes(s) && !base.includes(s)) && mustNotHave.every(s => !cur.includes(s) && base.includes(s)); if (!ok) { console.error({curMissing: mustHave.filter(s => !cur.includes(s)), curStillHas: mustNotHave.filter(s => cur.includes(s))}); process.exit(1); } console.log("R6_MAJORS_VERIFIED");'
  EXPECT: R6_MAJORS_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=2ac8069010a3aefb52dcc396da45a6986a614288e74c4e186ccb9286395b1493; exit=0; EXPECT=matched; output-sha256=70703c459df702253f4fb3e536ec46e6fcba12d7280eb01498c9954beaa87eb5; output-bytes=19; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=bbab1ca783e8/53 entries

- [x] G2: All 5 Round 6 Nit fixes (N-1 through N-5) are applied
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const cur=fs.readFileSync("docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md","utf8"); const mustHave = ["commands.first().map(|c| c.schema.as_str()).unwrap_or(\"\")", "root.run-generic-command(root.selected-command, root.command-payload-json)", "rejects any package that contains a `04_migrations/` path", "in `crates/forma/src/package.rs` `mod tests`", "like its neighbors"]; const mustNotHave = ["neighbours", "no bespoke semaphore", "crates/forma/src/{linter,package,ir}.rs", "router.rs` has no such import"]; const ok = mustHave.every(s => cur.includes(s)) && mustNotHave.every(s => !cur.includes(s)); if (!ok) { console.error({missing: mustHave.filter(s => !cur.includes(s)), present: mustNotHave.filter(s => cur.includes(s))}); process.exit(1); } console.log("R6_NITS_VERIFIED");'
  EXPECT: R6_NITS_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=c248abca3ffd17fcd847288678c3d4fcccca21e9d05bca8f15bdb5c2b907ac08; exit=0; EXPECT=matched; output-sha256=14654a605331d40cac268bb35b9e5226f3bea07723c59ccaa6e4e617d03b7bb7; output-bytes=17; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=bbab1ca783e8/53 entries

- [x] G3: Updated plan passes ASD-STE100 lint with 0 violations
  CWD: ../..
  CHECK: python3 "$HOME/.agents/skills/asd-ste100/scripts/ste-lint.py" --disable synonym-rotation docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md
  EXPECT: 0 violations (0 hard, baseline 0)
  EVIDENCE: automatic-evidence=v1; definition-sha256=e7a0b806cdad4de12266114d5d5caaaf067715520aed67dbc756fc5d66a30fd5; exit=0; EXPECT=matched; output-sha256=0138ebdd8455139c6e8bfe195c741ac2f94810717d19386482f3112f147f7f9c; output-bytes=145; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=bbab1ca783e8/53 entries

- [x] G4: Round 6 report is resolved and Round 5 report is archived
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const r6=fs.readFileSync("build/egm_artefacts/goldfish_review_report.md","utf8"); const r5=fs.existsSync("build/egm_artefacts/goldfish_review_report.resolved-round5.md"); if (!r6.includes("Status: resolved — round 6") || !r5) process.exit(1); console.log("R6_REPORT_OK");'
  EXPECT: R6_REPORT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=ab33a2b0bf727d96ca7778a4edca334fd7e2ff22999b6dca25fd9fdb4e45b48c; exit=0; EXPECT=matched; output-sha256=0ee5a75224d726d81dc8460ae02e5a7fee753f7277be6e4b715a749066268e68; output-bytes=13; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=bbab1ca783e8/53 entries
