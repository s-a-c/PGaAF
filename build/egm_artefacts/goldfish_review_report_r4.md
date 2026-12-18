Status: resolved

# Goldfish Annotated Review Report — Round 4

**Target:** `docs/05-architecture/0526-pg19-custom-datatypes-architecture-design.md` (`Lines 1-512`; `FeatureRange: 1-374`, `DetailedRange: 375-512`)
**Reviewers Completed (7/7):** `egm-zoom-out`, `egm-comprehension`, `egm-design`, `egm-structural`, `egm-implementation-readiness`, `egm-codebase-details`, `egm-style`
**Round 4 Cleanliness (pre-fix):** NOT CLEAN (`7` deduplicated Blocker clusters, `10` deduplicated Major clusters; `egm-structural` passed 0/0, `egm-zoom-out`/`egm-comprehension`/`egm-style` reported 0 Blockers). **Churn detected** on 2 scopes; both permanently settled below.
**Auto-Accept Summary:** `24` `PROPOSE FIX` applied, `2` churn items **SETTLED** permanently, `0` `ESCALATE`.

---

## Settled Churn Decisions

### [CHURN-1] `OptionalExtensionDef` vs `SidecarConvergence::VerticalExtension` (`egm-design` #1, `egm-zoom-out` #1)
* **History:** R2/R3 reviewers flagged overloading `SidecarDef` (`optional: bool`) as brittle -> R3 introduced `EntityDef.extensions: Vec<OptionalExtensionDef>`. R4 flagged contradiction with `0329 §4.3`.
* **Settled Resolution:** Keep `EntityDef.extensions: Vec<OptionalExtensionDef>` (typed with `type_ref: FormaTypeRef`, not raw `pg_type`), explicitly document in §5, §7.3, and §8.7 that `0526` refines `0329 §4.3` (`q3`) and `0329 §4.4` (`bundle_core_sql()`) while leaving existing mandatory `SidecarDef` (`desk.work_item.priority`) unchanged, reuse `runtime.ensure_tenant_instance_rls()`, and state exact `sidecars.rs` `FormaTypeRef` update in Wave 2 item 9.

### [CHURN-2] `runtime.no_null_jsonb_object` Byte-Size & Depth Parity (`egm-design` #2)
* **History:** R2 switched `octet_length(VALUE::text)` -> `pg_column_size(VALUE)`; R3 switched back to `octet_length(VALUE::text)` for TOAST determinism; R4 flagged `jsonb::text` spacing overhead.
* **Settled Resolution:** Keep deterministic `pg_catalog.octet_length(VALUE::text) <= 65536` and `NOT pg_catalog.jsonb_path_exists(VALUE, '$.**{9}')` in PG 19 (documenting 0-indexed root `level 0`, max nesting depth `8`, PG `SQLSTATE 23514` on direct SQL bypass vs gateway `SQLSTATE P0013` / HTTP `429`). Enforce compact `<= 49152` (`48 KiB`, 25% spacing headroom), 0-indexed depth `<= 8`, top-level object (`NonObjectJson`), and zero nested `null` (`NullJsonValue`) in `pgaaf_core_axioms::validate_jsonb_payload`.

---

## Prioritized Findings & AI Suggestions (All Applied)

### [B-R4-1] [`egm-codebase-details`] - Severity: 🔴 Blocker
* **Affected Scope:** Wave 5 items 22–23 (`crates/bin/cli/src/main.rs:1141-1161`)
* ***AI Suggestion:*** `PROPOSE FIX` — Add `crates/bin/cli/src/main.rs` to Wave 5 item 22 to update `DiscoveryEnvelope`/`DiscoveredOperation` struct literals.

### [B-R4-2] [`egm-codebase-details`] - Severity: 🔴 Blocker
* **Affected Scope:** Wave 3 items 13–14 (`crates/bin/gateway/src/backend.rs:202,220,482,495`)
* ***AI Suggestion:*** `PROPOSE FIX` — Cast `required_roles::text[]` (or decode via `PgDomainWire`) in `verify_contract_roles` and `subscribe_events` in Wave 3 item 14.

### [B-R4-3] [`egm-codebase-details`] - Severity: 🔴 Blocker
* **Affected Scope:** Wave 4 items 15 & 17 (`crates/bin/dba-ops/src/main.rs:430-438`)
* ***AI Suggestion:*** `PROPOSE FIX` — Cast `rw.channel::text = $2` (or bind `PgEnumWire`) in `cmd_migrate_apply_atelier` (`atelier.list_releases()`) in Wave 4 item 17.

### [B-R4-4] [`egm-implementation-readiness`, `egm-codebase-details`] - Severity: 🔴 Blocker
* **Affected Scope:** Wave 2 items 7, 9; Wave 4 items 15, 17 (§7.3, §13.1)
* ***AI Suggestion:*** `PROPOSE FIX` — Specify full TOML/command schemas for `[[entities.<e>.extensions]]`, `[commands.<c>.extension_mutation]`, `desk.work_priority` (`int_range = [0, 4]`), `desk.assignee_name`, `b3zl.owner_name`, `unassign_work_item`, `clear_bead_owner`, `register_revision` cross-entity `id` lookup (`P0002`), `update_project_status` dropping `latest_ir_sha256`, `create_bead`/`transition_bead` extension exclusion, and `#[serde(skip_serializing_if = "Option::is_none")]` preserving `tui` `WorkItemRow`.

### [B-R4-5] [`egm-implementation-readiness`] - Severity: 🔴 Blocker
* **Affected Scope:** Wave 2 items 8 & 10 (`crates/forma/src/linter.rs`, `package.rs`)
* ***AI Suggestion:*** `PROPOSE FIX` — Specify `lint_single_statement_with_extensions(context, sql, allowed_ext_tables: &BTreeSet<String>)`, pass empty set in `lint_sql`/`forma lint-sql`, and wire `FormaPackage::compile_ir` in `package.rs` + structured-domain check linting.

### [B-R4-6] [`egm-implementation-readiness`, `egm-design`] - Severity: 🔴 Blocker
* **Affected Scope:** Wave 5 item 21 (§7.5, §10, §13.1.5)
* ***AI Suggestion:*** `PROPOSE FIX` — Specify `SchemaTypeEpochHandle` (with `ddl_timeline_id` for `A6` Causal Token parity), `CausalReadRouter::new(..., epoch_handle)` initialized before `PolicyEpochCoordinator::start` in `gateway/src/lib.rs`, custom `PoolManager` wrapper preserving `clear_type_cache()` + `statement_cache.clear()`, `execute_with_type_cache_retry(pool, RetrySafety, f)` with exact `0A000` match + `replayed = true` note on post-commit decode retry, and post-Tx-2 crash recovery (`dba-ops epoch-sync`) in §10.

### [M-R4-1] [`egm-design`, `egm-zoom-out`, `egm-implementation-readiness`, `egm-codebase-details`] - Severity: 🟡 Major
* **Affected Scope:** Waves 1–5 (§7.1–§7.6, §9, §10, §13.1)
* ***AI Suggestion:*** `PROPOSE FIX` — Fix `v_contract_realization` true array unwrapping (`typlen = -1 AND typelem <> 0 AND typcategory = 'A'` + `typbasetype`) and fail-closed missing app facet rows; add Wave 4 `crates/forma/src/ir.rs` deletion of Wave 2 legacy `pg_type`/`check` shim; add `default-features = false` on `time` in `core-axioms`; pin `postgres-types`/`bytes`/`deadpool` versions in `strata`; conditional `regex`/`OnceLock` emission + serde attributes in `codegen_rust.rs`; delete superseded `forma/dist/<old_sha256>/` dirs; explicit `GRANT`s on new kernel tables; camelCase `facets_json` keys and `pronargs - pronargdefaults` `required`; preserve `register_revision` top-level JSON keys in `gateway/src/registry.rs`; exit code `64` in `cli/src/contract.rs`; wide 64 KiB node-count + depth-8 benchmark (200 inserts on `pg_temp`) + `NOT VALID` legacy replay risk in §10; add `"postgres-types"` to `wave1_surfaces.rs`.

### [M-R4-2] [`egm-comprehension`, `egm-style`, `egm-structural`] - Severity: 🟡 Major
* **Affected Scope:** FullFile (`§§1–13`)
* ***AI Suggestion:*** `PROPOSE FIX` — Define the four PG roles, `runtime.contract_metadata`, `B3ZL_IR_SHA256`, `seam_vector` compliance, `01_domains.sql` rename, and `0514` local PG 19 harness inline; move §7.6 digest SQL into fenced block and `TypeCatalog` methods into bullets; fix ambiguous `"It"` pronouns, `"enables ENABLE"`, `"overrideable"`, Mermaid `"Zero Internal Deps"`, §7.2 blank line, Title Case §8 headings + TOC, and `> 25`-word sentences.
