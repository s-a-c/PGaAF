**Structural Goldfish — REVIEW report**

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (whole file, 842 lines; line numbers as on disk).

## Structure map against the standard

| Standard requirement | Target | Verdict |
| --- | --- | --- |
| Problem Statement | H2, line 58 | Present |
| Goals &amp; Non-Goals | `**Goal:**` paragraph at line 16; H2 `Non-Goals` at line 67 | Split; no Goals heading (Nit 3) |
| Proposed Architecture | H2 line 76; H3 File Structure line 82 | Present |
| Alternatives Considered (Alternatives Rule) | H2 line 132, 9-row table; H3 "Declared deviations…" line 148 | Present; misplaced H3 (Nit 4); plan-level rows incomplete (Nit 8) |
| Risks &amp; Mitigations (Risks &amp; Limits) | H2 line 160, 9-row table; extra H2 Review Focus line 174 | Present |
| Heading hierarchy | One H1 (equals the frontmatter title), H2, H3; no skipped level | Conforms |
| Formatting | 3 tables (4/3/3 columns, uniform pipe counts, separator rows present); 5 fenced blocks, all closed and tagged (js, sh, toml, toml, sh); backticks, bold and parentheses balanced; no trailing whitespace | Conforms |
| Links | All 20 relative links resolve; anchor `#4-locked-decisions` exists (`0523` line 103); 8 Linear URLs match the slugs saved in B and C | Conforms (live Linear URLs not fetched) |

## Findings

**1. Blocker — false statement about the current code, inherited by a follow-up ticket**
- Scope: line 841 (follow-up "Correct the crate counts in `README.md`"); line 129 by omission.
- Discrepancy: the plan says the workspace has "one `deny`". Two workspace crate roots use `#![deny(unsafe_code)]`: `pgaaf-surface-rex` and `pgaaf-surface-desktop-slint`. The other 17 use `#![forbid(unsafe_code)]`. The sentence seeds a README correction, so the error propagates into README §3, which is stale on the count and on `rex`. Fix is one phrase: "two `deny` crate roots (`rex`, `desktop-slint`); 17 `forbid`".
- Evidence:
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/rex/src/lib.rs:1` (`#![deny(unsafe_code)]`; also `#[allow(unsafe_code)]` at `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/rex/src/hygiene.rs:96`)
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/src/lib.rs:5`
  - Read-only grep of crate roots under `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates` for `#![forbid(unsafe_code)]` returns 17 crate roots
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/Cargo.toml:3-43` (19 members, 18 default-members)
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/README.md:5,15,32`
- Verified by reading source and grep.

**2. Major — "Declared deviations" is incomplete: the client-certificate (mTLS) requirement on `--atelier-dsn` is dropped without declaration**
- Scope: lines 148-158; line 44 (Terms); line 556 (CLI synopsis); lines 824-829 (doc-sync list).
- Discrepancy: `0523` §4.4 and ticket `S-1035` both specify `--atelier-dsn &lt;OPERATOR_MTLS_DSN&gt;`, and the ratified A2 text speaks of "direct mTLS roles". The plan renames the placeholder to `&lt;OPERATOR_DSN&gt;` and states "Client certificates are not required". That is a deliberate relaxation of a security parameter in a ratified decision. The deviation log lists seven other deviations and omits this one. The operator scope-note list (line 158) and the doc-sync list never touch `0523` §4.4, so after Wave 5 the ratified decision and the binary disagree.
- Same gap, smaller: `S-1036` item 3 requires `pgaaf tui --smoke --schema &lt;schema&gt;`. Task 6 test 2 (lines 706-708) calls `pgaaf_surface_tui::run_smoke` directly; only a parser unit test (line 308) covers the flag. Not declared either.
- Evidence:
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md:153`
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/build/egm_context/wave5-tickets-S-1031-S-1036.md:80,98`
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md:147`
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/strata/src/lib.rs:149,233-235` (mTLS is optional in `connect_checked`, so the plan's statement about the helper is accurate; only the declaration is missing)
- Verified by reading source.

**3. Nit — required header "Goals &amp; Non-Goals" is split, and two preamble blocks have no heading**
- Scope: lines 16, 22-56, 67, 99.
- Discrepancy: the goal is a bold paragraph above Problem Statement; only Non-Goals has an H2. Terms is a 35-line blockquote with no heading or anchor, yet line 99 navigates to it by name ("see the axiom list under *Terms* above"). Content is present; only the header structure deviates.

**4. Nit — H3 "Declared deviations from the tickets and `0523`" is nested under "Alternatives Considered"**
- Scope: lines 148-158.
- Discrepancy: the subsection is a scope and traceability log, not an alternatives evaluation, so it sits under the wrong parent. Its heading is also the only sentence-case H3 ("File Structure" and "Task N: …" are Title Case).

**5. Nit — Task 6 Step 1: shared fixtures and the shared helper are declared inside test 3, after tests 1 and 2 use them**
- Scope: lines 694-695, 703, 714-769, 776.
- Discrepancy: test 1 (line 695) says "through `register_inventory_revision` (test 3). The valid TOML is that fixture" and line 703 uses `INVENTORY_MODELS_TOML` before the fixture (714-764) and the helper (766-769) appear, nested under test 3. The text itself says "once at the top of the file. Tests 1 and 3 share them". Hoisting them to a fixture bullet ahead of test 1 restores top-to-bottom order.

**6. Nit — the behaviour change to `migrate apply --package DIR` lives only inside Task 5 Step 3 and reads as contradicted**
- Scope: lines 645 and 660.
- Discrepancy: line 645 declares that re-runs of an already-recorded `package_sha256` now exit `0` with `(already applied)` instead of failing on duplicate DDL. That user-visible change appears in neither Alternatives Considered, Risks &amp; Mitigations, nor the deviation log. Line 660 then says, unqualified, "`migrate apply --package DIR` keeps its current behaviour" (it means only the new role assertions). The parenthetical "inferred from `main.rs:26, 73`" is also the wrong evidence for "no conformance test runs `migrate apply`".
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/dba-ops/src/main.rs:26,73-203`; grep of `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/conformance/tests` for `"migrate"` returns nothing, so the claim itself is true.
- Verified by reading source and grep.

**7. Nit — Task 4 Step 5 title promises an `A7` check the command does not run**
- Scope: lines 537-539 (compare 257-259).
- Discrepancy: the title reads "`A7`/`A8` conformance checks"; the command runs only `a8_web_surface_has_zero_js_toolchain_artifacts`. Task 1 Step 5 runs the `A7` test. The workspace-wide run at line 807 covers it later, so this is a title and command mismatch only.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/conformance/tests/static_dag_and_purity.rs:294,490`.

**8. Nit — Alternatives table: plan-level rows are indistinguishable and incomplete**
- Scope: lines 134, 141-146; also 205, 348, 461, 645.
- Discrepancy: the intro promises "plus the plan-level choices", but every row carries a `qN` label, so a reader cannot tell which rows are plan-level. Four plan-level choices have no row: lexicographic header order (205), `[c]` on `desk` (348), urlencoded-only preview body (461), and the occupancy probe for `migrate apply` (645). The standard's Alternatives Rule is still met for every `0523` seam, with technical rejection reasons and no maintainer attribution.

**9. Nit — three loosely worded citations (all three resolve)**
- Scope: lines 26, 322, 623.
- Line 26: the citation `sql/kernel/02_runtime_schema.sql:260` sits inside the value list after a comma and reads as a fifth primitive.
- Line 322: the literal `TuiState::new("3.1", 42)` matches only line 48; line 102 is `("3.1", 9)` and line 190 is `("3.2", 7)`. The two-argument claim holds.
- Line 623: `sqlparser-0.53.0/src/parser/mod.rs:423-426` is a bare path into the cargo registry with no prefix, so it cannot be resolved from the repository root.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/lib.rs:48,102,190`; `/Users/s-a-c/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/sqlparser-0.53.0/src/parser/mod.rs:423-426`.

## Checked and conforming

- **Line-anchored citations:** 80 checked; each points at the named symbol or line. Examples:
  - `backend.rs:221` and `:496-497` hold the two copies of the role predicate.
  - `registry.rs:407` is a free function, as line 151 says.
  - `strata/src/lib.rs:285-317` is `verify_schema_hash`.
  - `codegen_sql.rs:480` strips a trailing semicolon.
  - sqlparser breaks its statement list at a bare `END` (`mod.rs:423-426`).
  - crossterm 0.28.1 reports Shift+Tab as `BackTab` (`parse.rs:553-558`).
- **Section references:** `0523` §4 (anchor), §4.1-§4.5, §5; `0513` §2.2, §6; `0508` §5 (quoted sentence exists at line 135); `0502:58`; `0304:181`; `CODING_STANDARDS.md` §1; `docs/agents/issue-tracker.md` §3.
- **Database and manifest facts:**
  - `runtime.schema_migrations` is unique on `package_sha256` only.
  - `principal_bindings.system_user_dn` is `UNIQUE`.
  - The three Atelier `EXECUTE` grants exist.
  - `atelier.list_projects` requires `atelier_viewer` or `atelier_author`.
- **Gates:** G1-G8 in `GATES.md` match the plan's commands. The G3 "revocation" clause is already covered by the existing test at `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/src/lib.rs:230-341`.
- **Task 5 and Task 6 preconditions:**
  - `ir.rs`, `linter.rs` and `package.rs` have no `mod tests` today, so one new block each is valid.
  - The three Forma fixtures contain no dollar-quote opener or semicolon payload, so the hardening should not disturb the drift checks.
  - `dba-ops` has no `uuid` dependency yet; the lockfile holds uuid 1.29.3.
  - The required `INLINE_JS` block is 997 bytes with balanced delimiters, under the 2,048 cap.
- **Paths:** every backticked repository path resolves, except the planned new file `crates/conformance/tests/wave5_interactive_atelier.rs`.

## Verification notes

- Nothing was executed beyond read-only inspection (Read, grep, Python reading files, `git ls-files`, `git check-ignore`, `git status`). No build or test ran.
- Not verified:
  - Live Linear URLs (slugs compared against the saved copies only).
  - PG 19 `SYSTEM_USER` format (line 711).
  - Slint `current-index` reset (line 430) and the axum default body limit (line 165); the plan flags both as unverified.
  - tokio-postgres range decoding (line 657); only the consistent `::text` cast at `registry.rs:765` was read.
- `M` was checked by grep only: `app.slint` and `pgaaf-desktop.rs` were not opened.

STATUS: completed — 1 Blocker, 1 Major, 7 Nit — read in full: target, persona, standard, A, B, C, J, I (AGENTS.md, CODING_STANDARDS.md, GLOSSARY.md, README.md, docs/agents/issue-tracker.md), O (both files), R (crates/conformance/src/lib.rs), P (crates/forma/src/package.rs), V (root Cargo.toml, .github/workflows/ci.yml); sampled only: D, E, F, H, K, L, M, N, P (ir.rs, linter.rs, codegen_sql.rs, bin/forma.rs, Cargo.toml), Q, R (tier1_axioms.rs, wave4_consumer_apps.rs), S, T, U, V (Cargo.lock, docker-compose.yml; Dockerfile.pg19 not opened), W, and the locked crossterm 0.28.1 source
