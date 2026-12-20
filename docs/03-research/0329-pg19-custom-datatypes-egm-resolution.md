---
type: research
title: PostgreSQL 19 custom datatypes EGM review resolution decisions
description: Locked q1 through q6 decisions resolving all 8 Blocker clusters from the 8-lens EGM review of concepts_brief.md in the cdt worktree.
tags: [research, postgresql, pg19, custom-datatypes, egm, grill, decisions]
timestamp: 2026-12-18
provenance: mixed
status: draft
related: [docs/0301, docs/0326, docs/0328, docs/0398, docs/0502]
---

# PostgreSQL 19 custom datatypes EGM review resolution decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked decisions](#4-locked-decisions)
  - [4.1. B-01: runtime.command_receipt_v1 and 42P13 upgrades (q1)](#41-b-01-runtimecommand_receipt_v1-and-42p13-upgrades-q1)
  - [4.2. B-04: FormaTypeRef scope and TypeCatalog single source of truth (q2)](#42-b-04-formatyperef-scope-and-typecatalog-single-source-of-truth-q2)
  - [4.3. B-02: VerticalExtension unification and linter.rs LEFT JOIN rule (q3)](#43-b-02-verticalextension-unification-and-linterrs-left-join-rule-q3)
  - [4.4. B-03: dba-ops advisory lock, bundle_core_sql(), and pg_enum gating (q4)](#44-b-03-dba-ops-advisory-lock-bundle_core_sql-and-pg_enum-gating-q4)
  - [4.5. B-05 and B-08: Pool cache invalidation and dynamic Atelier codecs (q5)](#45-b-05-and-b-08-pool-cache-invalidation-and-dynamic-atelier-codecs-q5)
  - [4.6. B-06 and B-07: sha256_bytes completeness and no_null_jsonb_object bounds (q6)](#46-b-06-and-b-07-sha256_bytes-completeness-and-no_null_jsonb_object-bounds-q6)
- [5. Routine choices](#5-routine-choices)
- [6. Verified facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open threads](#9-open-threads)

</details>

---

## 1. Summary

This record locks all six durable resolution decisions (`q1` through `q6`) from the interactive `/grill-with-ui` session following the 8-lens EGM review of `build/egm_artefacts/concepts_brief.md` (`build/egm_artefacts/consolidated_review_report.md`). Every Blocker cluster (`B-01` through `B-08`) is resolved and folded back into `concepts_brief.md` before formal `/egm-draft` design authoring.

## 2. Terms

- **Contract-Seam Composite:** An immutable versioned PG 19 composite type used only at SQL routine and wire seams, never as a stored table column. Avoid: `stored struct column`.
- **VerticalExtension:** The existing `FormaIR` `SidecarConvergence::VerticalExtension` permanent 1:1 `NOT NULL` table in a domain schema that projects absence via `LEFT JOIN` to Rust `Option<T>`. Avoid: `nullable column`, `separate companion concept`.
- **Contract Realization View:** The read-only view joining `runtime.contract_metadata` to live `pg_catalog` tables so metadata-vs-catalog drift fails visibly. Avoid: `static manifest cache`.
- **PolicyEpochCoordinator:** The existing `pgaaf_strata` `LISTEN` coordinator handling `pgaaf_policy_epoch`, `pgaaf_domain_event`, and `pgaaf_outbox_ready` notifications. Avoid: `second LISTEN connection`.

## 3. Why

Eight fresh-context EGM reviewers (`egm-zoom-out`, `egm-inventive-catalyst`, `egm-comprehension`, `egm-design`, `egm-structural`, `egm-style`, `egm-implementation-readiness`, and `egm-codebase-details`) uncovered 8 concrete Blocker clusters against on-disk code in `cdt/`. Resolving `q1` through `q6` locks exact migration, pool-invalidation, linter, and wire contracts before formal drafting.

## 4. Locked decisions

### 4.1. B-01: runtime.command_receipt_v1 and 42P13 upgrades (q1)

**Decision:** **Option A — Keep immutable `runtime.command_receipt_v1` `(public_id uuid, ledger_seq bigint, replayed boolean, detail runtime.no_null_jsonb_object)` plus `attempt_id uuid NOT NULL` on flat `runtime.command_idempotency`, using dual-published `_v1`/`_v2` routines only if a breaking envelope bump ever happens.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Immutable `command_receipt_v1` + flat `attempt_id` + dual `_v1`/`_v2` on bump** | good | good | mixed | good |
| B: Reopen `q6`, flat `attempt_id` + `RETURNS runtime.no_null_jsonb_object` | mixed | mixed | good | good |
| C: `command_receipt_v1` with `DROP`+`CREATE` maintenance windows | poor | good | poor | good |

- **Why A won (and weakest axis):** Option A (`71%` confidence) preserves `plpgsql_check` verification on all four core envelope fields while placing extensible per-command fields inside `detail`. Its weakest axis is `risk`: a future breaking envelope change requires an expand/contract dual-function migration to avoid `42P13` and `proc_oid` churn.
- **Why B lost:** Returning `runtime.no_null_jsonb_object` forfeits static `plpgsql_check` verification on envelope fields.
- **Why C lost:** Requiring `DROP`+`CREATE` maintenance windows breaks zero-downtime rolling gateway upgrades.

### 4.2. B-04: FormaTypeRef scope and TypeCatalog single source of truth (q2)

**Decision:** **Option A — Minimal app constraint algebra (`min_len`, `max_len`, `ascii_pattern`, `int_range`, plus `[enums]`), keeping kernel domains in `02_runtime_schema.sql`, plus pre-compiled JSON facets in `runtime.contract_metadata` parity-checked against `pg_constraint` by the Contract Realization View.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: 4-op app `FormaTypeRef` + parity-checked `contract_metadata` facets** | good | good | mixed | good |
| B: Pure `pg_catalog` discovery only (omit domain `CHECK` facets) | mixed | good | good | good |
| C: Full 10-operator AST covering both kernel and app domains | mixed | mixed | poor | mixed |

- **Why A won (and weakest axis):** Option A (`78%` confidence) cuts six YAGNI kernel operators out of `FormaTypeRef` and pins cross-engine `ascii_pattern` and scalar `char_length` semantics. It also keeps `discover_surface()` as the single `A5` catalog seam. Its weakest axis is `risk`: pre-compiled facets require a `pg_get_constraintdef()` hash check in the Contract Realization View to fail closed on out-of-band `ALTER DOMAIN`.
- **Why B lost:** Omitting domain facets strips `minLength`, `maxLength`, and `pattern` metadata from Core MCP and OpenAPI schemas.
- **Why C lost:** Building a 10-operator DSL for 4 app domains duplicates kernel SQL unnecessarily.

### 4.3. B-02: VerticalExtension unification and linter.rs LEFT JOIN rule (q3)

**Decision:** **Option A — Unify Optional Companion Tables with `SidecarConvergence::VerticalExtension`, exempt declared vertical extensions in `linter.rs` (keeping `migration_staging` forbidden), and add a Tier 1 `FORCE RLS` parity falsifier.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Unify with `VerticalExtension` + `linter.rs` exemption + RLS parity CI** | good | good | good | good |
| B: Separate Optional Companion Table concept alongside `VerticalExtension` | mixed | mixed | mixed | good |
| C: Keep unconditional `LEFT JOIN` ban + second round-trip `SELECT` | mixed | good | good | mixed |

- **Why A won:** Best on every axis (`89%` confidence). Reusing `SidecarConvergence::VerticalExtension` avoids a parallel 1:1 table abstraction, unblocks `linter.rs` only for declared permanent extensions, keeps `migration_staging` `LEFT JOIN` forbidden (`0502` §4.1), and prevents silent RLS-drift fail-open.
- **Why B lost:** Introducing a parallel 1:1 concept duplicates `FormaIR` DDL and RLS generation.
- **Why C lost:** Requiring a second round-trip query adds unnecessary latency to every optional projection.

### 4.4. B-03: dba-ops advisory lock, bundle_core_sql(), and pg_enum gating (q4)

**Decision:** **Option A — Switch `dba-ops` to session-scoped `pg_advisory_lock`/`pg_advisory_unlock`, separate `01_types.sql` from `bundle_core_sql()` execution, intersect `discover_surface()` `pg_enum` output with committed `contract_metadata` active labels, and retain `q7` shadow-swap for enum removals.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Session advisory lock + `01_types.sql` split + active-label intersection** | good | good | good | good |
| B: Keep `pg_advisory_xact_lock` and accept lock gap and orphan labels | good | poor | poor | good |
| C: Reopen `q7` and replace PG enums with `CHECK`-constrained text domains | good | mixed | good | mixed |

- **Why A won:** Best on every axis (`88%` confidence). Session-scoped locking closes the two-transaction migration race, splitting `01_types.sql` prevents `55P04` in `tier1_axioms.rs`, and intersecting `pg_enum` with committed active labels prevents orphan-label leakage on Tx 2 rollback.
- **Why B lost:** Releasing `pg_advisory_xact_lock` between Tx 1 and Tx 2 allows concurrent migrations to interleave.
- **Why C lost:** Replacing enums with text domains forfeits 4-byte OID storage and native `pg_enum` discovery.

### 4.5. B-05 and B-08: Pool cache invalidation and dynamic Atelier codecs (q5)

**Decision:** **Option A — Store durable `schema_type_epoch`, reuse `PolicyEpochCoordinator` `LISTEN`, clear OID and `StatementCache` lazily across `primary_pool` and `standby_pool`, add one `0A000` retry, and defer dynamic `Atelier` binary codecs.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Durable epoch + `PolicyEpochCoordinator` + lazy recycle clear + defer dynamic codec** | good | good | mixed | good |
| B: Build unified `Kind`-driven wire engine + dynamic `DomainModule` now | good | good | poor | mixed |
| C: Swap entire pools on every `NOTIFY` without durable epoch or `0A000` retry | mixed | mixed | poor | poor |

- **Why A won (and weakest axis):** Option A (`82%` confidence) reuses `PolicyEpochCoordinator` and covers `primary_pool` and `standby_pool` without reconnect storms. It heals transient `0A000` races and avoids dead dynamic-codec code before `DomainRegistry` routes dynamic schemas. Its weakest axis is `risk`: standby WAL replay lag creates a brief window where standby catalog trails primary DDL, mitigated by `(timeline_id, lsn)` and one pre-execution `0A000` retry.
- **Why B lost:** Building dynamic `DomainRegistry` routing in the same wave expands scope and regression risk.
- **Why C lost:** Pool-wide disconnect storms on ephemeral `NOTIFY` risk dropped signals and thundering herds.

### 4.6. B-06 and B-07: sha256_bytes completeness and no_null_jsonb_object bounds (q6)

**Decision:** **Option A — Update all `sha256_bytes` call sites (including `seam_partman`), use built-in `encode`/`decode`, enforce a `64 KiB`/depth-8 cap + PG 19.0 benchmark + `skip_serializing_if`, and lock greenfield/`NOT VALID` `*_fact` cutover.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Full `sha256_bytes` cutover + built-in `encode`/`decode` + `64 KiB`/depth-8 cap** | mixed | good | good | good |
| B: Keep kernel hex wrappers and leave `seam_partman` as `text` | good | mixed | mixed | good |
| C: Drop recursive `jsonb_path_exists` (top-level `IS JSON OBJECT` only) | good | poor | good | good |

- **Why A won (and weakest axis):** Option A (`84%` confidence) closes every `sha256_bytes` call site including `seam_partman`, satisfies Gate 3 minimality by using built-in `pg_catalog.encode`/`decode`, and bounds `no_null_jsonb_object` CPU cost. Its weakest axis is `ux`: ad-hoc `psql` queries wrap bytea digests in `encode(col, 'hex')`.
- **Why B lost:** Kernel hex wrappers fail Gate 3 minimality and leave `seam_partman` inconsistent.
- **Why C lost:** Dropping recursive `jsonb_path_exists` allows nested `{"a": null}` values to violate `A3`.

## 5. Routine choices

- **Canonical `PgTstzRange` half-open `[)` bounds (`M-05`):** Pin `runtime.bounded_tstzrange` to `NOT pg_catalog.isempty(VALUE) AND NOT pg_catalog.lower_inf(VALUE) AND NOT pg_catalog.upper_inf(VALUE) AND pg_catalog.lower_inc(VALUE) AND NOT pg_catalog.upper_inc(VALUE)` so JSON `{"start","end"}` is lossless.
- **Complete stored-composite falsifier (`M-06`):** Query all non-system schemas (including `atelier` and `b3zl`) for `typtype = 'c'`, domain-over-composite, and composite arrays.
- **`deny.toml` and Cargo deps (`M-09`):** Add `postgres-types` to the `deny.toml` ban list outside `pgaaf-strata` and `pgaaf-conformance`, and declare `postgres-types` and `bytes` directly in `crates/strata/Cargo.toml`.

## 6. Verified facts

- `egm-codebase-details` verified on disk: `crates/forma/src/linter.rs:377–390` forbids all `LEFT JOIN`s, `crates/forma/Cargo.toml:16` already includes `sqlparser = "0.53"`, `dba-ops/src/main.rs:515` uses `pg_advisory_xact_lock`, `'attempt_id'` appears in 4 of 6 `CommandKind` templates, and `DomainRegistry` (`gateway/src/registry.rs:88–94`) serves only 3 static compiled modules.

## 7. Risks

- **Session advisory lock leak on crash (`q4`):** PostgreSQL automatically releases session advisory locks when the `dba-ops` session disconnects, and `dba-ops` must still call `pg_advisory_unlock` in an explicit cleanup block.
- **Standby DDL replay race (`q5`):** Standby connections may briefly observe stale catalog state after primary DDL. Mitigation: `(timeline_id, lsn)` causal routing plus one bounded pre-execution `0A000` retry.

## 8. Deferred

- **Dynamic `Atelier` binary wire codec (`q5`):** Deferred until dynamic `DomainRegistry` routing ships for runtime-deployed `Atelier` apps.

## 9. Open threads

None. All 8 Blocker clusters from the 8-lens EGM review are resolved and reflected in `build/egm_artefacts/concepts_brief.md`.
