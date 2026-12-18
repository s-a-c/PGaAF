# Stage 5 — Initial Zoom Out Review Report

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/cdt/build/egm_artefacts/concepts_brief.md`
Reviewers: `egm-zoom-out`, `egm-inventive-catalyst`

---

## Part A: `egm-zoom-out` (Simplicity & YAGNI)

1. **[Blocker] Contradictory Dual Source of Truth for `TypeCatalog` + Over-Engineered 10-Operator `FormaTypeRef` Constraint Algebra** (`Overview` L10, `M2` L26, `TRIZ` L41, `Goals` L48/51, `Wave 2` L76):
   - Claiming `FormaTypeRef` compiles into `$defs` JSON Schema while `discover_surface()` also emits `$defs` from `pg_catalog` violates `A5` and cannot cover `runtime` or dynamic `Atelier` apps.
   - Half of the 10 AST operators (`octet_len`, `no_null_elements`, `no_null_jsonb_object`, `bounded_tstzrange`) belong strictly to hand-authored `runtime.*` kernel SQL; only 4 app text domains remain once `atelier.sha256_hex` moves to `runtime.sha256_bytes`.
2. **[Major] Triple-Redundant Pool Cache Invalidation (`B2`)** (L19, L40, L79):
   - Stacking `clear_type_cache()`, `statement_cache.clear()`, and pool rotation is redundant; swapping the pool already yields fresh caches, and `PolicyEpochCoordinator` already owns `LISTEN`.
3. **[Major] Reinventing Existing `SidecarConvergence::VerticalExtension` (`M6`)** (L30, L49, L78):
   - `crates/forma/src/ir.rs:119-138` already defines `SidecarConvergence::VerticalExtension` and `0502` §4.1 already establishes permanent 1:1 vertical extension tables.
4. **[Major] Premature Optimization: Parallel Dynamic Binary Codec for `Atelier` (`M4`)** (L28, L79):
   - Dual static + dynamic binary codecs in `crates/strata` add maintenance weight with no proven bottleneck; dynamic `Atelier` calls can use text/JSON binding until measured.
5. **[Major] Altitude Drops, Unmotivated `PgEnumLabel`, and Unbounded Payload Size Cap** (L18-31, L42, L75-79):
   - Keep the brief at architecture altitude, justify or drop `PgEnumLabel`, and address `serde_json` `Option<T>` `null` friction before adding an unspecified payload size cap.
6. **[Major] Unnecessary Kernel SQL Helpers Reinventing `encode()`/`decode()` (`M5`)** (L29, L77):
   - `runtime.sha256_to_hex()` and `runtime.sha256_from_hex()` wrap built-in `pg_catalog.encode`/`decode` and fail `0502` Gate 3 minimality.
7. **[Nit] Dangling Review Process Metadata (`M8`, missing `M9`/Nits)** (L14, L25-31, L73).

---

## Part B: `egm-inventive-catalyst` (TRIZ Contradictions)

1. **[Major] `M2` vs `M3` `pg_get_constraintdef()` Contradiction:** `pg_catalog.pg_constraint` only exposes raw SQL strings, contradicting `M2`'s refusal to parse SQL for JSON Schema. **Transform (Preliminary Action):** Pre-compile `FormaTypeRef` domain facets into `runtime.contract_metadata` (keyed by `pg_type.oid` and parity-checked by the Contract Realization View against live `pg_constraint`), joined with live `pg_type`/`pg_enum` in `discover_surface()`.
2. **[Major] `M1` Orphan `pg_enum` Label Leak on Tx 2 Rollback:** Gating `discover_surface()` on `contract_metadata` revisions does not hide a newly committed `pg_enum` label on an existing enum type. **Transform (Beforehand Cushioning):** Intersect `discover_surface()`'s `pg_enum` projection against committed active labels in `contract_metadata` and run pre-flight `plpgsql_check` before committing `01_types.sql`.
3. **[Major] `M4`/`B3` Dual Static + Dynamic Codec Duplication:** **Transform (Inversion + Intermediary):** Use one single `pg_type` `Kind`-driven wire engine in `crates/strata` for all enums/domains, adapting to static Rust ADTs via `TryFrom` in `core_axioms` and to dynamic values for runtime `Atelier` apps; reserve bespoke composite codecs strictly for fixed kernel contracts (`runtime.command_receipt_v1`).
4. **[Nit] `B2` Async `schema_type_epoch` Race Window:** **Transform (Blessing in Disguise):** Treat `SQLSTATE 0A000` / OID mismatch in `crates/strata` as a self-healing trigger (flush connection caches + one bounded pre-execution retry) while piggybacking `schema_type_epoch` onto the existing `S-1002` `PolicyEpochCoordinator` `LISTEN` channel.
