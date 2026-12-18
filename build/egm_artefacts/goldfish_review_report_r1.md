Status: resolved

# Goldfish Annotated Review Report — Round 1

**Target:** `docs/05-architecture/0526-pg19-custom-datatypes-architecture-design.md` (`Lines 1-431`; `FeatureRange: 1-307`, `DetailedRange: 308-431`)
**Reviewers Completed (7/7):** `egm-zoom-out`, `egm-comprehension`, `egm-design`, `egm-structural`, `egm-implementation-readiness`, `egm-codebase-details`, `egm-style`
**Round 1 Cleanliness (pre-fix):** NOT CLEAN (`9` deduplicated Blocker clusters, `15` deduplicated Major clusters, `8` Nit clusters). `consecutive_clean_rounds = 0`.
**Auto-Accept Summary:** `26` `PROPOSE FIX` applied, `1` `CONTEST` settled, `5` `DECLINE` low-value Nits, `0` `ESCALATE`.

---

## Prioritized Findings & AI Suggestions

### [B-R1-1] [`egm-design`, `egm-implementation-readiness`, `egm-codebase-details`, `egm-zoom-out`, `egm-comprehension`, `egm-style`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 98, 227, 350, 364, 392 (§5, §7.6, §12.1.2–12.1.5)
* **Discrepancy Description:** Left type-facet storage open (`runtime.contract_metadata` vs sibling `runtime.contract_type_facets`), omitted table/column DDL, and claimed offline `pgaaf_forma` could pre-compute `constraint_def_sha256` matching live `pg_get_constraintdef()`.
* **Rationale:** Violates Zero-Decision Rule and `pg_get_constraintdef()` deparsing mechanics.
* ***AI Suggestion:*** `PROPOSE FIX`
* ***Justification:*** Lock dedicated `runtime.contract_type_facets` keyed by `(type_schema, type_name)` with `ENABLE` + `FORCE RLS`, joined in `runtime.v_contract_realization`, and compute `constraint_def_sha256` inside PostgreSQL at `03_routines_metadata.sql` apply time via `pg_catalog.sha256(pg_catalog.convert_to(pg_catalog.string_agg(pg_catalog.pg_get_constraintdef(c.oid), E'\n' ORDER BY c.conname), 'UTF8'))` (and empty hash for enums/ranges without domain checks; kernel enums included in `contract_type_facets` so `discover_surface()` never hides them).

### [B-R1-2] [`egm-implementation-readiness`, `egm-zoom-out`, `egm-comprehension`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 221–222, 314–325 (§7.5, §12.1.1 items 1 & 3)
* **Discrepancy Description:** Overlapping blanket impls on `PgWire<T>` (`PgEnumLabel` + `PgDomainValue` + concrete `Sha256Digest`) fail Rust coherence (`E0119`); `PgTstzRange` lacks a datetime dependency in `crates/core-axioms/Cargo.toml`; `PgBytes32` is unused YAGNI; exact trait/struct signatures are missing.
* **Rationale:** Will not compile in stable Rust and forces implementer API choices.
* ***AI Suggestion:*** `PROPOSE FIX`
* ***Justification:*** Drop unused `PgBytes32`. Add `time = { version = "0.3", features = ["serde", "formatting", "parsing"] }` (already in `Cargo.lock`) to `crates/core-axioms/Cargo.toml` for `PgTstzRange { start: OffsetDateTime, end: OffsetDateTime }`. Define exact `CommandReceiptV1`, `PgEnumLabel`, and `PgDomainValue` signatures. Split wire wrappers cleanly in `crates/strata/src/wire.rs`: `PgWire<T>` (concrete core types), `PgEnumWire<T: PgEnumLabel>`, and `PgDomainWire<T: PgDomainValue>`.

### [B-R1-3] [`egm-design`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 178–202 (§7.2)
* **Discrepancy Description:** `Commit` statement order for flat `NOT NULL` `runtime.command_idempotency` columns (`attempt_id`, `public_id`, `ledger_seq`, `detail`) was unspecified.
* **Rationale:** Implementer must know how `public_id` and `ledger_seq` are populated before `INSERT ... ON CONFLICT DO SELECT` without sentinel values.
* ***AI Suggestion:*** `PROPOSE FIX`
* ***Justification:*** Document exact `Commit` order verified in `crates/forma/src/codegen_sql/commands.rs`: pre-generate `v_attempt_id := pg_catalog.uuidv7()` and `v_public_id := pg_catalog.uuidv7()` (create) or `p_entity_id` + `v_next_seq := p_expected_ledger_seq + 1` (update), run `INSERT INTO runtime.command_idempotency (...) ON CONFLICT ... DO SELECT`, compare returned `attempt_id = v_attempt_id` to detect replay vs first writer, and execute entity/ledger inserts only for the winner.

### [B-R1-4] [`egm-codebase-details`, `egm-implementation-readiness`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 216, 348–358, 364, 376–378, 392 (§7.4, §12.1.2–12.1.5)
* **Discrepancy Description:** Wave phasing and `bundle_core_sql()` split broke independent wave builds: Wave 2 wrote to `runtime.schema_type_epoch` (created Wave 3) and `runtime.contract_type_facets` (Wave 5); removing `01_types.sql` from `bundle_core_sql()` broke fresh-DB test harnesses and `static_dag_and_purity` drift checks in Wave 2.
* **Rationale:** Every wave must build and pass tests independently.
* ***AI Suggestion:*** `PROPOSE FIX`
* ***Justification:*** Create `runtime.schema_type_epoch` and `runtime.contract_type_facets` in Wave 2 (`sql/kernel/02_runtime_schema.sql`). Keep `bundle_core_sql()` emitting `01_types.sql` + `02_tables_rls.sql` + `03_routines_metadata.sql` for fresh-DB bootstrap SQL (`sql/kernel/03..05_*.sql`) while `dba-ops` executes `FormaPackage` units in two transactions (`01_types.sql` in Tx 1, `02`+`03` in Tx 2). Regenerate `forma/dist/**`, `sql/kernel/03..05_*.sql`, and `crates/decisions/*/src/generated/mod.rs` at the end of Wave 2 and Wave 4 so `static_dag_and_purity` passes after every wave.

### [B-R1-5] [`egm-codebase-details`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 366–368 (Wave 3 item 13)
* **Discrepancy Description:** Wave 3 omitted `crates/bin/gateway/src/lib.rs`, `crates/conformance/src/harness.rs`, and `crates/conformance/tests/wave1_surfaces.rs` which call `verify_schema_hash` or bind `&str` into `runtime.schema_migrations.package_sha256`.
* **Rationale:** Wave 3 would fail to compile/pass tests.
* ***AI Suggestion:*** `PROPOSE FIX`
* ***Justification:*** Add all three files plus Wave 3 `runtime` enum/array call sites to Wave 3's explicit file list.

### [B-R1-6] [`egm-codebase-details`, `egm-implementation-readiness`, `egm-comprehension`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 77, 118, 160, 402–404 (Wave 5 item 21)
* **Discrepancy Description:** Wave 5 omitted `crates/surfaces/web/src/views.rs`, `crates/surfaces/mcp/src/lib.rs`, and `DiscoveryEnvelope` struct-literal files across `web`, `a2ui`, `rex`, `desktop-slint`, `http`, and `mcp`; prose said "five Leaf Surface Crates" while diagram/enum listed eight.
* **Rationale:** Removing `parse_operation_args_with_options` and adding `type_catalog` to `DiscoveryEnvelope` breaks all eight surface crates.
* ***AI Suggestion:*** `PROPOSE FIX`
* ***Justification:*** Clarify all eight Leaf Surface Crates (`cli`, `http`, `mcp`, `web`, `tui`, `a2ui`, `rex`, `desktop-slint`), add every affected surface file to Wave 5's explicit list, and use `#[serde(default)]` on `DiscoveryEnvelope.type_catalog`.

### [B-R1-7] [`egm-codebase-details`, `egm-implementation-readiness`] - Severity: 🔴 Blocker
* **Affected Scope:** Line 358 (Wave 2 item 11)
* **Discrepancy Description:** Claimed `cmd_migrate_apply` already uses `pg_advisory_xact_lock`; codebase inspection shows `cmd_migrate_apply_atelier` uses `pg_advisory_xact_lock(pg_catalog.hashtextextended('pgaaf:migrate:' || $1, 0))` while `cmd_migrate_apply` acquires no lock.
* **Rationale:** Inaccurate codebase description.
* ***AI Suggestion:*** `PROPOSE FIX`
* ***Justification:*** Specify *adding* session-scoped `pg_advisory_lock` to `cmd_migrate_apply` and *switching* `cmd_migrate_apply_atelier` from `pg_advisory_xact_lock` to `pg_advisory_lock`, both sharing lock key `pg_catalog.hashtextextended('pgaaf:migrate:' || $1, 0)` with an explicit unlock guard and bounded `lock_timeout`.

### [B-R1-8] [`egm-implementation-readiness`, `egm-design`, `egm-zoom-out`, `egm-comprehension`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 82, 175, 287–288, 368, 408 (§3, §7.1, §9, §12.1.3, §12.1.5)
* **Discrepancy Description:** `64 KiB` / depth-8 JSONB cap had no DDL check, no Rust file owner, and no numeric latency threshold for the Wave 3 PG 19.0 microbenchmark.
* **Rationale:** Violates `A1` DB-first invariant and Zero-Decision Rule.
* ***AI Suggestion:*** `PROPOSE FIX`
* ***Justification:*** Add `pg_catalog.octet_length(VALUE::text) <= 65536` directly to `runtime.no_null_jsonb_object` DDL, assign 1-indexed depth-8 JSONB validation to `crates/core-axioms/src/lib.rs` (invoked by `crates/bin/gateway/src/backend.rs`, returning `P0013`), and set the Wave 3 PG 19.0 microbenchmark gate to `< 2.0 ms` p99 per worst-case `64 KiB` / depth-8 `INSERT`.

### [B-R1-9] [`egm-implementation-readiness`, `egm-codebase-details`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 176, 214–215, 228–229, 340–342, 352–354, 364, 372–374, 392, 402–404
* **Discrepancy Description:** Missing concrete enum names/labels (9 enums), missing `FormaIR` `[enums]`/`[domains]` TOML syntax and `ascii_pattern` Rust regex dependency, missing `VerticalExtension` value column schemas, and missing `discover_surface()` JSON / `TypeCatalog` Rust API contract.
* **Rationale:** Violates Zero-Decision Rule across Waves 2–5.
* ***AI Suggestion:*** `PROPOSE FIX`
* ***Justification:*** Specify all 9 enum type names and exact label lists, exact `[enums]`/`[domains]` TOML schema, `regex` + `OnceLock` in `crates/decisions/*/Cargo.toml` for `ascii_pattern`, exact `VerticalExtension` value columns + `optional: bool` on `SidecarDef`, and exact `discover_surface()` `types`/`arg_specs` JSON + `TypeCatalog` method signatures + `include_constraint_defs` extended discovery flag.

---

### [M-R1-1] [`egm-design`, `egm-structural`] - Severity: 🟡 Major
* **Affected Scope:** Lines 285–290 (§9)
* **Discrepancy Description:** Missing dedicated **Risks & Limits** section covering rollback procedures, orphan `pg_enum` operator recovery, Core MCP 4,000-token overflow, standby WAL replay lag, and `pg_advisory_lock` non-pooled session limits.
* ***AI Suggestion:*** `PROPOSE FIX` — Add `## 10. Risks and Limits` (renumbering subsequent H2 sections and TOC) with concrete failure modes, limits, and mitigations.

### [M-R1-2] [`egm-zoom-out`, `egm-design`] - Severity: 🟡 Major
* **Affected Scope:** Lines 68, 204–210, 344–350, 374 (§1, §7.3, §12.1.2, §12.1.4)
* **Discrepancy Description:** Conflated mandatory `1:1` migration-backfill `SidecarConvergence::VerticalExtension` with permanent optional `0..1` domain extension tables, and lacked projection-only 3VL guardrails and `DELETE`-to-clear semantics.
* ***AI Suggestion:*** `PROPOSE FIX` — Add `optional: bool` (default `false`) and `default: Option<String>` to `SidecarDef` so `optional = true` emits directly in `02_tables_rls.sql` in the owning domain schema (no `migration_staging` backfill, `DELETE` permitted to clear absence), and scope `linter.rs` `OuterJoinForbidden` exemption to projection-only `LEFT JOIN`s (forbidding unguarded predicates on nullable right-side columns).

### [M-R1-3] [`egm-zoom-out`] - Severity: 🟡 Major
* **Affected Scope:** Lines 214, 342 (§7.4, §12.1.2)
* **Discrepancy Description:** `FormaTypeRef` included unproduced `Composite` and `Range` variants.
* ***AI Suggestion:*** `PROPOSE FIX` — Trim `FormaTypeRef` to `Builtin | Domain | Enum` (YAGNI; `runtime.bounded_tstzrange` is a `Domain`, `runtime.command_receipt_v1` is a fixed kernel return type).

### [M-R1-4] [`egm-design`, `egm-implementation-readiness`, `egm-comprehension`] - Severity: 🟡 Major
* **Affected Scope:** Lines 112, 223, 280, 398–400 (§6.2, §7.5, §8.8, §12.1.5)
* **Discrepancy Description:** Pool cache invalidation omitted startup and `LISTEN` reconnect re-query of `runtime.schema_type_epoch`, standby WAL replay lag handling, per-connection epoch wrapper mechanics, and scoped `0A000` cached-plan error filtering.
* ***AI Suggestion:*** `PROPOSE FIX` — Specify startup + `LISTEN` reconnect `SELECT epoch FROM runtime.schema_type_epoch WHERE id = 1`, custom `deadpool::managed::Manager` tracking per-connection `u64` epoch, `(timeline_id, lsn)` causal wait on `standby_pool`, and pre-execution retry scoped strictly to `SQLSTATE 0A000` with message matching `cached plan must not change result type`.

### [M-R1-5] [`egm-design`, `egm-implementation-readiness`] - Severity: 🟡 Major
* **Affected Scope:** Lines 289, 364 (§9, §12.1.3)
* **Discrepancy Description:** `runtime.schema_migrations.package_sha256` bootstrap `ALTER COLUMN TYPE` omitted dropping the legacy `CHECK (package_sha256 ~ '^[0-9a-f]{64}$')` constraint and lacked an `atttypid = 'pg_catalog.bpchar'::regtype` idempotency guard.
* ***AI Suggestion:*** `PROPOSE FIX` — Wrap the bootstrap migration in an `atttypid = 'pg_catalog.bpchar'::regtype` `DO` block that drops the legacy regex `CHECK` before `ALTER COLUMN TYPE`.

### [M-R1-6] [`egm-comprehension`] - Severity: 🟡 Major
* **Affected Scope:** Lines 216, 289, 350 (§7.4, §9, §12.1.2)
* **Discrepancy Description:** Domain constraint evolution in `01_types.sql` was unspecified for existing domains whose `FormaTypeRef` bounds change.
* ***AI Suggestion:*** `PROPOSE FIX` — Specify idempotent named-constraint reconciliation in `01_types.sql` (`ALTER DOMAIN ... ADD CONSTRAINT <name> CHECK (...) NOT VALID` + `VALIDATE CONSTRAINT` for mutable tables, or forward-only `NOT VALID` on append-only `*_fact` tables).

### [M-R1-7] [`egm-comprehension`, `egm-structural`] - Severity: 🟡 Major
* **Affected Scope:** Lines 9, 66–118, 210, 293–299 (§1–§7, §10)
* **Discrepancy Description:** Missing inline glosses/early links for core PGaAF terms (`Archify`, `FormaIR`, `Sidecar Migration Table`, `Core MCP Tier`, `CommandKind`, `DecisionSlice`, `Contract Realization View`, `Atelier`/`DomainRegistry`, `PolicyEpochCoordinator`, `CausalReadRouter`, `desk` = `ledgerdesk`), missing link for `0307 §2.2`, and confusing "fail-open" phrasing for `VerticalExtension` RLS drift.
* ***AI Suggestion:*** `PROPOSE FIX` — Add concise inline glosses + relative links at first mention (including `0307`), add `docs/0307` to frontmatter `related:` and Additional Resources, and clarify that RLS drift causes silent `Option::None` data omission (stricter drift) or unauthorized row exposure (looser drift).

### [M-R1-8] [`egm-codebase-details`, `egm-implementation-readiness`] - Severity: 🟡 Major
* **Affected Scope:** Lines 328, 372–425 (§12.1–§12.2)
* **Discrepancy Description:** Verification commands missed `--ignored` + `PGAAF_SEAMS_DSN` on `optional_seams`, missed `--drift` flags on `forma check`, omitted `tokio-postgres` from `deny.toml` `wrappers`, used unexpanded globs (`models/*.toml`, `{a,b,c}`), omitted `forma/dist/**`, and lacked per-wave checkpoints plus the 6 `no_null_jsonb_object` test cases.
* ***AI Suggestion:*** `PROPOSE FIX` — Expand all hand-authored paths explicitly (keeping `forma/dist/**` glob for generated output), fix all verification commands and `deny.toml` `wrappers`, enumerate the 6 `no_null_jsonb_object` cases, and add per-wave pass checkpoints.

### [M-R1-9] [`egm-style`] - Severity: 🟡 Major
* **Affected Scope:** Lines 66–425 (FullFile)
* **Discrepancy Description:** Over-long sentences (`> 25` words), passive voice in §4/§5/§8, phrasal verb `"Cut over"`, uncalibrated `"zero-downtime"` and `"fast"` goals, synonym rotation (`updates`/`bumps`/`increments`).
* ***AI Suggestion:*** `PROPOSE FIX` — Calibrate goals, replace `"Cut over"` with `"Switch"`, standardize on `"increments"`, convert §4/§5/§8 to active voice, and split long compound sentences while keeping `ste-lint.py` at `0` hard violations.

### [N-R1-1] [`egm-structural`, `egm-design`, `egm-style`, `egm-comprehension`] - Severity: 🟢 Nit
* **Affected Scope:** Lines 60–62, 68, 74, 84, 173–175, 201–202, 215, 280–281, 289
* **Discrepancy Description:** Duplicate metadata block below TOC, asymmetric Alternative H rejection reason, hyphenated vs underscored Cargo names, unexpanded `SQLSTATE` names (`23502`, `42P13`, `2BP01`), `ascii_pattern` token grammar, colloquial verbs (`ships`/`lands`), trailing inline `;`.
* ***AI Suggestion:*** `PROPOSE FIX` — Fix all of these cleanly during the Round 1 pass.

### [N-R1-2] [`egm-zoom-out`] - Severity: 🟢 Nit
* **Affected Scope:** Lines 201, 209 (§7.2, §7.3)
* **Discrepancy Description:** Naming `v_public_id` / `walk_table_with_joins` in §7.
* ***AI Suggestion:*** `PROPOSE FIX` — Keep `§7` at architectural altitude (rule/interface names only) and keep internal symbols in `§12`.

### [C-R1-1] [`egm-structural`] - Severity: 🟢 Nit (CONTEST — Settled)
* **Affected Scope:** Lines 58, 120, 231, 283, 291, 306, 410, 427
* **Discrepancy Description:** Horizontal rule (`---`) placement between sections.
* ***AI Suggestion:*** `CONTEST`
* ***Justification:*** `s-a-c-doc-format-parity` §3 requires `---` after the collapsible TOC, and `egm-draft/references/design_doc.md` places `---` between major phase groups (Context / Technical / Alternatives / NFR / Implementation). Settled — no change needed beyond clean section boundaries.
