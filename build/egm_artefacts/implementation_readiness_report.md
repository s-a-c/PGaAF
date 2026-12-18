# Stage 9 — Implementation Readiness & Codebase Details Report

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/cdt/build/egm_artefacts/concepts_brief.md` (`DetailedRange`: lines 71–79, full brief audited)
Reviewers: `egm-implementation-readiness`, `egm-codebase-details`

---

## Part A: `egm-codebase-details` (Verified Against Live Codebase in `cdt/`)

### Blockers
1. **[Blocker] `crates/forma/src/linter.rs:377-390` Unconditionally Bans Every `LEFT JOIN`:** `walk_table_with_joins` emits `LintViolationKind::OuterJoinForbidden` on all `JoinOperator::LeftOuter(_)`, blocking `q8`'s 1:1 Optional Companion Tables until `linter.rs` explicitly exempts declared optional companion tables while keeping `migration_staging` sidecars forbidden.
2. **[Blocker] `dba-ops` Advisory-Lock Atomicity & `bundle_core_sql` Break Under `01_types.sql` Split (`M1`, Wave 2):**
   - `crates/forma/src/codegen_sql/mod.rs:27` currently emits `01_domains.sql`.
   - `cmd_migrate_apply_atelier` (`crates/bin/dba-ops/src/main.rs:515`) uses transaction-scoped `pg_advisory_xact_lock(...)`. Pre-committing `01_types.sql` in Tx 1 releases the advisory lock before Tx 2 begins, creating a migration race unless switched to session-scoped `pg_advisory_lock`/`pg_advisory_unlock`.
   - `bundle_core_sql()` (`codegen_sql/mod.rs:63-75`) concatenates units into single files executed via one `batch_execute()` in `tier1_axioms.rs:149-151`, which will still hit `SQLSTATE 55P04` on additive enum migrations.
3. **[Blocker] `runtime.sha256_bytes` (`bytea`) Breaks Unlisted `String`/`btrim()` Call Sites Outside `crates/strata` (`q4`, Waves 3–4):**
   - `crates/bin/dba-ops/src/main.rs:184-187` binds hex `&str` into `runtime.schema_migrations.package_sha256`.
   - `crates/bin/dba-ops/src/main.rs:454, 470` reads `atelier.list_revisions($1)` `forma_ir_sha256` as `String`.
   - `crates/conformance/tests/tier1_axioms.rs:106, 153` executes `SELECT pg_catalog.btrim(package_sha256)` and inserts hex `String`.
4. **[Blocker] Dynamic `Atelier Deployment Pull` (`M4`, Wave 5) Has No Dynamic Dispatch Path in `DomainRegistry`:** `crates/bin/gateway/src/registry.rs:88-94` registers only 3 compiled modules (`LedgerDesk`, `Atelier`, `B3zl`), and `backend.rs:367, 418` returns `404 Not Found` for any other schema.

### Majors
1. **[Major] `'attempt_id'` Sentinel Exists in 4 of 6 Templates (Not 6 of 6, Never Returned):** Present only in `AssignWorkItem`, `ReserveSlot`, `UpdateEntity`, `InsertTemporal` (`routines.rs`, `commands.rs`), overwritten before `RETURN`.
2. **[Major] `sqlparser = "0.53"` Is Already a Dependency of `crates/forma`:** `crates/forma/Cargo.toml:16` and `linter.rs:174` already parse domain `CHECK` expressions; the real reason for a closed constraint AST is cross-engine semantic parity, not lack of a parser.
3. **[Major] Pool Cache Invalidation Omits `standby_pool`, `PolicyEpochCoordinator`, and Direct `postgres-types`/`bytes` Deps:** `CausalReadRouter` (`strata/src/lib.rs:362-367`) owns both `primary_pool` and `standby_pool`; `PolicyEpochCoordinator` (`strata/src/lib.rs:496-580`) already owns `LISTEN`; `crates/strata/Cargo.toml` does not yet declare `postgres-types` or `bytes` directly.
4. **[Major] `tier1_axioms.rs` Schema Filter Misses `atelier` and `b3zl`:** `load_kernel_sql` (`tier1_axioms.rs:28-40`) loads only `01`–`03`, and `count_nullable` (L463) checks only `runtime`, `desk`, `migration_staging`.
5. **[Major] Missing Explicit `Create`/`Modify`/`Delete` File Allowlist Across Waves 1–5.**

### Nits
1. **[Nit] Cargo Crate Identifiers Use `pgaaf-*` Prefix (`pgaaf_core_axioms`, `pgaaf_foundation`, `pgaaf_strata`, `pgaaf_forma`).**
2. **[Nit] Existing Discovery Symbols:** Reference `pgaaf_foundation::DiscoveryEnvelope`, `MCP_CORE_TOKEN_CAP = 4_000`, `pgaaf_foundation::estimate_mcp_tokens`, and `operation_to_mcp_tool`.

---

## Part B: `egm-implementation-readiness` (Zero-Decision Audit)

**Verdict:** FAIL as an implementation plan (acceptable as a Concepts Brief prior to `/egm-draft`, but must lock 6 contracts before Phase 5 coding):
1. **[Blocker]** Exact repository-relative file allowlist (`Create`/`Modify`/`Delete`) per wave.
2. **[Blocker]** Exact ordered PG attributes, domain-over-composite `CHECK`, Rust `CommandReceiptV1` fields, and flat `runtime.command_idempotency` DDL for `q6`.
3. **[Blocker]** Concrete `schema_type_epoch` storage/delivery/rotation mechanism, exact `core_axioms` traits behind `PgWire<T>`, and dynamic `Atelier` codec path.
4. **[Blocker]** Exact `FormaIR` `[domains]`/`[enums]` TOML schema, SQL/Rust/JSON Schema mappings, idempotent `DO` block pattern for `CREATE TYPE`/`CREATE DOMAIN`, and `dba-ops` partial-rollback ledger behavior.
5. **[Blocker]** Exact `runtime` enum label sets, `no_null_jsonb_object` byte/depth cap, `seam_partman` assignment, and exact Wave 4 1:1 Optional Companion Table inventory + RLS templates.
6. **[Blocker]** Exact `discover_surface()` JSON schema (`$defs`/`$ref`, `arg_specs`, revision gating) and `foundation::TypeCatalog` interface.
7. **[Major]** Complete per-wave Test Plan (including `pg_temp` composite test in Wave 1 and in-place vs reset upgrade rule for `02_runtime_schema.sql` in Wave 3).
8. **[Nit]** Enumerate exact `GLOSSARY.md` terms in Wave 1 and expand Waves 1–5 into a formal Technical Design via `/egm-draft`.
