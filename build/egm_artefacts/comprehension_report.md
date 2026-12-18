# Stage 6 — Comprehension Test Report

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/cdt/build/egm_artefacts/concepts_brief.md` (read alone with zero external context)
Reviewer: `egm-comprehension`

---

## What this proposes

This document proposes a unified PostgreSQL 19 and Rust custom-datatype architecture for PGaAF v3 that keeps physical tables flat using domains, enums, binary SHA-256 digests (`runtime.sha256_bytes`), bounded timestamp ranges (`runtime.bounded_tstzrange`), nested-null-free JSONB objects (`runtime.no_null_jsonb_object`), and 1:1 `NOT NULL` optional companion tables while banning stored composite columns in CI. Composite types are restricted to routine and wire seams via an immutable, versioned `runtime.command_receipt_v1` returned by 6 generated `Commit` PL/pgSQL templates, paired with pool-wide OID and statement cache invalidation on a `schema_type_epoch` signal. A single closed constraint algebra in `FormaTypeRef` will compile type definitions into PG 19 DDL (including an idempotent pre-commit `01_types.sql`), Rust ADTs (isolated from `postgres-types` via a `strata::PgWire<T>` adapter), and deduplicated `$defs` JSON Schema in `foundation::TypeCatalog` under a 4,000-token Core MCP cap. The rollout is staged into five vertical-slice PR waves covering core types/falsifiers, `Forma` codegen/migrations, `runtime` kernel remediation, app schema migrations (`desk`, `atelier`, `b3zl`), and receipt/cache/catalog cutover.

## How the existing system works, per this document

PGaAF v3 runs on server-only PostgreSQL 19.0 and a 19-crate Rust 2024 workspace governed by eight axioms (`A1`–`A8`) and `archify.config.json`, containing 7 schemas and 23 physical tables audited by Archify at `HEAD f275fdc`. Currently, only the `runtime` schema defines 4 hand-authored enums, `Forma` emits only 5 text domains, `codegen_rust.rs` maps all domains and `tstzrange` to `String`, 5 tables store SHA-256 digests in 4 incompatible formats (including a `char(64)` `btrim()` workaround in `crates/strata`), and 6 PL/pgSQL templates return untyped `jsonb` receipts containing an `'attempt_id'` sentinel. The system uses `tokio-postgres` and `deadpool-postgres`, runs DDL and dynamic `Atelier` deployments via `dba-ops`, exposes a `discover_surface()` mechanism feeding `foundation::TypeCatalog` for Core MCP, and enforces crate-level boundaries across `core_axioms`, `foundation`, `decisions/*`, `surfaces/*`, `crates/strata`, and `crates/forma`.

---

## Comprehension Findings

1. **[Blocker] Undefined Axioms (`A1`–`A8`) and `Rejection Gate 3`** (L8, L20, L42, L54, L63, L69): Cited as binding constraints without inline summary or link to `0502`.
2. **[Blocker] Unexplained Command-Commit & Idempotency Model** (L8, L18, L50, L67, L79): Assumes institutional knowledge of the 6 `Commit` templates, `'attempt_id'` sentinel, `runtime.command_idempotency`, rolling gateway upgrades, and PG 19 `error_on_null()`.
3. **[Blocker] Underspecified `schema_type_epoch` Signal and Payload Size Cap** (L19, L21, L40, L79): Neither `schema_type_epoch` storage/delivery nor the `no_null_jsonb_object` payload cap is defined.
4. **[Major] Unexpanded Product & Subsystem Names** (L1, L8, L10, L19, L26, L28, L48, L51, L76): `PGaAF`, `Forma`, `FormaIR`, `FormaTypeRef`, `Archify`, and `dba-ops` lack one-line definitions or links.
5. **[Major] Unexplained Workspace Crates & `Atelier Deployment Pull`** (L8, L20, L28, L35, L49, L75-79): Crate responsibilities and dynamic runtime `Atelier` deployment are never explained.
6. **[Major] Unexplained Two-Transaction Split (`01_types.sql` vs Tx 2) & Discovery Surfaces** (L10, L25, L27, L35, L43, L51, L66, L76, L79).
7. **[Major] Dangling `M8`, Omitted `M9`/Nits, and Unexplained "EGM Goldfish lenses"** (L14, L23-31, L73).
8. **[Major] Unexplained `migration_staging` Sidecars vs Optional Companion Tables** (L10, L30, L35, L49, L69, L78).
9. **[Major] Undefined "Tier 1" and "falsifier" Test Categories** (L21, L31, L53, L69, L75-77).
10. **[Nit] Bare `(q1)`–`(q8)` Shorthand** (L14, L18-31, L60-69, L73).
11. **[Nit] Unreconciled `< 2,500` vs `<= 4,000` Token Budget** (L27, L35, L51, L66).
12. **[Nit] Unexpanded `TRIZ`, Undefined `runtime.surface_kind[]`, Unlinked `GLOSSARY.md`** (L33-43, L49, L75, L77).
