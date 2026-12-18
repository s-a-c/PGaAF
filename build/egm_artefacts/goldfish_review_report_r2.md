Status: resolved

# Goldfish Annotated Review Report — Round 2

**Target:** `docs/05-architecture/0526-pg19-custom-datatypes-architecture-design.md` (`Lines 1-465`; `FeatureRange: 1-331`, `DetailedRange: 332-465`)
**Reviewers Completed (7/7):** `egm-zoom-out`, `egm-comprehension`, `egm-design`, `egm-structural`, `egm-implementation-readiness`, `egm-codebase-details`, `egm-style`
**Round 2 Cleanliness (pre-fix):** NOT CLEAN (`10` deduplicated Blocker clusters, `12` deduplicated Major clusters, `9` Nit clusters; `egm-structural` passed with 0 Blockers/0 Majors). `consecutive_clean_rounds = 0`.
**Auto-Accept Summary:** `29` `PROPOSE FIX` applied, `0` new `CONTEST`, `2` `DECLINE` low-value Nits, `0` `ESCALATE`.

---

## Prioritized Findings & AI Suggestions

### [B-R2-1] [`egm-zoom-out`, `egm-implementation-readiness`, `egm-codebase-details`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 242, 420, 432 (§7.6, §13.1.5 #19 & #22)
* **Discrepancy Description:** Changed `runtime.discover_surface` signature to `(smallint, boolean)` dropping `p_surface`/`p_mcp_tier`, added YAGNI `p_include_constraint_defs`/`constraint_defs?`, and mismatched `"types"` vs `DiscoveryEnvelope.type_catalog` without `#[serde(rename = "types")]`.
* ***AI Suggestion:*** `PROPOSE FIX` — Keep the existing 3-parameter signature `(p_surface text DEFAULT 'all', p_client_major integer DEFAULT 3, p_mcp_tier text DEFAULT 'core')`, drop speculative `p_include_constraint_defs`/`constraint_defs?`, pin `#[serde(default, rename = "types")] pub type_catalog: TypeCatalog`, and define `DiscoveredOperation.arg_specs: Vec<OperationArgSpec>`.

### [B-R2-2] [`egm-design`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 236, 310 (§7.5, §10)
* **Discrepancy Description:** Advancing `standby_pool` `local_epoch = primary_target_epoch` before standby WAL finishes replaying primary DDL permanently poisons standby caches; client-side `tokio_postgres` OID/enum decode errors were omitted from retry handling.
* ***AI Suggestion:*** `PROPOSE FIX` — Record `ddl_lsn pg_lsn NOT NULL DEFAULT '0/0'::pg_lsn` in `runtime.schema_type_epoch`, gate `standby_pool` `local_epoch` advancement on `pg_catalog.pg_last_wal_replay_lsn() >= target_ddl_lsn`, and specify `pgaaf_strata::execute_with_type_cache_retry` clearing caches before retrying once on `0A000` (`cached plan must not change result type`) or client-side OID/enum decode mismatch.

### [B-R2-3] [`egm-design`, `egm-zoom-out`, `egm-comprehension`, `egm-implementation-readiness`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 223–224, 309, 374 (§7.4, §10, §13.1.2 #9)
* **Discrepancy Description:** Executing `CREATE DOMAIN`/`ALTER DOMAIN` in Tx 1 (`01_types.sql`) breaks Tx 2 atomicity with `runtime.contract_type_facets`; offline `ALTER DOMAIN ... NOT VALID` diffing is speculative and `VALIDATE CONSTRAINT` is database-wide.
* ***AI Suggestion:*** `PROPOSE FIX` — Restrict `01_types.sql` (Tx 1) strictly to `CREATE SCHEMA IF NOT EXISTS`, `CREATE TYPE ... AS ENUM`, and `ALTER TYPE ... ADD VALUE IF NOT EXISTS`. Move `CREATE DOMAIN` to `02_tables_rls.sql` (Tx 2), drop speculative `ALTER DOMAIN` diffing, explain why fresh-DB `bundle_core_sql()` does not trigger `55P04`, and specify `pub pre_commit_tx: bool` on `GeneratedSqlUnit`/`ManifestSqlUnit`.

### [B-R2-4] [`egm-design`, `egm-implementation-readiness`, `egm-comprehension`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 176, 300–301, 396 (§7.1, §9, §13.1.3 #14)
* **Discrepancy Description:** Depth-8 JSONB cap was Rust-only (violating `A1`), `octet_length(VALUE::text)` risks whitespace expansion mismatch vs Rust, and `P0013` maps to HTTP `429` in `runtime.error_catalog` (not HTTP `400`).
* ***AI Suggestion:*** `PROPOSE FIX` — Pin `runtime.no_null_jsonb_object` to `pg_catalog.pg_column_size(VALUE) <= 65536 AND NOT pg_catalog.jsonb_path_exists(VALUE, '$.**{9}')` (live-verified on PG 19.0) and align `P0013` (`RATE_OR_BUDGET_EXCEEDED`) to HTTP `429`.

### [B-R2-5] [`egm-implementation-readiness`, `egm-codebase-details`, `egm-design`, `egm-comprehension`, `egm-zoom-out`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 236, 240, 360–362, 390–392 (§7.5, §7.6, §13.1.2 #6, §13.1.3 #13)
* **Discrepancy Description:** Wave 2 `runtime.contract_type_facets` referenced Wave 3 domains; `runtime.schema_type_epoch` and `runtime.contract_type_facets` lacked explicit `CREATE POLICY` rules under `FORCE RLS`; manual kernel enum seeding was a brittle workaround.
* ***AI Suggestion:*** `PROPOSE FIX` — Move `CREATE DOMAIN runtime.{sha256_bytes,no_null_jsonb_object,no_null_ident_array}` into Wave 2 Item 6, define explicit `FORCE RLS` policies on both `runtime.schema_type_epoch` and `runtime.contract_type_facets`, and apply `active_enum_labels` intersection in `discover_surface()` only when a `contract_type_facets` row exists (no manual kernel enum seeding).

### [B-R2-6] [`egm-implementation-readiness`, `egm-codebase-details`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 181, 390–396, 445 (§7.1, §13.1.3 #13–#14)
* **Discrepancy Description:** Wave 3 migrated `surface_visibility` without updating `discover_surface()`'s `p_surface = ANY(v.surface_visibility)` predicate (`text = runtime.surface_kind` error); `runtime.subscription_tier` omitted `'starter'` used in `tier1_axioms.rs:345`.
* ***AI Suggestion:*** `PROPOSE FIX` — Update `discover_surface()`'s `surface_visibility` predicate in Wave 3 Item 13 (`p_surface = 'all' OR p_surface::runtime.surface_kind = ANY(v.surface_visibility)`), add `'starter'` to `runtime.subscription_tier` (`starter`, `free`, `pro`, `enterprise`), and add `crates/conformance/Cargo.toml`, `crates/bin/dba-ops/Cargo.toml`, and `crates/forma/src/codegen_sql/helpers.rs` to Wave 3.

### [B-R2-7] [`egm-codebase-details`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 398–414, 446 (Wave 4 items 15–18)
* **Discrepancy Description:** Wave 4 omitted `crates/bin/gateway/src/registry.rs`, `crates/conformance/tests/static_dag_and_purity.rs`, and `crates/bin/dba-ops/src/main.rs` (`atelier.list_revisions`), breaking Wave 4 compilation.
* ***AI Suggestion:*** `PROPOSE FIX` — Add all three files to Wave 4's explicit allowlist.

### [B-R2-8] [`egm-implementation-readiness`, `egm-codebase-details`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 366, 374, 402, 446 (§7.3, §13.1.2 #7 & #9, §13.1.4 #15)
* **Discrepancy Description:** `SidecarDef` lacked `table_name: Option<String>` for custom optional `VerticalExtension` table names, and `CommandDef` / `commands.rs` lacked upsert and `DELETE`-to-clear semantics for optional extension tables.
* ***AI Suggestion:*** `PROPOSE FIX` — Add `table_name: Option<String>` to `SidecarDef`, `set_extension: Option<ExtensionMutationDef>` to `CommandDef`, explicit `INSERT ... ON CONFLICT DO UPDATE` / `DELETE` emission in `commands.rs`, `Option<T>` projection on `<Entity>Slice` in `codegen_rust.rs`, and explicit `GRANT` roles (`pgaaf_kernel_exec`, `pgaaf_gateway_role`, `pgaaf_direct_operator`).

### [B-R2-9] [`egm-implementation-readiness`, `egm-design`, `egm-comprehension`, `egm-codebase-details`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 78, 189–208, 422–424 (§2, §7.2, §13.1.5 #20)
* **Discrepancy Description:** `Commit` flow omitted 7-day UTC `bucket_day` probe (`0508` §4.5), omitted `ledger_seq` for `aggregate_head = false` / `insert_temporal`, omitted exact `detail` JSON keys, and misnamed the six `CommandKind` variants.
* ***AI Suggestion:*** `PROPOSE FIX` — Enumerate the exact six `CommandKind` variants (`CreateWorkItem`, `AssignWorkItem`, `ReserveSlot`, `CreateEntity`, `UpdateEntity`, `InsertTemporal`), include the 7-day `bucket_day` probe before `INSERT ... ON CONFLICT DO SELECT`, set `ledger_seq = 0` for `aggregate_head = false` / `insert_temporal`, and pin deterministic pre-mutation `detail = jsonb_build_object('receipt_digest', v_receipt_digest, 'entity', '<entity_name>')`.

---

### [M-R2-1] [`egm-implementation-readiness`, `egm-design`, `egm-codebase-details`] - Severity: 🟡 Major
* **Affected Scope:** Lines 222, 228–234, 241–242, 338–436
* **Discrepancy Description:** Remaining Zero-Decision and allowlist gaps: `DomainDef` Wave 2 backward compatibility + `trim: bool` + inclusive `int_range = [min, max]` + `enum = "schema.name"` + banning unescaped `.` in `ascii_pattern`; `DomainValidationError` + microsecond-truncated `PgTstzRange::new` + `DecisionContext.request_sha256`; `v_contract_realization` 1-row-per-`proc_oid` grain via correlated `bool_and`; `TypeCatalog::defs_for_operations` + `coerce_arg` formats; `CausalReadRouter::new` caller files + `crates/strata/Cargo.toml` + `mcp/src/tests.rs` + `tui/src/lib.rs` + `bin/cli/src/contract.rs`; `Kind::Domain` unwrapping in `PgWire<T>::accepts`.
* ***AI Suggestion:*** `PROPOSE FIX` — Specify every item cleanly in §7 and §13.

### [M-R2-2] [`egm-comprehension`, `egm-zoom-out`, `egm-style`, `egm-structural`] - Severity: 🟡 Major
* **Affected Scope:** FullFile (`§§1–13`)
* **Discrepancy Description:** Inline DDL/subqueries in §7.6 prose exceeded 25 words; §7/§9 contained verbatim Cargo/SQL weeds; `"cleanly"` and filler adverbs appeared; 16 sentences exceeded 25 words; missing inline glosses (`SidecarConvergence`, `DomainRegistry`, `Decide`/`Commit`, `shadow-type swap`, `dba-ops`, `seam_vector`, `$1` target schema, `INNER JOIN`/`NOT EXISTS` filter note); inconsistent `* ` vs `- ` bullets; `--` slugs on `Wave N —` headings; Wave 2/4 test files listed only in Wave 5.
* ***AI Suggestion:*** `PROPOSE FIX` — Extract fenced SQL blocks in §7.6, lift code weeds to §13, add inline glosses, standardize on `- ` bullets and `Wave N:` headings (updating TOC), split `> 25`-word sentences, remove `"cleanly"` and passive phrasing, and align test files with their exact wave checkpoints.
