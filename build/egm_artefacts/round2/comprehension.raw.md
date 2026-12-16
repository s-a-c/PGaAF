Reviewer: comprehension

**What this proposes**

Wave 5 extends the three user-facing surfaces (a terminal UI, a Slint desktop app, and a server-rendered web UI) beyond the hard-wired `desk` work-item app, so that any schema the signed-in principal can discover becomes switchable, read-only by default, with command controls shown only when discovery reports commands that principal may run. It adds a "Forma Preview Seam", meaning a `POST /web/apps/atelier/preview` endpoint where Atelier authors compile and 3VL-lint a TOML revision before registering it. It adds `dba-ops migrate apply-atelier`, which pulls a registered revision (by id, or by active release channel) over a restricted RLS-enforced connection, verifies its digest in memory, and applies its generated DDL over a separate privileged connection, for greenfield creation or exact-digest re-apply only. It also hardens the TOML-to-SQL compiler against multi-statement author SQL and adds live PostgreSQL 19 conformance tests, CI wiring, and gate checks, across six tasks mapped to tickets `S-1031` to `S-1036` and gates `G1` to `G8`.

**How the existing system works, per this document**

PostgreSQL 19 is the only source of truth, and every read and write runs as a non-superuser role under `FORCE RLS`, scoped to a tenant, app instance, and principal. Apps (`desk`, `atelier`, `b3zl`) are authored as TOML packages that the Forma compiler turns into SQL, which `dba-ops` applies, and into Rust decision modules that the gateway executes; surfaces learn what they may call from `discover_surface()` and stay live through an SSE delta stream. The web UI talks to the gateway backend in-process with a size-capped inline script and no-JS form fallbacks, while the TUI and desktop app call the gateway's v3 HTTP API through thin clients. Today only `desk` is wired into the TUI, the desktop app, and the web SSE refresh regions, Atelier revisions can be registered but not previewed first, and `dba-ops` can apply only local package directories.

## 🔴 Blocker

No 🔴 Blocker findings. Every section, including the YAML front matter, could be paraphrased.

## 🟡 Major

1. **Severity:** 🟡 Major
   **Affected scope:** Lines 23, 52, 84, 103, 126, 563, 687 (Terms; Non-Goals; Global Constraints; Task 5; Task 6), term `DomainModule`.
   **Discrepancy:** The Terms entry defines *Consumer app* as "a first-party schema compiled as a `DomainModule`", which uses the undefined term as its own definition. Nothing says what a DomainModule is; it can only be guessed by assembling hints from lines 52, 513, and 628. The A4/A5 distinction it carries is what the "uncompiled schema" constraint (83–86), the occupancy-probe exemption (103, 563), and the `inventory` `404` assertions (684) all depend on.

2. **Severity:** 🟡 Major
   **Affected scope:** Lines 105 and 138 (Global Constraints; Risks & Limits), with lines 616–619 (Task 6 Step 1, test 3), operator binding prerequisite.
   **Discrepancy:** The prerequisite is stated: the `--atelier-dsn` session's `SYSTEM_USER` must already be bound in `runtime.principal_bindings.system_user_dn`. No procedure, command, or link says how an operator obtains that binding outside the test's one-off superuser insert. Without it every Atelier read returns zero rows and the command fails closed, so the workflow cannot be run from this document alone.

3. **Severity:** 🟡 Major
   **Affected scope:** Lines 239, 302, 314, 341, 455, 462 (Task 2, Task 4), `DiscoveryEnvelope::default_list_query`.
   **Discrepancy:** This method decides which table a read-only schema view shows and what `run_smoke` and `handle_web_events` query. It is not in Task 1's "Produces" list and is never defined. The reader cannot tell how the default list query is chosen for a schema or when it is `None`. Line 462 uses `default_list_query("atelier")` and line 471 uses `atelier.list_projects`, without saying they are the same thing.

4. **Severity:** 🟡 Major
   **Affected scope:** Line 319 (Task 2 Step 4) against lines 613–614 (Task 6 Step 1, test 2); also Review Focus #3 at line 144.
   **Discrepancy:** "Task 6 pins delta delivery" is not supported by Task 6. Its only TUI test runs `run_smoke`, which aborts the SSE task and returns `sse_event_received: false` (lines 316–318). No task opens `GET /v3/events/all` live for TUI or Desktop; lines 264 and 358 cover only pure unit tests. The reader is told live delta delivery is proven where the document does not prove it.

5. **Severity:** 🟡 Major
   **Affected scope:** Lines 548, 549, 571 (Task 5 Step 3), term `sidecar`.
   **Discrepancy:** `sidecar` is undefined. Two of the three hardening checks say they "cover domain, column, sidecar, and each `ParamDef`", and line 571 says `04_migrations/` holds "four-phase sidecar scripts". The reader cannot tell whether these are one concept or two, so the stated scope of the hardening cannot be checked.

6. **Severity:** 🟡 Major
   **Affected scope:** Line 571, with line 503 (Task 5), "`04_migrations/` ... applied separately".
   **Discrepancy:** This is a vague explanation. It does not say what applies the `01_expand`, `02_backfill`, `03_converge`, and `04_contract` scripts, when, or whether skipping them is safe for a greenfield deploy. The reader cannot tell whether an `apply-atelier` result is a complete deployment, and nothing is linked.

## 🟢 Nit

7. **Severity:** 🟢 Nit
   **Affected scope:** Line 2 (front matter `description`), `M7` and `S-1026`.
   **Discrepancy:** Neither is defined or linked, and the mapping between `M` numbers and Wave numbers is never stated. Every other ticket id is linked, and `M8`/`M8.1` are described at line 53.

8. **Severity:** 🟢 Nit
   **Affected scope:** Lines 16, 23, 93 (Goal; Terms; Global Constraints), `B3ZL`.
   **Discrepancy:** `B3ZL` is characterised only as "first-party consumer app" plus a list of forbidden words. The acronym is never expanded and the app is never described, unlike `desk` (line 45) and `Atelier` (line 16).

9. **Severity:** 🟢 Nit
   **Affected scope:** Lines 28 and 551 (Terms; Task 5 Step 3), `runtime.contract_metadata`, `runtime.v_contract_realization`, "orphan contract".
   **Discrepancy:** The Apply Gate 1 assertion is given, but what a "realization" is and which side an orphan sits on is not.

10. **Severity:** 🟢 Nit
    **Affected scope:** Line 30 (Terms) against lines 18, 63, 99, "`Strata` deployments".
    **Discrepancy:** Line 18 defines `pgaaf-strata` as a crate of transport helpers. Lines 63 and 99 say "no `Forma` runtime daemon in `crates/strata`". "Strata deployments" implies a deployment topology that is never described.

11. **Severity:** 🟢 Nit
    **Affected scope:** Line 45 (Problem Statement) against lines 239, 347, 380, "the raw client helpers already exist".
    **Discrepancy:** This holds for `TuiClient`, whose raw methods are listed under Consumes (239). Task 3 adds `RawQueryResult`, `execute_query_raw`, and `execute_command_raw` to `DesktopClient` (380). The existing-state claim over-generalises.

12. **Severity:** 🟢 Nit
    **Affected scope:** Line 67 (File Structure), `/swarm`.
    **Discrepancy:** "the operator's `/swarm` command" is neither defined nor linked.

13. **Severity:** 🟢 Nit
    **Affected scope:** Lines 76, 78, 597, 699 (File Structure; Task 6), gate `G7`.
    **Discrepancy:** `G1`–`G6` and `G8` each get a one-phrase description of what they prove. `G7` appears only inside "workspace gate verification", so the reader must open `GATES.md` to learn what it checks.

14. **Severity:** 🟢 Nit
    **Affected scope:** Lines 94, 105, 138, 450, 607, 619, `(tenant_id, app_instance_id, principal_id)`.
    **Discrepancy:** This triple is the RLS and stream-scoping key throughout, but the model behind it is never defined. "App instance" is specific to this design.

15. **Severity:** 🟢 Nit
    **Affected scope:** Line 104 (Global Constraints, `dba-ops` isolation), `pgaaf_kernel_exec`.
    **Discrepancy:** The role appears once, as one that the `--dsn` login must belong to, and is never introduced. `pgaaf_migration_owner` is explained on the same line.

16. **Severity:** 🟢 Nit
    **Affected scope:** Line 108 (Global Constraints, author-controlled SQL hardening), `generated_virtual`, `set_columns`, `check`.
    **Discrepancy:** These Forma TOML fields are named as lint targets without definition. The fixture at lines 631–670 shows none of them.

17. **Severity:** 🟢 Nit
    **Affected scope:** Line 134 (Risks & Limits), `verify_schema_hash`.
    **Discrepancy:** "reads that row first and fails the next gateway start" leaves the function unintroduced. What it compares is not said, and "that row first" is ambiguous.

18. **Severity:** 🟢 Nit
    **Affected scope:** Lines 165, 503, 571 (Task 1; Task 5), "SQL unit" / "unit".
    **Discrepancy:** Units have a `path`, `content`, and `order`, but the term is never defined. Neither is the numbered package layout that `04_migrations/` implies.

19. **Severity:** 🟢 Nit
    **Affected scope:** Lines 449 and 652 (Task 4 Step 3; Task 6 fixture), against lines 76, 100, 598, `tier` and `mcp_tier`.
    **Discrepancy:** The fourth `discover` parameter is named `tier` with value `"all"`, and the fixture sets `mcp_tier = "core"`, but no tier domain is defined. It collides with "Tier 1", which the document defines as the live-database test tier.

20. **Severity:** 🟢 Nit
    **Affected scope:** Line 497 (Task 5 Interfaces), against lines 100 and 617, `<OPERATOR_MTLS_DSN>`.
    **Discrepancy:** The placeholder implies mutual-TLS client authentication. Line 100 specifies only `sslmode=verify-full`, and line 617 uses password, `trust`, or `peer` auth.

21. **Severity:** 🟢 Nit
    **Affected scope:** Line 608 (Task 6 Step 1, test 1), `/web/commands/atelier.register_revision`.
    **Discrepancy:** Every other command call uses `/v3/commands/...` (lines 611, 673–675). This web form route appears once and is never introduced.

22. **Severity:** 🟢 Nit
    **Affected scope:** Line 725 (Task 6 Step 4), against lines 48, 124, 485, `Atelier Deployment Pull`.
    **Discrepancy:** It is presented as one of "the three `0523` §2 terms" to add to the glossary. The body never introduces it under that name; it says "deployment pull", "`dba-ops` Pull", and "Deployment Pull". The other two terms are defined inline at lines 61 and 63.

Isolation note: I read the whole target, `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md`, lines 1–727 (line 727 is empty). I read the persona file as instructed. I also read `/Users/s-a-c/.config/agents/AGENTS.md`, which the user's global instruction requires before the first action; that goes beyond the "target only" rule. It holds no definition of any term in the target and I used nothing from it to resolve one. I opened no other file, called no memory tool, and wrote nothing.

Reviewer status: completed