# Consolidated EGM Review Report: PG 19 Custom Datatypes Concepts Brief

* **Target:** `build/egm_artefacts/concepts_brief.md` (79 lines, `cdt` worktree, `HEAD f275fdc`)
* **Date:** 2026-12-17
* **Reviewers (8 fresh-context Goldfish subagents):** `egm-zoom-out`, `egm-inventive-catalyst`, `egm-comprehension`, `egm-design`, `egm-structural`, `egm-style`, `egm-implementation-readiness`, `egm-codebase-details`
* **Consolidated Tally:** 8 Blocker clusters · 10 Major clusters · 4 Nit clusters

---

## 1. Consolidated Blocker Clusters

### B-01. `runtime.command_receipt_v1` rolling-upgrade deadlock (`42P13`) and missing attribute schema
* **Sources:** `egm-design` #2, `egm-implementation-readiness` #2, `egm-comprehension` #2, `egm-structural` #3
* **Finding:** `CREATE OR REPLACE FUNCTION` rejects return-type changes from `runtime.command_receipt_v1` to `_v2` with `SQLSTATE 42P13`. Dropping and recreating `Commit` functions breaks in-flight older gateways, churns `runtime.contract_metadata.proc_oid` (and `contract_task_bindings` FKs), and fails with `2BP01` on `BEGIN ATOMIC` callers. The brief also omits the exact attribute list and drops the locked `attempt_id uuid NOT NULL` column from `Goals` and `Wave 5`.
* **Action:** Decide whether to adopt dual-versioned expand/contract `Commit` routines with explicit attributes or keep a single stable `runtime.command_receipt_v1` (`(public_id uuid, ledger_seq bigint, replayed boolean, detail runtime.no_null_jsonb_object)`) while moving `attempt_id` to a `NOT NULL` column on flat `runtime.command_idempotency`.

### B-02. `crates/forma/src/linter.rs` unconditionally bans `LEFT JOIN`, and `VerticalExtension` already exists
* **Sources:** `egm-codebase-details` #1, `egm-zoom-out` #3, `egm-design` #8
* **Finding:** `walk_table_with_joins` (`crates/forma/src/linter.rs:377–390`) rejects every `LEFT JOIN` with `LintViolationKind::OuterJoinForbidden`, blocking `q8` Optional Companion Tables. Meanwhile, `crates/forma/src/ir.rs:119–138` already defines `SidecarConvergence::VerticalExtension`. `LEFT JOIN` also introduces silent `Option::None` fail-open risk if companion `FORCE RLS` policies drift from the parent table.
* **Action:** Unify Optional Companion Tables with `SidecarConvergence::VerticalExtension` (permanent schema tables), exempt declared vertical extensions in `linter.rs` while keeping `migration_staging` forbidden, and add a Tier 1 RLS-parity falsifier.

### B-03. `01_types.sql` pre-commit split breaks `dba-ops` `pg_advisory_xact_lock` and `bundle_core_sql()`
* **Sources:** `egm-codebase-details` #2, `egm-design` #5, `egm-inventive-catalyst` #2, `egm-structural` #3
* **Finding:** `cmd_migrate_apply_atelier` (`crates/bin/dba-ops/src/main.rs:515`) guards migrations with transaction-scoped `pg_advisory_xact_lock(...)`. Pre-committing `01_types.sql` in Tx 1 releases the lock before Tx 2 begins. `bundle_core_sql()` also executes inside one `batch_execute()` transaction in `tier1_axioms.rs:149–151` (`SQLSTATE 55P04` risk), and a rolled-back Tx 2 leaks the committed `pg_enum` label into `discover_surface()`.
* **Action:** Switch `dba-ops` to session-scoped `pg_advisory_lock`/`pg_advisory_unlock`, separate `01_types.sql` from `bundle_core_sql()` execution, intersect `discover_surface()` `pg_enum` output with committed `contract_metadata` labels, and restore the `q7` enum-removal shadow-swap specification.

### B-04. Dual source of truth for `TypeCatalog` and over-engineered 10-operator `FormaTypeRef` AST
* **Sources:** `egm-zoom-out` #1, `egm-inventive-catalyst` #1, `egm-design` #6, `egm-implementation-readiness` #4, #6
* **Finding:** The brief claims `FormaTypeRef` compiles a 10-operator AST into `$defs` JSON Schema while `discover_surface()` also emits `$defs` from `pg_catalog` (`pg_constraint` only exposes raw SQL via `pg_get_constraintdef()`). Half of the 10 operators belong exclusively to hand-authored `runtime.*` kernel domains, leaving only 4 app text domains. Arbitrary `regex` and `min_len`/`max_len` diverge across PG POSIX ARE, Rust `regex`, and ECMA-262.
* **Action:** Keep kernel domains in `02_runtime_schema.sql` and trim `FormaTypeRef` to minimal app constraints (`min_len`, `max_len`, `ascii_pattern`, `int_range`, `[enums]`). Store pre-compiled JSON facets in `runtime.contract_metadata`, parity-checked by the Contract Realization View, so `discover_surface()` stays the single `A5` source of truth.

### B-05. Pool cache invalidation (`B2`) is simultaneously triple-redundant and operationally incomplete
* **Sources:** `egm-design` #1, `egm-zoom-out` #2, `egm-codebase-details` Major #3, `egm-inventive-catalyst` #4, `egm-comprehension` #3
* **Finding:** Stacking `clear_type_cache()`, `statement_cache.clear()`, and pool rotation is redundant, yet `concepts_brief.md` omits `standby_pool` (`CausalReadRouter`), omits reusing `PolicyEpochCoordinator` (`crates/strata/src/lib.rs:496–580`), and leaves lost `NOTIFY`, thundering-herd reconnects, standby lag, and in-flight `0A000` errors unhandled.
* **Action:** Store durable `schema_type_epoch` in `runtime` and reuse `PolicyEpochCoordinator` `LISTEN` as a fast-path hint. Tag connections with a generation counter to clear OID and statement caches lazily on recycle across `primary_pool` and `standby_pool`, plus one bounded pre-execution `0A000` retry.

### B-06. `runtime.sha256_bytes` (`bytea`) misses 3 live `String`/`btrim()` call sites and `seam_partman`
* **Sources:** `egm-codebase-details` #3, `egm-design` #9, `egm-structural` #3, `egm-zoom-out` #6
* **Finding:** Cutting `package_sha256` and `forma_ir_sha256` to `bytea` breaks `dba-ops/src/main.rs:184–187, 454, 470` and `tier1_axioms.rs:106, 153`. `seam_partman.audit_fact.payload_hash` (the 5th SHA-256 table) is unassigned across Waves 1–5. Adding `runtime.sha256_to_hex()`/`sha256_from_hex()` wrappers also reinvents built-in `pg_catalog.encode`/`decode` (Gate 3).
* **Action:** Update all `dba-ops`, `strata`, and `tier1_axioms.rs` call sites together in Wave 3, assign `seam_partman.audit_fact.payload_hash` explicitly, specify `runtime.schema_migrations` bootstrap upgrade order, and use built-in `pg_catalog.encode`/`decode` instead of kernel wrapper functions.

### B-07. `runtime.no_null_jsonb_object` lacks concrete CPU/DoS bounds, benchmark, and append-only upgrade rule
* **Sources:** `egm-design` #3, `egm-zoom-out` #5, `egm-comprehension` #3, `egm-implementation-readiness` #5
* **Finding:** Recursive `jsonb_path_exists(VALUE, '$.** ? (@ == null)')` has no concrete byte/depth cap, no PG 19.0 worst-case latency gate, no policy for Rust `Option<T>` `serde_json` `null` serialization, and no migration rule for immutable `A3` `*_fact` tables.
* **Action:** Pin a concrete ingress/SQL payload cap (such as `64 KiB` and max depth `8`) and add a PG 19.0 microbenchmark gate. Enforce `#[serde(skip_serializing_if = "Option::is_none")]` in Rust ADTs and state the greenfield cutover or `NOT VALID` forward-only rule for `*_fact` tables.

### B-08. Dynamic `Atelier` codec (`M4`) lacks a `DomainRegistry` dispatch path and duplicates static codecs
* **Sources:** `egm-codebase-details` #4, `egm-zoom-out` #4, `egm-inventive-catalyst` #3
* **Finding:** `DomainRegistry` (`crates/bin/gateway/src/registry.rs:88–94`) only serves 3 static compiled modules and returns `404` for dynamic `Atelier` schemas. Maintaining two parallel binary codecs in `crates/strata` duplicates wire plumbing without a proven performance need.
* **Action:** Unify on one `pg_type` `Kind`-driven wire engine in `crates/strata` paired with a future dynamic `DomainModule`, or defer dynamic `Atelier` binary codecs until dynamic `DomainRegistry` dispatch ships.

---

## 2. Consolidated Major Clusters

1. **M-01 (`egm-comprehension` #1–#9):** `concepts_brief.md` is not self-contained for a naive reader — inline one-sentence definitions or links are needed for `A1`–`A8`, `Rejection Gate 3`, `PGaAF`, `Forma`, `Archify`, `dba-ops`, workspace crates, and Tier 1 falsifiers.
2. **M-02 (`egm-design` #4, `egm-structural` #1, `egm-style` #4):** `Alternatives Weighed` uses bare `Rejected by author (qN)` without linking `0326` §4.1–§4.8, and the brief lacks a dedicated `Risks, Limits & Mitigations` section (`feature-spec-standard.md`).
3. **M-03 (`egm-comprehension` #7, `egm-structural` #2, `egm-style` #2, `egm-zoom-out` #7):** Line 14 cites 9 Majors and 3 Nits, lines 23–31 list `M1`–`M7`, line 73 cites undefined `M8`, and `M9`/Nits are absent. Remove internal Goldfish review scaffolding from the brief.
4. **M-04 (`egm-codebase-details` Major #1, #2):** Fix two factual inaccuracies against on-disk code: `'attempt_id'` is in 4 of 6 `CommandKind` templates (overwritten before `RETURN`), and `crates/forma/Cargo.toml:16` already depends on `sqlparser = "0.53"`.
5. **M-05 (`egm-design` #7, `egm-implementation-readiness` #3):** `core_axioms::PgTstzRange` JSON `{"start","end"}` drops bound inclusivity unless `runtime.bounded_tstzrange` enforces canonical `[)` half-open bounds (`lower_inc(VALUE) AND NOT upper_inc(VALUE)`).
6. **M-06 (`egm-structural` #4, `egm-codebase-details` Major #4):** Align the Wave 1 stored-composite CI falsifier with `M7` to catch `typtype = 'c'`, domain-over-composite, and composite arrays. Run it across all non-system schemas, including `04_atelier_app.sql` and `05_b3zl_app.sql`.
7. **M-07 (`egm-style` #1, `egm-design` #9):** Calibrate the Ideal Final Result by dropping `< 2,500` tokens in favor of `<= 4,000` with an explicit overflow policy. Qualify static checks vs dynamic `Atelier` and label `0 B`–`4 B` as representation overhead.
8. **M-08 (`egm-style` #3, `egm-zoom-out` #5):** Trim the redundant TRIZ methodology table and keep `concepts_brief.md` at architecture altitude (drop unmotivated `PgEnumLabel` or justify it).
9. **M-09 (`egm-implementation-readiness` #1, #7, `egm-codebase-details` Major #5):** Before Phase 5 coding (during `/egm-draft`), add exact `Create`/`Modify`/`Delete` file paths, `postgres-types` + `bytes` direct deps in `crates/strata/Cargo.toml`, `postgres-types` ban in `deny.toml`, and per-wave test matrices.
10. **M-10 (`egm-implementation-readiness` #8):** Ensure Wave 1 verifies `CommandReceiptV1` via a `pg_temp` composite test before Wave 5 lands `runtime.command_receipt_v1`, and assign `*_fact.payload` fixture cleanup to the exact wave flipping each table.

---

## 3. Consolidated Nit Clusters

1. **N-01 (`egm-codebase-details` Nit #1, #2, `egm-structural` #5):** Use exact Cargo crate names (`pgaaf_core_axioms`, `pgaaf_foundation`, `pgaaf_strata`, `pgaaf_forma`), include `crates/forma` in the zero-`postgres-types` list, and name existing discovery symbols (`DiscoveryEnvelope`, `MCP_CORE_TOKEN_CAP`, `estimate_mcp_tokens`, `operation_to_mcp_tool`).
2. **N-02 (`egm-style` #5, #6, `egm-comprehension` #10–#12):** Replace informal phrasing (`strictly`, `zero-cost`, `on-disk tax`, `independently green`, `btrim() glue`, `ship`), standardize on `PostgreSQL 19.0` / `PG 19`, and use canonical `GLOSSARY.md` terms (**Core MCP Tier**, **Sidecar Migration Table**).
3. **N-03 (`egm-implementation-readiness` #9, `egm-structural` #6):** List exact new `GLOSSARY.md` terms in Wave 1 (`Contract-Seam Composite`, `FormaTypeRef`, `Optional Companion Table` / `VerticalExtension`).
4. **N-04 (`egm-design` #11):** Include concise inline lists for the 5 SHA-256 tables, 6 `CommandKind` templates, and exact `runtime.bounded_tstzrange` `CHECK` predicate.

---

## 4. Traceability Matrix

| Consolidated ID | Raw Reviewer Findings Mapped |
| --- | --- |
| `B-01` | `egm-design` #2, `egm-impl-readiness` #2, `egm-comprehension` #2, `egm-structural` #3 |
| `B-02` | `egm-codebase-details` B1, `egm-zoom-out` #3, `egm-design` #8 |
| `B-03` | `egm-codebase-details` B2, `egm-design` #5, `egm-inventive-catalyst` #2, `egm-structural` #3 |
| `B-04` | `egm-zoom-out` #1, `egm-inventive-catalyst` #1, `egm-design` #6, `egm-impl-readiness` #4/#6 |
| `B-05` | `egm-design` #1, `egm-zoom-out` #2, `egm-codebase-details` M3, `egm-inventive-catalyst` #4, `egm-comprehension` #3 |
| `B-06` | `egm-codebase-details` B3, `egm-design` #9, `egm-structural` #3, `egm-zoom-out` #6 |
| `B-07` | `egm-design` #3, `egm-zoom-out` #5, `egm-comprehension` #3, `egm-impl-readiness` #5 |
| `B-08` | `egm-codebase-details` B4, `egm-zoom-out` #4, `egm-inventive-catalyst` #3 |
| `M-01`–`M-10` | All remaining Major findings across all 8 reviewers |
| `N-01`–`N-04` | All Nit findings across all 8 reviewers |
