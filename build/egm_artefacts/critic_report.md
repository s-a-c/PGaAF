# Stage 7 — Critic Review Report

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/cdt/build/egm_artefacts/concepts_brief.md` (`FeatureRange`: lines 1–79)
Reviewers: `egm-design`, `egm-structural`, `egm-style`

---

## Part A: `egm-design` (Hostile Design Critic)

1. **[Blocker] `schema_type_epoch` Operational Failure Modes (B2, L19/L40/L79):** Ephemeral `LISTEN/NOTIFY` drops notifications on reconnect, in-flight checked-out connections hit `0A000` with no reactive retry, simultaneous pool-wide disconnects cause thundering herds, and standby replication lag (`A6`) desynchronizes read pools from primary DDL. **Fix:** Durable epoch row + `NOTIFY` hint + per-connection recycle generation tags + single bounded `0A000` retry + standby LSN coordination.
2. **[Blocker] `runtime.command_receipt_v1` `42P13` Rolling-Upgrade Deadlock & Attribute Gap (B1, L18/L39-40/L50/L67/L79):** `CREATE OR REPLACE FUNCTION` rejects return-type changes (`_v1` -> `_v2`) with `SQLSTATE 42P13`. Dropping and recreating functions breaks in-flight older gateways, churns `runtime.contract_metadata.proc_oid` (and `contract_task_bindings` FKs), and fails with `2BP01` on `BEGIN ATOMIC` callers. Receipt attribute list is also unspecified. **Fix:** Lock exact attributes and specify expand/contract `_v1`/`_v2` dual-function versioning (or avoid shared composite return churn).
3. **[Blocker] `runtime.no_null_jsonb_object` CPU/DoS & Append-Only Migration Hazard (B4, L21/L77):** Recursive `jsonb_path_exists(VALUE, '$.** ? (@ == null)')` has no concrete byte/depth cap (`octet_length` does not apply to `jsonb`; `pg_column_size` measures compressed size), no PG 19.0 latency benchmark, and no upgrade path for `A3` immutable `*_fact` tables if existing rows contain nested nulls.
4. **[Major] `feature-spec-standard.md` Violations (L12-79):** Bare `Rejected by author (qN)` lacks links to `0326` sections, and no dedicated `Risks, Limits & Mitigations` section exists.
5. **[Major] `01_types.sql` Orphan Enum Label Leak & Omitted Enum Removal Lock Analysis (L25/L43/L76):** Committed `pg_enum` labels leak into `discover_surface()` on Tx 2 rollback and crash static Rust `enum` decoders; `0326` `q7` shadow-type swap lock duration is omitted.
6. **[Major] `FormaTypeRef` Cross-Engine `regex` & `min_len`/`max_len` Semantic Divergence (L26/L41/L76):** PG POSIX ARE vs Rust `regex` Thompson NFA vs JSON Schema ECMA-262 regex and scalar-vs-byte-vs-UTF-16 lengths break `A1` parity unless constrained to a validated common subset.
7. **[Major] Lossy `PgTstzRange` JSON Wire Format & Underspecified `PgWire<T>` Trait Seam (L20/L28/L75):** `{"start","end"}` drops bound inclusivity unless `runtime.bounded_tstzrange` enforces canonical `[)` half-open bounds; exact driver-free traits in `core_axioms` are unnamed.
8. **[Major] Optional Companion Table `LEFT JOIN` 3VL Leakage & Silent RLS-Drift Fail-Open (L10/L30/L49/L78):** `LEFT JOIN` reintroduces SQL `NULL`s and silently turns RLS policy drift into `Option::None` unless parent-identical RLS policies are enforced and verified by CI.
9. **[Major] Dropped `seam_partman` Table, `schema_migrations` Bootstrap Upgrade, and Core MCP Overflow Policy (L27/L35/L49/L51/L77-79).**
10. **[Nit] Inconsistent Finding Tally (`M8`, missing `M9`/Nits) & Process Scaffolding.**
11. **[Nit] Missing Inline Lists for 5 SHA-256 Tables, 6 Templates, and `bounded_tstzrange` Predicate.**

---

## Part B: `egm-structural` (Structural Validator)

1. **[Major] Missing `0326` Section Links in `Alternatives Weighed` & Missing `Risks & Mitigations` Section** (`feature-spec-standard.md`).
2. **[Major] Internal Finding Count Contradiction:** Line 14 cites 9 Majors + 3 Nits, lines 23–31 list `M1`–`M7`, line 73 cites undefined `M8`, `M9` and Nits are missing.
3. **[Major] Three Dropped Commitments from `0326`:** `q6` `attempt_id uuid NOT NULL` column on `runtime.command_idempotency`, `q7` enum-removal shadow-type swap, and `q2`/`q4` 5th SHA-256 table (`seam_partman.audit_fact.payload_hash`).
4. **[Major] Internal CI Falsifier Contradiction:** `M7` (L31) bans `typtype = 'c'` and domain-over-composite, while Non-Goals (L53) and Wave 1 (L75) narrow to `typtype != 'c'` (missing `typtype = 'd'` over `'c'` and composite arrays `typelem` of `'c'`).
5. **[Nit] DAG Completeness (`crates/forma` omitted from L20/L35; `postgres-types` should be added to `deny.toml` ban list).**
6. **[Nit] Unreconciled `< 2,500` vs `<= 4,000` Token Target & Unlisted `GLOSSARY.md` Terms in Wave 1.**

---

## Part C: `egm-style` (Copy Editor, ASD-STE100-Compliant)

1. **[Major] Uncalibrated Claims in Ideal Final Result (L35):** *"Every SQL and Rust seam checks types statically"* contradicts dynamic `Atelier` (`M4`); *"`< 2,500` tokens"* is ungrounded vs `<= 4,000`; *"`0 B` to `4 B` type overhead"* needs framing as representation overhead (not total width vs `36 B` SHA-256).
2. **[Major] Uncalibrated Finding Tally, Orphaned `M8`, and Internal Review Scaffolding (L14/L73):** Remove internal Goldfish reviewer names and standardize on *"locked decisions `q1`–`q8`"*.
3. **[Major] Redundant TRIZ Table and Methodology Jargon (L37-43):** Repeats `B1`–`B4` and `M1`–`M7` verbatim with methodology jargon in the middle column.
4. **[Nit] 10x Boilerplate Repetition (`Rejected by author (qN)`) in Alternatives Weighed (L60-69).**
5. **[Nit] Informal Jargon & Filler Words** (`strictly`, `zero-cost`, `compile cleanly`, `on-disk tax`, `independently green`, `btrim() glue`, `ship`).
6. **[Nit] Version-Name and `GLOSSARY.md` Terminology Consistency** (`PostgreSQL 19.0` vs `PG 19`, **Core MCP Tier**, **Sidecar Migration Table**).
