Status: resolved

# Goldfish Annotated Review Report — Round 3

**Target:** `docs/05-architecture/0526-pg19-custom-datatypes-architecture-design.md` (`Lines 1-504`; `FeatureRange: 1-370`, `DetailedRange: 371-504`)
**Reviewers Completed (7/7):** `egm-zoom-out`, `egm-comprehension`, `egm-design`, `egm-structural`, `egm-implementation-readiness`, `egm-codebase-details`, `egm-style`
**Round 3 Cleanliness (pre-fix):** NOT CLEAN (`8` deduplicated Blocker clusters, `10` deduplicated Major clusters; `egm-structural` passed 0/0, `egm-zoom-out`/`egm-comprehension`/`egm-style` reported 0 Blockers). `consecutive_clean_rounds = 0`.
**Auto-Accept Summary:** `26` `PROPOSE FIX` applied, `0` new `CONTEST`, `1` `DECLINE` (already-settled `C-R1-1` horizontal-rule symmetry Nit), `0` `ESCALATE`.

---

## Prioritized Findings & AI Suggestions

### [B-R3-1] [`egm-design`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 253, 349 (§7.5, §10)
* **Discrepancy Description:** Capturing `ddl_lsn = pg_catalog.pg_current_wal_lsn()` inside Tx 2 records a pre-commit LSN, re-enabling standby cache poisoning; `pg_last_wal_replay_lsn()` is `NULL` on non-recovery nodes.
* ***AI Suggestion:*** `PROPOSE FIX` — Capture `ddl_lsn` in a post-commit autocommit update after Tx 2 commits, and gate standby advancement on `NOT pg_catalog.pg_is_in_recovery() OR pg_catalog.pg_last_wal_replay_lsn() >= target_ddl_lsn`.

### [B-R3-2] [`egm-design`] - Severity: 🔴 Blocker
* **Affected Scope:** Line 240 (§7.4)
* **Discrepancy Description:** PG single-arg `btrim(text)` strips only `U+0020`, whereas Rust `str::trim()` strips all Unicode whitespace.
* ***AI Suggestion:*** `PROPOSE FIX` — Pin identical 4-char ASCII whitespace trim sets (`pg_catalog.btrim(VALUE, E' \t\n\r')` vs `s.trim_matches([' ', '\t', '\n', '\r'])`), enforce `VALUE = btrim(...)`, ban `[^...]` and `[:...:]` in `ascii_pattern`, and drop the misplaced `sqlparser = "0.53"` reference from §7.4.

### [B-R3-3] [`egm-design`, `egm-comprehension`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 221–227 (§7.2)
* **Discrepancy Description:** Concurrent `ON CONFLICT DO SELECT` losers skipped `request_sha256` verification (`P0010` bypass); `aggregate_head` and `receipt_digest` lacked inline definitions.
* ***AI Suggestion:*** `PROPOSE FIX` — Require concurrent losers to check `returned_request_sha256 = v_request_sha256` (raising `P0010` / HTTP `409` on mismatch) before returning `replayed = true`, and define `aggregate_head` and `receipt_digest` inline.

### [B-R3-4] [`egm-implementation-readiness`, `egm-codebase-details`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 377–379, 482 (Wave 1 item 1)
* **Discrepancy Description:** Changing `DecisionContext.request_sha256` from `[u8; 32]` to `Sha256Digest` in Wave 1 broke 4 caller files omitted from Wave 1.
* ***AI Suggestion:*** `PROPOSE FIX` — Keep `DecisionContext.request_sha256` as `[u8; 32]` in Wave 1 (exposing `Sha256Digest::from_bytes` / `as_bytes`), keeping Wave 1 minimal and independently buildable.

### [B-R3-5] [`egm-implementation-readiness`, `egm-zoom-out`, `egm-comprehension`, `egm-design`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 231–235, 405, 413, 441 (§7.3, §13.1.2, §13.1.4)
* **Discrepancy Description:** Bolting `optional`/`table_name`/`default: Option` onto `SidecarDef` allowed illegal states; `ExtensionMutationDef` and `DELETE`-to-clear contract were unspecified; `ParamDef.nullable` was missing; `SELECT` projection exemption allowed 3VL expressions.
* ***AI Suggestion:*** `PROPOSE FIX` — Add dedicated `EntityDef.extensions: Vec<OptionalExtensionDef>` (leaving `SidecarDef` untouched for `migration_staging`), specify `ExtensionMutationDef` (`Upsert` / `Clear` + `parent_id_param` + dedicated `unassign_work_item`/`clear_bead_owner` commands), add `ParamDef.nullable: bool` for `QueryDef.returns`, and restrict the `linter.rs` exemption strictly to bare column projections in `SELECT`.

### [B-R3-6] [`egm-implementation-readiness`, `egm-comprehension`, `egm-design`, `egm-zoom-out`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 179–188, 247–281, 379–471 (§7.1, §7.5, §7.6, §13.1)
* **Discrepancy Description:** Missing exact Rust trait/method signatures, `discover_surface()` JSON shapes, `contract_type_kind` enum, canonical `constraint_def_sha256` formula, `v_contract_realization` type unwrapping, and deterministic byte-size cap (`pg_column_size` varies across TOAST states; Rust ingress omitted 64 KiB check).
* ***AI Suggestion:*** `PROPOSE FIX` — Specify all exact Rust trait/method signatures and `discover_surface()` JSON schemas (replacing `CommandArgSpec` and superseding `coerce_sql_arg_value`), type `type_kind` as `runtime.contract_type_kind`, pin exact canonical `constraint_def_sha256` + `pg_enum` label parity + `proallargtypes`/`typelem` unwrapping, and align PG (`pg_catalog.octet_length(VALUE::text) <= 65536`) with Rust `validate_jsonb_payload` (`<= 65536` UTF-8 bytes + depth `<= 8`).

### [B-R3-7] [`egm-implementation-readiness`, `egm-zoom-out`, `egm-design`, `egm-comprehension`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 113, 253, 421, 465–467 (§6.2, §7.5, §13.1.2, §13.1.5)
* **Discrepancy Description:** `PolicyEpochCoordinator` lacks a reconnect loop today; `NOTIFY` JSON payload was unspecified in Wave 2 `dba-ops`; `execute_with_type_cache_retry` mislabeled post-execution decode failures as "pre-execution".
* ***AI Suggestion:*** `PROPOSE FIX` — Scope exponential-backoff reconnect (`1s..30s`) in Wave 5 `PolicyEpochCoordinator::start`, pin `NOTIFY` JSON payload `{"epoch", "ddl_lsn"}` in Wave 2 `dba-ops`, and separate full-transaction `0A000` retry from idempotent/read-only post-execution decode-mismatch retry.

### [B-R3-8] [`egm-codebase-details`, `egm-implementation-readiness`] - Severity: 🔴 Blocker
* **Affected Scope:** Lines 403–498 (§13.1.2–§13.2)
* **Discrepancy Description:** Omitted `crates/forma/src/lib.rs` (Wave 2), `crates/forma/src/codegen_sql/routines.rs` + bundle regen (Wave 3), `crates/conformance/tests/tier1_axioms.rs` (Wave 5), `Cargo.lock` (Waves 1 & 4), `b3zl.warp_strand` `'primary'` label, and exact Wave 2/3/4/5 details and DSN ports (`55432`/`55433`/`55434`).
* ***AI Suggestion:*** `PROPOSE FIX` — Add every missing file to its exact wave allowlist, expand shorthand paths, split Wave 5 Item 22 by layer, add `'primary'` to `b3zl.warp_strand`, and fix §13.2 ports/commands/prereqs.

---

### [M-R3-1] [`egm-style`, `egm-design`, `egm-structural`, `egm-comprehension`] - Severity: 🟡 Major
* **Affected Scope:** FullFile (`§§1–13`)
* **Discrepancy Description:** Alternatives A–H opened with `"The author rejected this alternative"`; count of unconstrained text columns was 5 + 1 text domain; §7.1 fenced SQL split bullet list; `[0508 §4.5]` missed fragment anchor; 13 sentences >25 words and 8-sentence bullet in §7.5; colloquial verbs (`bumps`, `clean`, `wire`).
* ***AI Suggestion:*** `PROPOSE FIX` — Fix all items cleanly while preserving `ste-lint.py` 0 hard violations and `documentation-structure.py` 0 issues.
