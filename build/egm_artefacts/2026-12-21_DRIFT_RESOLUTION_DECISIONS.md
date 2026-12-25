# EGM Drift Resolution Decisions (M8.1 & Full-Tree Audit)

This record locks all 15 decisions (`q1` through `q15`) resolving every finding (`Issues 1`–`18`, covering all `35` drifted documents) from `build/egm_artefacts/2026-12-21_DRIFT_REPORT.md` and `build/egm_artefacts/goldfish_review_report.md` in branch `m8-1-atelier-self-upgrade` (`bafaa32`). On `2026-12-21`, the operator accepted Option `A` across every question. Execution will perform one focused code fix (`getrandom::fill` replacing `Uuid::new_v4()` in `crates/surfaces/cli/src/lib.rs` plus a mechanical `uuid/v4` ban check in `crates/conformance/tests/static_dag_and_purity.rs`), align `0529`, `0598-index.md`, all 12 drifted `README.md` files, the 8 **Normative Baselines** (`0501`–`0514`), and factual symbol/config/navigation inaccuracies in `0541`–`0528`, ratify full-tree EGM README coverage in `0538`/`0543`, and preserve closed **Implementation Seam Records** as point-in-time historical snapshots.

## Terms

- **Normative Baseline:** An early ratified specification (`0502`–`0514`) kept synchronized with current live invariants per `0543` Q5. Avoid: `old doc`, `legacy spec`.
- **Implementation Seam Record:** A point-in-time milestone decision record (`0538`–`0529`) capturing decisions and verified facts as of ratification. Avoid: `patch note`, `override memo`.

## Why

A full-tree `/egm-drift-report` sweep across all 76 documents (`23` in `docs/05-architecture/` and `53` `README.md` files in `crates/` and `sql/`) found `41` clean documents and `35` documents with verified drift (`18` consolidated issues in `build/egm_artefacts/goldfish_review_report.md`: `7` code-vs-spec or unwritten-convention escalations, `10` unambiguous documentation/README fix clusters, and `1` historical seam-record cluster). Running an interactive `/grill-with-ui` breakdown locked every code-vs-spec trade-off and documentation scope before editing files.

## Locked decisions

### Q1. Issue 6 (E-6): Where should full ShadowSwap rebind and rollback SQL live?

**Decision:** **Option A — Align `0529` §4.5 to `crates/forma/src/upgrade.rs` and keep `sidecars.rs` static (`[90%]`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Align `0529` §4.5 to `crates/forma/src/upgrade.rs` and keep `sidecars.rs` static** | good | good | good | good |
| B: Also port full `ShadowSwap` rebinding and `05_rollback.sql` into `sidecars.rs` (regenerating `forma/dist`) | good | mixed | poor | mixed |

- **Why A won:** Best on every axis; it costs nothing here. Keeping static package generation in `sidecars.rs` separate from diff-driven upgrade planning in `crates/forma/src/upgrade.rs` preserves `LedgerDesk` `FORMA_IR_SHA256` (`ba71a46918b6d5fb72bf94ef34fd189e65d5655642f3961ab619a0f0a6ebb250`) and avoids duplicating rebind logic across two codegen paths.
- **Why B lost:** Regenerates `forma/dist` `04_migrations/*.sql` artifacts unnecessarily and duplicates `ShadowSwap` rebind logic already tested in `crates/forma/src/upgrade.rs`.

### Q2. Issue 1 (E-1): Resolve `uuid/v4` in `crates/surfaces/cli` vs `0538` §4.6 ban

**Decision:** **Option A — Replace `Uuid::new_v4()` in `PkceChallenge::generate()` with `getrandom::fill(&mut bytes)`, remove `uuid/v4` from `crates/surfaces/cli/Cargo.toml`, and add a mechanical `uuid/v4` ban check to `crates/conformance/tests/static_dag_and_purity.rs` (`[85%]`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Replace `Uuid::new_v4()` with `getrandom::fill(&mut bytes)` and remove `uuid/v4`** | good | good | good | good |
| B: Keep `Uuid::new_v4()` for PKCE entropy and amend `0538` §4.6 for client-side CSPRNG exceptions | good | mixed | mixed | good |

- **Why A won:** Best on every axis; it costs nothing here. `getrandom` is already in `Cargo.lock`, delivers full 256-bit RFC 7636 PKCE verifier entropy (vs 244-bit UUIDv4 slices), honors `0538` §4.6 verbatim, and prevents recurrence via `static_dag_and_purity.rs`.
- **Why B lost:** Weakens the workspace-wide `uuid/v4` ban for a non-UUID CSPRNG byte-fill use case.

### Q3. Issue 3 (E-3): `MCP_CORE_TOKEN_CAP` overflow wire status (`429`/`P0013` vs `500`/`-32603`)

**Decision:** **Option A — Update `0526` §10 to match live MCP code (HTTP `500` / JSON-RPC `-32603` server budget violation) (`[65%]`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Update `0526` §10 to match live MCP code (HTTP `500` / JSON-RPC `-32603`)** | good | good | good | good |
| B: Change `crates/surfaces/mcp/src/lib.rs:286-298` to return HTTP `429` and include `P0013` | mixed | mixed | mixed | good |

- **Why A won:** Best on every axis; it costs nothing here. Exceeding `MCP_CORE_TOKEN_CAP = 4_000` is a server-side tool-catalog bloat fault rather than a client-retryable `429` rate limit, and keeping HTTP `500` / `-32603` preserves existing MCP wire semantics and tests.
- **Why B lost:** Signals a client-retryable `429` for a server-side configuration defect and churns existing MCP tests.

### Q4. Issue 2 (E-2): Gateway `SQLSTATE P0009` automatic retry loop (`0504` §4.2, §6.1)

**Decision:** **Option A — Amend `0504` §4.2/§6.1 to document immediate `409 Conflict` on `P0009` and defer automatic server-side retries to `M9` (`S-1028`) (`[75%]`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Document immediate `409 Conflict` on `P0009` and defer server-side retries to `M9` (`S-1028`)** | mixed | good | good | good |
| B: Implement 3-attempt 10ms–100ms jittered re-gather/re-decide `P0009` retry loop in `gateway` now | good | good | mixed | mixed |

- **Why A won (and weakest axis):** Keeps `execute_command` deterministic during M8.1 closeout and avoids adding jittered re-execution latency and concurrency risk outside M8.1 scope. Its weakest axis is UX because concurrent writers must retry `409` on the client until `M9`.
- **Why B lost:** Introduces non-trivial retry/backoff and latency behavior into `crates/bin/gateway/src/backend.rs` late in M8.1 closeout.

### Q7. Issue 7 (E-7): README retention policy (58 full-tree READMEs vs 16 deep-module READMEs)

**Decision:** **Option A — Ratify full-tree EGM README coverage (58 READMEs) by amending `0538` §4.1 and `0543` §5 (`[85%]`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Ratify full-tree EGM README coverage (58 READMEs) in `0538` §4.1 and `0543` §5** | good | good | good | mixed |
| B: Prune the repository back to 16 deep-module READMEs and expand `.egmignore` | mixed | good | mixed | good |

- **Why A won (and weakest axis):** Full-tree READMEs already exist, 41 of 53 `crates/`/`sql/` READMEs already have zero drift, and per-directory READMEs improve agent navigation and `/egm-drift-report` precision. Its weakest axis is maintenance cost because future milestones must keep nested `src/README.md` files synchronized.
- **Why B lost:** Deletes 42 accurate directory READMEs and reduces local codebase discoverability.

### Q15. Issue 18: Closed Implementation Seam Records (`0538`–`0523`, `0547` §6/§8)

**Decision:** **Option A — Keep `DECLINE`: preserve closed Implementation Seam Records as point-in-time historical snapshots without rewriting history (`[85%]`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Preserve closed Implementation Seam Records as historical snapshots (`DECLINE`)** | good | good | good | good |
| B: Add explicit Superseded-by callout notes to every outdated section in `0538`–`0547` | mixed | good | mixed | mixed |

- **Why A won:** Best on every axis; it costs nothing here. Preserving closed milestone records keeps historical decision provenance intact while the updated **Normative Baselines** (`q13`) and `0598-index.md` (`q9`) serve as the single current source of truth.
- **Why B lost:** Adds visual noise across 9 historical documents without adding information not already captured by the updated **Normative Baselines** and `0598-index.md`.

## Routine choices

- **Q5 (Issue 4 / E-4 — CLI default `--format`):** Option A (`[70%]`) — Lock `json` as the unconditional default in `0511` §6.5 (operators pass `--format table` explicitly) for deterministic scripting/PTY behavior.
- **Q6 (Issue 5 / E-5 — `pgaaf_outbox_lag_seconds{state="dlq"}`):** Option A (`[90%]`) — Annotate `pgaaf_outbox_lag_seconds{state="dlq"}` in `0504` §8 as deferred to `M9` (`S-1028` OTel telemetry hardening).
- **Q8 (Issues 8 & 17 — `0529` M8.1 spec alignment):** Option A (`[95%]`) — Apply all `0529` alignments (`action` column typed `runtime.migration_action`, remove `--from-package`, add `desk` to permanently blocked schemas, document `--allow-upgrade`, `migrate upgrade`, `--contract`, `--allow-tx1-dry-run`, `--report-out`, align §4.5 to `crates/forma/src/upgrade.rs`, prefix §6 as pre-M8.1 baseline) and re-verify `ste-lint.py --disable synonym-rotation` at `0` violations.
- **Q9 (Issue 9 — `0598-index.md` sync):** Option A (`[95%]`) — Set `timestamp: 2026-12-21`, add `0544` to `§2 Topic Index`, rename line 39 to `Contract Metadata and Derived Surface Projections`, fix broken GFM anchor `#64-dual-path-is_trusted_pooled_session-contract` on line 63, point `Read-Only Projection` to `0528#2-terms`, and add missing `0547` (`Derived AST Projection`, `Gate 5 Optional Seam`, `Temporal Link`) and `0529` (`Compatibility Report`, `Expand/Contract Upgrade Plan`, `Rollback Verification Report`) glossary terms.
- **Q10 (Issues 10 & 11 — 8 M8.1-touched READMEs):** Option A (`[95%]`) — Update `crates/README.md`, `crates/bin/README.md`, `crates/bin/dba-ops/{,src/}README.md`, `crates/forma/{,src/,src/bin/,src/codegen_sql/}README.md` to document `compat`, `upgrade`, `CheckConstraintDef`, `forma compat`, `pub(crate)` SQL emitters, `dba-ops` `upgrade.rs` public API, `--allow-self-upgrade`/`--allow-upgrade` overrides, and `--report-out FILE`.
- **Q11 (Issue 12 — `sql/kernel/README.md`):** Option A (`[95%]`) — Add `runtime.migration_action` on line 20 and update `runtime.schema_migrations` on line 27 for non-unique `package_sha256`, `action` column, `idx_schema_migrations_schema_seq`, and idempotent upgrade block.
- **Q12 (Issue 13 — 3 non-M8.1 READMEs):** Option A (`[95%]`) — Clarify `LinkBeads::decide` `DuplicateLink` PG delegation in `crates/bin/gateway/src/registry/README.md:15`, and add `tests/` boundaries to `crates/conformance/README.md` (11 suites) and `crates/surfaces/rex/README.md` (`hygiene_child_env.rs`).
- **Q13 (Issue 14 — Normative Baselines `0501`–`0514`):** Option A (`[80%]`) — Back-port all ratified `0544`–`0529` updates plus `q4`/`q5`/`q6` alignments into `0501`, `0502`, `0504`, `0507`, `0508`, `0511`, `0513`, and `0514` (following `0543` Q5).
- **Q14 (Issues 15 & 16 — Factual symbol/config fixes & missing navigation links):** Option A (`[90%]`) — Fix factual symbol/config/command inaccuracies in `0541`, `0519`, `0544`, `0546`, `0526` (including `q3`), and `0547`, and add missing `Next:`/`## Navigation` links across `0544`–`0546` and `0547`–`0528` (plus `docs/0501, docs/0598` in `0546` `related:`).

## Verified facts

- `crates/surfaces/cli/Cargo.toml:14` enabled `uuid/v4` in commit `6677e80` (`S-1015`) solely for two `Uuid::new_v4()` calls in `PkceChallenge::generate()` (`crates/surfaces/cli/src/lib.rs:122-123`); `getrandom` (`0.2.17`, `0.3.4`, `0.4.4`) is already present in `Cargo.lock`, and neither `deny.toml` nor `crates/conformance/tests/static_dag_and_purity.rs` previously banned `uuid` feature `"v4"`.
- `crates/surfaces/mcp/src/lib.rs:286-298` returns JSON-RPC `-32603` with HTTP `500` on `MCP_CORE_TOKEN_CAP` breach.
- `crates/bin/gateway/src/registry/b3zl.rs:228-237` explicitly bypasses `Err(B3zlError::DuplicateLink { .. })` so PostgreSQL `b3zl.link_beads(...)` handles duplicate/idempotent replay.
- `sql/kernel/02_runtime_schema.sql:1003-1061` defines `runtime.migration_action`, drops `UNIQUE(package_sha256)` idempotently, adds `action`, and adds `idx_schema_migrations_schema_seq`.
- The full-tree drift audit (`build/egm_artefacts/2026-12-21_DRIFT_REPORT.md`) verified `76` documents (`41` clean, `35` drifted).

## Risks

- **Normative Baseline back-port diff size (`q13`):** Touching 8 baseline docs (`0501`–`0514`) increases PR diff size; mitigate by applying strictly surgical edits backed by `2026-12-21_DRIFT_REPORT.md` citations and re-running `./scripts/local-ci.sh --lane static --lane archify` plus `ste-lint.py --disable synonym-rotation` on `0529`.
- **`getrandom` API version (`q2`):** Match the `getrandom` major version already resolved in `Cargo.lock` (e.g., `0.3` `getrandom::fill` or `0.2` `getrandom::getrandom`) and verify `cargo-deny` licenses remain green.

## Deferred

- **Gateway automatic `SQLSTATE P0009` 3-attempt jittered retry loop (`q4` / `E-2`):** Deferred to `M9` (`S-1028`). Reopen earlier if production contention produces unacceptable client `409` retry rates.
- **`pgaaf_outbox_lag_seconds{state="dlq"}` metric emission (`q6` / `E-5`):** Deferred to `M9` (`S-1028` OTel telemetry hardening).

## Open threads

None.
