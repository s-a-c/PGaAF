Status: resolved
Resolution Summary: 17 applied/resolved via ratified `q1`–`q14` (`build/egm_artefacts/2026-12-21_DRIFT_RESOLUTION_DECISIONS.md`), 0 contested, 0 escalated remaining, 1 declined (`Issue 18` per `q15` — closed Implementation Seam Records preserved as historical snapshots).

# Goldfish Annotated Review Report

**Target:** `build/egm_artefacts/2026-12-21_DRIFT_REPORT.md` (`full file` — 35 drifted documents across `docs/05-architecture/`, `crates/**/README.md`, and `sql/**/README.md`)

## Prioritized Findings & AI Suggestions

### [Issue 1] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 131-131](docs/05-architecture/0515-alignment-and-reconciliation-decisions.md#L131-L131) (§4.6 Entity Key Strategy) & [Lines 14-14](crates/surfaces/cli/Cargo.toml#L14-L14)
*   **Discrepancy Description:** `0515` §4.6 bans `uuid/v4` workspace-wide (`v7` only in gateway/tests), whereas `crates/surfaces/cli/Cargo.toml:14` still enables `uuid = { version = "1", features = ["v4"] }`.
*   **Rationale:** Code violates a ratified workspace-wide dependency policy; resolving requires deciding whether to change code or relax the spec.
*   ***AI Suggestion:*** ESCALATE (`E-1`)
*   ***Justification:*** Whether `pgaaf-surface-cli` should drop `uuid/v4` (switching to `v7` or removing the feature) or whether `0515` §4.6 should carve out client-side ephemeral keys/nonces is an architectural decision outside the report.
*   ***Proposed Edit:***
    *   Location: Pending operator choice (`crates/surfaces/cli/Cargo.toml:14` vs `docs/05-architecture/0515-alignment-and-reconciliation-decisions.md:131`)
    *   Change: None until user chooses code fix vs spec amendment.

### [Issue 2] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 80-80](docs/05-architecture/0504-gather-decide-commit-abi-and-outbox-rls.md#L80-L80) (§4.2, §6.1 line 234) & [Lines 384-461](crates/bin/gateway/src/backend.rs#L384-L461)
*   **Discrepancy Description:** `0504` §4.2 and §6.1 require automatic gateway re-gather/re-decide retries on `SQLSTATE P0009` (max 3 attempts, `10ms`–`100ms` full jitter); `crates/bin/gateway/src/backend.rs:384-461` (`execute_command`) implements no `P0009` retry loop and returns `409 Conflict` immediately.
*   **Rationale:** Runtime behavior diverges from the normative Gather-Decide-Commit retry contract.
*   ***AI Suggestion:*** ESCALATE (`E-2`)
*   ***Justification:*** Choosing between implementing a 3-attempt jittered `P0009` retry loop in `gateway` now versus amending `0504` to return `409 Conflict` immediately (or deferring to `M9`) requires human sign-off.
*   ***Proposed Edit:***
    *   Location: Pending operator choice (`crates/bin/gateway/src/backend.rs:384-461` vs `docs/05-architecture/0504-gather-decide-commit-abi-and-outbox-rls.md:80,234`)
    *   Change: None until user decides.

### [Issue 3] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 383-383](docs/05-architecture/0526-pg19-custom-datatypes-architecture-design.md#L383-L383) (§10) & [Lines 286-298](crates/surfaces/mcp/src/lib.rs#L286-L298)
*   **Discrepancy Description:** `0526` §10 states exceeding `MCP_CORE_TOKEN_CAP = 4_000` fails at runtime with `P0013` / HTTP `429`; `crates/surfaces/mcp/src/lib.rs:286-298` returns JSON-RPC `-32603` with HTTP `500`.
*   **Rationale:** Wire status code and error mapping differ between spec and live MCP server.
*   ***AI Suggestion:*** ESCALATE (`E-3`)
*   ***Justification:*** Changing HTTP status `500` → `429` + `P0013` in `crates/surfaces/mcp/src/lib.rs` affects live wire contracts and tests, whereas updating `0526` §10 preserves current code. Needs operator call.
*   ***Proposed Edit:***
    *   Location: Pending operator choice (`crates/surfaces/mcp/src/lib.rs:286-298` vs `docs/05-architecture/0526-pg19-custom-datatypes-architecture-design.md:383`)
    *   Change: None until user decides.

### [Issue 4] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 290-290](docs/05-architecture/0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md#L290-L290) (§6.5) & [Lines 55-56](crates/bin/cli/src/main.rs#L55-L56)
*   **Discrepancy Description:** `0511` §6.5 states CLI defaults to `--format table` on interactive TTYs and `--format json` on non-TTYs; `crates/bin/cli/src/main.rs:55-56` unconditionally defaults `--output`/`--format` to `CliFormat::Json` with no TTY detection.
*   **Rationale:** Default CLI UX differs from the Wave 1 surface contract.
*   ***AI Suggestion:*** ESCALATE (`E-4`)
*   ***Justification:*** Deciding between adding `std::io::IsTerminal` TTY detection in `pgaaf` CLI versus locking `json` as the unconditional default in `0511` §6.5 is a UX/compatibility choice for the user.
*   ***Proposed Edit:***
    *   Location: Pending operator choice (`crates/bin/cli/src/main.rs:55-56` vs `docs/05-architecture/0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md:290`)
    *   Change: None until user decides.

### [Issue 5] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 414-414](docs/05-architecture/0504-gather-decide-commit-abi-and-outbox-rls.md#L414-L414) (§8 Operational Alerting)
*   **Discrepancy Description:** `0504` §8 references emitting `pgaaf_outbox_lag_seconds{state="dlq"}` alerts, which is not implemented anywhere under `crates/`.
*   **Rationale:** Telemetry metric documented in the normative outbox spec has no runtime emitter.
*   ***AI Suggestion:*** ESCALATE (`E-5`)
*   ***Justification:*** Telemetry hardening is scoped to `M9` (`S-1028`); user should confirm whether to annotate `0504` §8 as deferred to `M9` or implement the metric now.
*   ***Proposed Edit:***
    *   Location: Pending operator choice (`docs/05-architecture/0504-gather-decide-commit-abi-and-outbox-rls.md:414` vs `crates/strata`)
    *   Change: None until user decides.

### [Issue 6] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 161-161](docs/05-architecture/0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions.md#L161-L161) (§4.5) & [Lines 69-258](crates/forma/src/codegen_sql/sidecars.rs#L69-L258) / [Lines 118-989](crates/forma/src/upgrade.rs#L118-L989)
*   **Discrepancy Description:** `0529` §4.5 specifies upgrading `ShadowSwap` in `crates/forma/src/codegen_sql/sidecars.rs` (+ `05_rollback.sql`), whereas M8.1 left `sidecars.rs` and `routines.rs` (`DO NOTHING`) unchanged and implemented full `ShadowSwap` rebinding, `contract_metadata` upsert/prune, and rollback SQL (`01_rollback_routines_views.sql`, `02_rollback_cutover_tables.sql`, `03_rollback_restore_from_contracts.sql`) exclusively in `crates/forma/src/upgrade.rs`.
*   **Rationale:** Implementation placed the upgrade-time `ShadowSwap` rebind and rollback logic in `upgrade.rs` (keeping `sidecars.rs` static so `LedgerDesk` `FORMA_IR_SHA256` stayed unchanged).
*   ***AI Suggestion:*** ESCALATE (`E-6`)
*   ***Justification:*** Keeping `sidecars.rs` static preserves `LedgerDesk` `FORMA_IR_SHA256` parity (`ba71a469...`), while porting rebinds into `sidecars.rs` would change `04_migrations/*.sql` artifacts. User must confirm whether to align `0529` §4.5 to `crates/forma/src/upgrade.rs` or also modify `sidecars.rs`.
*   ***Proposed Edit:***
    *   Location: Pending operator choice (`docs/05-architecture/0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions.md:161` vs `crates/forma/src/codegen_sql/sidecars.rs`)
    *   Change: None until user decides.

### [Issue 7] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 61-61](docs/05-architecture/0515-alignment-and-reconciliation-decisions.md#L61-L61) (§4.1) & [Lines 124-124](docs/05-architecture/0520-drift-reconciliation-decisions.md#L124-L124) (§5)
*   **Discrepancy Description:** `0515` §4.1 and `0520` §5 lock EGM README retention to 16 files and deleting shallow stub READMEs; the repository currently contains 58 project `README.md` files (excluding `.unlazy/`) covering every crate and `src/` subdirectory, and `.egmignore:1-3` excludes only `build/`, `docs/`, and `forma/dist/`.
*   **Rationale:** `/egm-bootstrap` expanded README coverage across the full crate/SQL tree without a written amendment to `0515` §4.1 or `0520` §5.
*   ***AI Suggestion:*** ESCALATE (`E-7`)
*   ***Justification:*** The move from 16 to 58 READMEs is an unwritten session convention outside the architecture docs. User must confirm whether full-tree README coverage is the new standard (amend `0515`/`0520`) or whether shallow READMEs should be pruned.
*   ***Proposed Edit:***
    *   Location: Pending operator choice (`docs/05-architecture/0515-alignment-and-reconciliation-decisions.md:61`, `docs/05-architecture/0520-drift-reconciliation-decisions.md:124`)
    *   Change: None until user decides.

### [Issue 8] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 41-172](docs/05-architecture/0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions.md#L41-L172) (§1, §4.1–§4.5)
*   **Discrepancy Description:** `0529` §1 names the new column `migration_action` (actual column in `sql/kernel/02_runtime_schema.sql:1010` is `action` typed `runtime.migration_action`); §4.4 cites unimplemented `--from-package`; §4.5 omits permanently blocked `"desk"` (`crates/bin/dba-ops/src/main.rs:164-169`); §4.1–§4.5 omit implemented CLI surfaces (`--allow-upgrade`, `migrate upgrade`, `--contract`, `--allow-tx1-dry-run`, `--report-out`).
*   **Rationale:** Active M8.1 specification should accurately match the shipped M8.1 schema and CLI flags.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** All four discrepancies are factual mismatches against shipped M8.1 code (`02_runtime_schema.sql:1003-1010`, `crates/bin/dba-ops/src/main.rs:34,52,152-169,867-971`). Edits must stay compliant with `ste-lint.py --disable synonym-rotation` (0 violations).
*   ***Proposed Edit:***
    *   Location: `docs/05-architecture/0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions.md` (§1 line 41, §4.1 line 105, §4.3 line 133, §4.4 line 147, §4.5 line 161)
    *   Change: Clarify `action` column (`runtime.migration_action` enum); remove `(or --from-package)`; add `desk` to permanently blocked schemas; document `--allow-upgrade`, `migrate upgrade`, `--contract`, `--allow-tx1-dry-run`, and `--report-out`.

### [Issue 9] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 6-110](docs/05-architecture/0598-index.md#L6-L110) (Frontmatter, §2 Topic Index, §3 Glossary)
*   **Discrepancy Description:** `0598-index.md` has stale `timestamp: 2026-12-20`; omits `0521-post-m5-backlog-wave-decisions.md` from `§2 Topic Index`; retains old label `Contract Metadata and Derived Projections` on line 39 (`0528` §4.4 renamed to `Derived Surface Projections`); has broken GFM anchor `#64-dual-path-istrustedpooledsession-contract` on line 63; links `Read-Only Projection` (line 103) to `0527#2-terms` instead of `0528#2-terms`; and omits glossary terms from `0527` (`Derived AST Projection`, `Gate 5 Optional Seam`, `Temporal Link`) and `0529` (`Compatibility Report`, `Expand/Contract Upgrade Plan`, `Rollback Verification Report`).
*   **Rationale:** The central architecture semantic index and glossary has broken links and missing M6/M8/M8.1 entries.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** All six items are verifiable index/link defects directly fixable in `0598-index.md`.
*   ***Proposed Edit:***
    *   Location: `docs/05-architecture/0598-index.md` (lines 6, 39, 54, 63, 72–110)
    *   Change: Set `timestamp: 2026-12-21`; add `0521` Topic Index entry; rename line 39 to `Contract Metadata and Derived Surface Projections`; fix line 63 anchor to `#64-dual-path-is_trusted_pooled_session-contract`; point `Read-Only Projection` to `0528-glossary-and-adr-reconciliation-decisions.md#2-terms`; insert alphabetical glossary entries for `Compatibility Report`, `Derived AST Projection`, `Expand/Contract Upgrade Plan`, `Gate 5 Optional Seam`, `Rollback Verification Report`, and `Temporal Link`.

### [Issue 10] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 11-11](crates/README.md#L11-L11), [Lines 8-8](crates/bin/README.md#L8-L8), [Lines 4-7](crates/bin/dba-ops/README.md#L4-L7), [Lines 4-31](crates/bin/dba-ops/src/README.md#L4-L31)
*   **Discrepancy Description:** `crates/README.md` omits `pgaaf-forma`'s `compat` and `upgrade` modules; `crates/bin/README.md` and `crates/bin/dba-ops/README.md` omit `upgrade.rs` and `migrate upgrade|rollback|verify-upgrade`; `crates/bin/dba-ops/src/README.md` omits `upgrade.rs` from Overview and its public API from Interface, states unconditional rejection of `"atelier"` and hash mismatches despite `--allow-self-upgrade`/`--allow-upgrade`, and omits `--report-out FILE` disk writes from Side Effects.
*   **Rationale:** M8.1 added `upgrade.rs` and new CLI commands/flags whose READMEs were only partially updated.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** All four READMEs describe live code in this branch and have direct, unambiguous updates.
*   ***Proposed Edit:***
    *   Location: `crates/README.md:11`, `crates/bin/README.md:8`, `crates/bin/dba-ops/README.md:4,7`, `crates/bin/dba-ops/src/README.md:4,17,26,31`
    *   Change: Add `compat`/`upgrade` to `crates/README.md`; add expand/contract upgrade, rollback, and verification to `crates/bin/README.md` and `crates/bin/dba-ops/README.md` (listing `main.rs`, `upgrade.rs`); in `crates/bin/dba-ops/src/README.md`, document `upgrade.rs` public API (`ROLLBACK_REPORT_SCHEMA_VERSION`, `EntityRowParity`, `PhaseProof`, `RollbackVerificationReport`, `UpgradeOutcome`, `RollbackOutcome`, `verify_live_gates`, `execute_upgrade`, `execute_rollback`, `execute_verify_upgrade`), note `--allow-self-upgrade`/`--allow-upgrade` overrides in Invariants, and document `--report-out FILE` writes in Side Effects.

### [Issue 11] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 7-7](crates/forma/README.md#L7-L7), [Lines 7-8](crates/forma/src/README.md#L7-L8), [Lines 4-20](crates/forma/src/bin/README.md#L4-L20), [Lines 12-14](crates/forma/src/codegen_sql/README.md#L12-L14)
*   **Discrepancy Description:** `crates/forma/README.md:7` and `crates/forma/src/README.md:7` omit `compat` and `upgrade` (`ir.rs` line 8 also omits `CheckConstraintDef`); `crates/forma/src/bin/README.md` still states four subcommands and omits `forma compat` and `--out <report.json>`; `crates/forma/src/codegen_sql/README.md` omits `pub(crate)` visibility of `helpers`/`routines`/`tables` and their `pub(crate)` emitter functions used by `crate::upgrade`.
*   **Rationale:** M8.1 added `compat`, `upgrade`, `forma compat`, and `pub(crate)` SQL emitters without updating all four `forma` READMEs.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Directly verified against `crates/forma/src/lib.rs:6,12,18-22`, `ir.rs:356`, `bin/forma.rs:13-30,89-134`, and `codegen_sql/{mod,tables,routines}.rs`.
*   ***Proposed Edit:***
    *   Location: `crates/forma/README.md:7`, `crates/forma/src/README.md:7-8`, `crates/forma/src/bin/README.md:4,7-11,20`, `crates/forma/src/codegen_sql/README.md:12-14`
    *   Change: Add `compat`, `upgrade`, and `CheckConstraintDef` to `forma` READMEs; update `forma/src/bin/README.md` to five subcommands including `compat --from ... --to ... [--json] [--out <report.json>] [--fail-on-breaking]` and its `--out` file write; document `pub(crate)` submodules/emitters in `codegen_sql/README.md`.

### [Issue 12] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 20-27](sql/kernel/README.md#L20-L27)
*   **Discrepancy Description:** `sql/kernel/README.md:20` omits `runtime.migration_action` (`'apply'`, `'upgrade'`, `'rollback'`, added at `sql/kernel/02_runtime_schema.sql:1003`); line 27 still claims `package_sha256 runtime.sha256_bytes UNIQUE`, whereas `02_runtime_schema.sql:1005-1061` dropped `UNIQUE`, added `action runtime.migration_action NOT NULL DEFAULT 'apply'`, and added `idx_schema_migrations_schema_seq`.
*   **Rationale:** Kernel DDL README contradicts the live M8.1 `runtime.schema_migrations` schema.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Directly verified against `sql/kernel/02_runtime_schema.sql:1003-1061`.
*   ***Proposed Edit:***
    *   Location: `sql/kernel/README.md` (lines 20 and 27)
    *   Change: Add `runtime.migration_action` to line 20; update line 27 to document non-unique `package_sha256 runtime.sha256_bytes`, `action runtime.migration_action NOT NULL DEFAULT 'apply'`, `idx_schema_migrations_schema_seq`, and the idempotent upgrade block.

### [Issue 13] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 15-15](crates/bin/gateway/src/registry/README.md#L15-L15), [Lines 7-7](crates/conformance/README.md#L7-L7), [Lines 7-7](crates/surfaces/rex/README.md#L7-L7)
*   **Discrepancy Description:** `crates/bin/gateway/src/registry/README.md:15` claims `LinkBeads::decide` rejects duplicates before calling `b3zl.link_beads(...)`, whereas `crates/bin/gateway/src/registry/b3zl.rs:228-237` bypasses `Err(B3zlError::DuplicateLink { .. })` to let PostgreSQL `b3zl.link_beads(...)` handle duplicate/idempotent replay; `crates/conformance/README.md:7` omits `tests/` (11 integration suites); `crates/surfaces/rex/README.md:7` omits `tests/` (`hygiene_child_env.rs`).
*   **Rationale:** READMEs omit `tests/` boundaries or misstate runtime duplicate-link handling.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified directly in `crates/bin/gateway/src/registry/b3zl.rs:228-237`, `crates/conformance/tests/`, and `crates/surfaces/rex/tests/hygiene_child_env.rs`.
*   ***Proposed Edit:***
    *   Location: `crates/bin/gateway/src/registry/README.md:15`, `crates/conformance/README.md:7`, `crates/surfaces/rex/README.md:7`
    *   Change: Update `registry/README.md:15` to state `LinkBeads::decide` validates self-links and DAG acyclicity while deferring `DuplicateLink` handling to PostgreSQL `b3zl.link_beads(...)`; add `tests/` bullets to `conformance/README.md` (listing all 11 suites) and `rex/README.md` (`hygiene_child_env.rs`).

### [Issue 14] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 40-40](docs/05-architecture/0501-contents.md#L40-L40), [Lines 152-342](docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md#L152-L342), [Lines 258-361](docs/05-architecture/0504-gather-decide-commit-abi-and-outbox-rls.md#L258-L361), [Lines 209-536](docs/05-architecture/0507-contract-metadata-discover-surface-and-error-catalog.md#L209-L536), [Lines 145-350](docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md#L145-L350), [Lines 65-289](docs/05-architecture/0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md#L65-L289), [Lines 89-103](docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md#L89-L103), [Lines 4-132](docs/05-architecture/0514-two-tier-pg19-harness-and-axiom-falsification-ci.md#L4-L132)
*   **Discrepancy Description:** Normative Baseline specifications (`0501`, `0502`, `0504`, `0507`, `0508`, `0511`, `0513`, `0514`) lag behind ratified `0521`–`0529` changes: 17→19 crates (`atelier`/`b3zl`), `BGW --> FM` Mermaid edge, `deny.toml` vs `cargo metadata` A7 split, 6 PG 19 extensions, `command_idempotency`/`outbox`/`principal_bindings`/`contract_metadata`/`contract_task_bindings`/`v_contract_realization`/`error_catalog`/`schema_migrations` typed domains & `migration_action`, `discover_surface` `3.3` + `types` + `arg_specs`, `01_types.sql` (`pre_commit_tx`), `forma compat`/`schema-export`/`lint-sql`, `EdDSA`-only JWT, implemented MCP Tasks & CLI OAuth/dynamic subcommands, `LedgerDesk` 4 commands + `work_item_assignment` + `work_item__category`, Web `event: app` & `#atelier-preview-form`, `tier1_axioms` renamed/added tests, and 4 CI jobs + `scripts/local-ci.sh`.
*   **Rationale:** Per ratified convention `0520` §4.5 (`Q5`), Normative Baselines (`0501`–`0514`) are kept synchronized with later ratified decisions so readers have one accurate normative spec per subject.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Every update is already ratified in `0521`–`0529` and verified in live code; non-escalated items can be back-ported directly into `0501`–`0514` (leaving `E-2`, `E-4`, `E-5` untouched until resolved).
*   ***Proposed Edit:***
    *   Location: `docs/05-architecture/{0501,0502,0504,0507,0508,0511,0513,0514}-*.md` at the exact sections listed in `2026-12-21_DRIFT_REPORT.md`
    *   Change: Back-port all ratified `0521`–`0529` workspace, DDL, `discover_surface` `3.3`, `FormaIR`/`FormaPackage`, Wave 1–2 surface, and CI/harness updates into `0501`–`0514`.

### [Issue 15] [`egm-drift-report`] - Severity: Major
*   **Affected Scope:** [Lines 40-128](docs/05-architecture/0518-m4-wave2-implementation-decisions.md#L40-L128), [Lines 111-111](docs/05-architecture/0519-m5-wave3-implementation-decisions.md#L111-L111), [Lines 45-111](docs/05-architecture/0521-post-m5-backlog-wave-decisions.md#L45-L111), [Lines 31-89](docs/05-architecture/0524-archify-findings-resolution-design.md#L31-L89), [Lines 191-529](docs/05-architecture/0526-pg19-custom-datatypes-architecture-design.md#L191-L529), [Lines 190-190](docs/05-architecture/0527-wave6-b3zl-domain-and-atelier-ast-projections-decisions.md#L190-L190)
*   **Discrepancy Description:** Factual symbol/config/command inaccuracies in implementation specs: `0518` names `CoalescedEventStream` (actual: `coalesce_event_stream` function in `crates/foundation/src/lib.rs:815`) and `codegen_sql.rs` (split into `codegen_sql/`); `0519` says `DesktopClient` uses `reqwest` directly (actual: wraps `pgaaf_foundation::GatewayHttpClient`); `0521` names `McpTask` in `mcp/src/lib.rs` (actual: `McpTaskStatus`/`McpTaskRecord` and `McpSession` in `mcp/src/types.rs`); `0524` describes `archify.config.json` entry-file rules and multi-entry `analysis-baseline.json` (actual: `"ignore": ["coupling/internal-leak"]` and 1 baseline entry `COUP-b489c54c6a81`); `0526` omits `runtime.migration_action` in §7.1, states `FormaTypeRef` replaces split `ColumnDef` fields (actual: `ColumnDef::resolved_type_ref()`), calls `schema_type_epoch` update autocommit (actual: `BEGIN`/`COMMIT`), and cites `npx archify check` instead of `node <archify.mjs> code-analysis check ...`; `0527` §7 cites `derived_projections` instead of `projection_writers`.
*   **Rationale:** Incorrect Rust symbol names, config keys, and CLI invocations mislead readers and future agents.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Every item is a factual inaccuracy against live code/config (excluding `E-3` in `0526` §10, which is escalated separately).
*   ***Proposed Edit:***
    *   Location: `0518` (§1, §2, §4.2, §4.3, §6), `0519` (§4.5), `0521` (§2, §4.3, §6), `0524` (§Q1, §Routine choices Q3), `0526` (§7.1, §7.4, §13.1.2, §13.2), `0527` (§7)
    *   Change: Correct each symbol name, module path, config key, and CLI command to match live code.

### [Issue 16] [`egm-drift-report`] - Severity: Nit
*   **Affected Scope:** [Lines 128-132](docs/05-architecture/0521-post-m5-backlog-wave-decisions.md#L128-L132), [Lines 152-156](docs/05-architecture/0522-wave4-atelier-b3zl-design-decisions.md#L152-L156), [Lines 210-214](docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md#L210-L214), [Lines 9-121](docs/05-architecture/0524-archify-findings-resolution-design.md#L9-L121), [Lines 203-207](docs/05-architecture/0527-wave6-b3zl-domain-and-atelier-ast-projections-decisions.md#L203-L207), [Lines 134-136](docs/05-architecture/0528-glossary-and-adr-reconciliation-decisions.md#L134-L136)
*   **Discrepancy Description:** Missing `Next:` navigation links in `0521` (→ `0522`), `0522` (→ `0523`), `0523` (→ `0524`), `0527` (→ `0528`), and missing `Navigation` sections (plus `docs/0501`, `docs/0598` in `0524` frontmatter `related:`) in `0524` and `0528`.
*   **Rationale:** Breaks sequential browsing across the `docs/05-architecture/` chain.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Cheap, zero-risk doc hygiene matching `0520` §4.5 and `0529` §10.
*   ***Proposed Edit:***
    *   Location: Navigation footers of `0521`, `0522`, `0523`, `0524`, `0527`, `0528` (and `0524` frontmatter line 9)
    *   Change: Add missing `Next:` links and standard `## Navigation` blocks (`Up`/`Previous`/`Next`/`Index`), plus `docs/0501, docs/0598` in `0524` `related:`.

### [Issue 17] [`egm-drift-report`] - Severity: Nit
*   **Affected Scope:** [Lines 177-184](docs/05-architecture/0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions.md#L177-L184) (§6 Verified Facts)
*   **Discrepancy Description:** `0529` §6 retains pre-implementation baseline line numbers and deferral statements for `crates/bin/dba-ops/src/main.rs:151-157,205-207,223-228` and `sql/kernel/02_runtime_schema.sql:1003-1010` (`UNIQUE`).
*   **Rationale:** Clarifying that §6 records the pre-M8.1 baseline (or updating with post-M8.1 pointers) prevents confusion on future drift checks.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Adding a concise lead-in sentence (`Pre-M8.1 baseline facts verified on 2026-12-21 before implementation:`) preserves audit history while signaling why those lines changed in M8.1.
*   ***Proposed Edit:***
    *   Location: `docs/05-architecture/0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions.md:177-184`
    *   Change: Prefix §6 with `Pre-M8.1 baseline facts verified on 2026-12-21 before M8.1 implementation:` (keep `ste-lint.py --disable synonym-rotation` at 0 violations).

### [Issue 18] [`egm-drift-report`] - Severity: Nit
*   **Affected Scope:** Closed Implementation Seam Records ([0515](docs/05-architecture/0515-alignment-and-reconciliation-decisions.md#L117-L164), [0516](docs/05-architecture/0516-m2-forma-implementation-decisions.md#L51-L100), [0517](docs/05-architecture/0517-m3-wave1-implementation-decisions.md#L92-L99), [0518](docs/05-architecture/0518-m4-wave2-implementation-decisions.md#L69-L69), [0519](docs/05-architecture/0519-m5-wave3-implementation-decisions.md#L40-L119), [0520](docs/05-architecture/0520-drift-reconciliation-decisions.md#L129-L144), [0522](docs/05-architecture/0522-wave4-atelier-b3zl-design-decisions.md#L99-L146), [0523](docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md#L153-L204), [0527](docs/05-architecture/0527-wave6-b3zl-domain-and-atelier-ast-projections-decisions.md#L179-L195))
*   **Discrepancy Description:** Point-in-time historical snapshots in closed milestone Implementation Seam Records (`17-crate` counts, `discover_surface` `3.1`/`3.2`, pre-milestone `§6 Verified Facts`, milestone-scoped `§8 Deferred` lists, `LedgerDesk` pre-0526 SHA-256, `0515` §4.5 `accepts_envelope` helper note, `0517` `MODE 'standby_replay'`, `0522`/`0523` pre-M8/M8.1 CLI & schema scopes) were intentionally superseded by later ratified records (`0516`–`0529`).
*   **Rationale:** Per `0520` §2 Terms, an **Implementation Seam Record** captures point-in-time milestone decisions; rewriting closed milestone `§6 Verified Facts` or `§8 Deferred` sections would erase the historical record of what was decided on that date.
*   ***AI Suggestion:*** DECLINE
*   ***Justification:*** All superseded behaviors are already ratified in later records (`0516`–`0529`) and synchronized into the Normative Baselines (`Issue 14`) and `0598-index.md` (`Issue 9`). Keeping closed milestone snapshots intact preserves decision provenance.
*   ***Proposed Edit:***
    *   Location: N/A (declined — preserve historical milestone records)
    *   Change: None.
