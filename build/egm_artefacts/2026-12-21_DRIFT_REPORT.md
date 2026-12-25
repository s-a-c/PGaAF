# EGM Drift Report — 2026-12-21

- Worktree / branch: `m8-1-atelier-self-upgrade` (`bafaa32`)
- Target scope: `docs/05-architecture/` (23 docs) + `crates/` & `sql/` `README.md` (53 docs)
- Documents audited: 76
- Clean: 41
- With drift: 35

## docs/05-architecture/0501-contents.md

- Line 40 describes `0514` as a "Ratified 17-crate Cargo workspace", whereas `Cargo.toml:3-23` defines **19** workspace members (18 `default-members`), adding `crates/decisions/atelier` and `crates/decisions/b3zl` (`Cargo.toml:6-7`, ratified/superseded in `0522`).

## docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md

- §6.1 `A7` (line 152) states `cargo-deny` forbids `tokio-postgres`, `postgres`, `deadpool-postgres`, `sqlx`, `diesel`, `libpq-sys`, and `pq-sys` outside `crates/strata` and `crates/conformance`. Actual `deny.toml:74-80` only bans `libpq-sys`, `pq-sys`, `libdbus-sys`, `openssl-sys`, and `postgres-types` (wrappers `pgaaf-strata`, `pgaaf-conformance`, `tokio-postgres`); the remaining driver bans are enforced via `cargo metadata` in `crates/conformance/tests/static_dag_and_purity.rs:25-34`.
- §6.1 `A8` (line 153) and §6.2 Gate 3 (line 221) list only `btree_gist` and `plpgsql_check` as core PG 19 extensions, whereas `sql/kernel/01_roles_and_extensions.sql:4-12` also enables `pg_stat_statements`, `pg_trgm` (with `ALTER FUNCTION public.similarity_op(text, text) LEAKPROOF`), `pgstattuple`, and `amcheck` (ratified/superseded in `0547`).
- §6.3 Mermaid diagram (lines 339-342) omits the `BGW --> FM` edge even though §6.3 table (line 283) and `crates/bin/gateway/Cargo.toml:17` link `pgaaf-forma` directly into `crates/bin/gateway` (ratified in `0522` §4.4).

## docs/05-architecture/0504-gather-decide-commit-abi-and-outbox-rls.md

- §4.2 (line 80) and §6.1 sequence diagram (line 234) require automatic gateway re-gather/re-decide retries on `SQLSTATE P0009` (max 3 attempts, `10ms`–`100ms` full jitter). `crates/bin/gateway/src/backend.rs:384-461` (`execute_command`) implements no `P0009` retry loop; it only wraps calls in `execute_with_type_cache_retry` (for `0A000` stale plan/type-cache errors) and returns `409 Conflict` immediately.
- §6.2 (lines 258, 264-274) and §8 (line 415) still refer to `PARTITION BY RANGE (created_at)` and `receipt_json JSONB NOT NULL`, whereas `sql/kernel/02_runtime_schema.sql:819-832` partitions by `bucket_day` (ratified in `0516` §4.1), types `request_sha256` as `runtime.sha256_bytes`, and replaces `receipt_json` with `attempt_id uuid NOT NULL`, `public_id uuid NOT NULL`, `ledger_seq bigint NOT NULL`, and `detail runtime.no_null_jsonb_object NOT NULL` (ratified/superseded in `0526`).
- §6.3 (line 292) defines `runtime.outbox.payload_json` as `JSONB NOT NULL`, whereas `sql/kernel/02_runtime_schema.sql:882` uses `runtime.no_null_jsonb_object NOT NULL` (ratified/superseded in `0526`).
- §6.4 (lines 359-361) names only `runtime.current_tenant_id()` and `runtime.current_principal_id()`, omitting `runtime.current_app_instance_id()` (`sql/kernel/02_runtime_schema.sql:156-174`, ratified in `0538` §4.7).
- §8 (line 414) references emitting `pgaaf_outbox_lag_seconds{state="dlq"}` alerts, which is not implemented anywhere under `crates/`.

## docs/05-architecture/0507-contract-metadata-discover-surface-and-error-catalog.md

- §4.4 (line 209) and §5.3 (lines 509-515) specify `discover_surface()` returning `schema_version` `'3.0'` / `'3.2'` with only `operations` and `error_catalog`, whereas `sql/kernel/02_runtime_schema.sql:656-808` returns `schema_version = '3.3'`, adds per-operation `arg_specs` (`02_runtime_schema.sql:665-698`), and adds a top-level `types` catalog (`02_runtime_schema.sql:715-781, 806`) backed by `runtime.contract_type_facets` (ratified/superseded in `0526`).
- §5.1–§5.4 DDL (lines 294-303, 376-392, 421-444, 523-536) diverges from `sql/kernel/02_runtime_schema.sql`: `principal_bindings.role_grants` uses `runtime.no_null_ident_array` (`02_runtime_schema.sql:102`) plus a `principal_bindings_migration_owner` policy (`02_runtime_schema.sql:127-131`); `contract_metadata` uses `runtime.no_null_ident_array` and `runtime.surface_visibility_list` (`02_runtime_schema.sql:381-386`); `contract_task_bindings` adds `ENABLE`/`FORCE RLS` and `trg_validate_contract_task_binding` (`02_runtime_schema.sql:419-473`); `v_contract_realization` adds `constraint_hash_matches` (`02_runtime_schema.sql:501-576`); `error_catalog.surface_tier` uses enum `runtime.surface_tier` (`02_runtime_schema.sql:597`) (ratified/superseded in `0516` and `0526`).

## docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md

- §6.1 TOML example (lines 145-172) shows `[domains.work_title]` with `pg_type`/`check` and `status`/`assignee` as plain text columns on `work_item`, whereas `forma/ledgerdesk/forma.toml:1-24` and `forma/ledgerdesk/models/work_item.toml:1-220` require `rust_crate`, use structured domain facets (`base`, `trim`, `min_len`, `max_len`, `int_range`) + `[enums.work_item_status]`, move `assignee` to `[[entities.work_item.extensions]]` (`work_item_assignment`), and declare `[[entities.work_item.sidecars]]` (ratified/superseded in `0526`).
- §6.1 `manifest.json` example (lines 177-190) lists `01_domains.sql` without `pre_commit_tx`, whereas `forma/dist/ba71a46918b6d5fb72bf94ef34fd189e65d5655642f3961ab619a0f0a6ebb250/manifest.json:6-24` emits `01_types.sql` with `"pre_commit_tx": true` (ratified/superseded in `0526` §7.4).
- §6.2 generated Rust snippet (lines 244-260) shows `#![allow(clippy::all)]` and raw `String` fields (`title`, `status`, `assignee`), whereas `crates/decisions/ledgerdesk/src/generated/mod.rs:1-203` omits `#![allow(clippy::all)]`, adds `FORMA_SCHEMA_NAME`, and generates `WorkTitle`, `WorkItemStatus`, and `Option<AssigneeName>` (ratified/superseded in `0526`).
- §6.5 `runtime.schema_migrations` DDL (lines 343-350) specifies `package_sha256 char(64) NOT NULL UNIQUE CHECK (...)` without an `action` column, whereas `sql/kernel/02_runtime_schema.sql:1003-1016` uses non-unique `package_sha256 runtime.sha256_bytes NOT NULL` and adds `action runtime.migration_action NOT NULL DEFAULT 'apply'` (ratified/superseded in `0526` §13.1.3 and `0529` Q3).
- Undocumented `forma` CLI commands and compiler modules: `crates/forma/src/bin/forma.rs:13-30` adds `compat`, `schema-export`, and `lint-sql`, backed by `crates/forma/src/{ast_projection.rs,compat.rs,upgrade.rs}` (ratified/superseded in `0547` and `0529`).

## docs/05-architecture/0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md

- §4.1 (line 65) and §6.1 (line 193) state `crates/bin/gateway` verifies `RS256` or `EdDSA` JWTs, whereas `crates/bin/gateway/src/auth.rs:153, 193-198` (`Ed25519JwksAuthenticator`) strictly requires `EdDSA` (`OKP`/`Ed25519`) and rejects `RS256` (ratified/superseded in `0517` §4.2).
- §6.2 table (line 202) states `GET /v3/surface` returns a `3.0` envelope, whereas `sql/kernel/02_runtime_schema.sql:802` returns `schema_version = "3.3"` (ratified/superseded in `0519` and `0526`).
- §6.3 (line 216) states `MCP Tasks protocol methods deferred per 0543 §8`, whereas `crates/surfaces/mcp/src/lib.rs:170-176, 221-224` now implements `tasks/get`, `tasks/list`, `tasks/result`, and `tasks/cancel` (ratified/superseded in `0544` / `S-1017`).
- §6.4 table (lines 273-279) describes `LedgerDesk` with 3 commands (`create_work_item`, `assign_work_item`, `reserve_slot`), `status text NOT NULL`, `assignee text NOT NULL`, and 1 sidecar (`work_item__priority`), whereas `forma/ledgerdesk/models/work_item.toml:5-204` has 4 commands (adding `unassign_work_item`), uses enum `desk.work_item_status`, moves `assignee` into extension `desk.work_item_assignment`, and adds a second sidecar `work_item__category` (`shadow_swap`) (ratified/superseded in `0526`).
- §6.5 (line 289) states `pgaaf auth {login,logout,status}`, `pgaaf config`, OS `keyring`, and dynamic `<schema> <proc>` subcommands are deferred post-M5 (`0543` §8), whereas `crates/bin/cli/src/main.rs:89-214, 234-237` and `crates/bin/cli/Cargo.toml:9` now implement all of them (ratified/superseded in `0544` / `S-1015`, `S-1016`).
- §6.5 (line 290) states CLI defaults to `--format table` on interactive TTYs and `--format json` on non-TTYs, whereas `crates/bin/cli/src/main.rs:55-56` unconditionally defaults `--output`/`--format` to `CliFormat::Json` with no TTY detection.

## docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md

- §2.1 (line 89) states `crates/surfaces/web` consumes `discover_surface('web', 3, 'all')` under minor version `3.2`, whereas `sql/kernel/02_runtime_schema.sql:802` and `crates/foundation/src/lib.rs:1108` serve `schema_version = "3.3"` (ratified/superseded in `0526`).
- §2.2 (lines 102-103) lists SSE events `event: board`, `event: state`, and `event: revoked`, omitting `event: app` emitted for `/web/apps/{schema}` (`crates/surfaces/web/src/router.rs:782`, `crates/surfaces/web/src/views.rs:17`) and the inline `fetch()` intercept for `#atelier-preview-form` (`crates/surfaces/web/src/views.rs:20-21`, ratified in `0523`).

## docs/05-architecture/0514-two-tier-pg19-harness-and-axiom-falsification-ci.md

- Frontmatter (line 4) and §3 (lines 76-86, 91) document a **17-crate** workspace with only `decisions/ledgerdesk`, whereas `Cargo.toml:3-43` defines **19** members (18 `default-members`), adding `crates/decisions/atelier` and `crates/decisions/b3zl` (`Cargo.toml:6-7, 27-28`) with their own `clippy.toml` files (ratified/superseded in `0522`).
- §2 (line 40) lists only `plpgsql_check` 2.11.1 and `btree_gist`, whereas `sql/kernel/01_roles_and_extensions.sql:4-12` also enables `pg_stat_statements`, `pg_trgm`, `pgstattuple`, and `amcheck` (ratified/superseded in `0547`).
- §4 (lines 98-101) cites outdated `tier1_axioms` test names (`a2_rls_force_zero_worker_tables_pinned_search_path_and_spoof_blocked`, `a3_ledger_immutability_replica_role_not_null_and_negative_control`, `a5_pg_depend_plpgsql_check_discover_surface_and_pruned_error_catalog`) renamed in `crates/conformance/tests/tier1_axioms.rs:266, 481, 789` to `a2_rls_force_multi_instance_system_user_parity_and_quotas`, `a3_ledger_immutability_dual_keys_not_null_and_4phase_sidecar_migration`, and `a5_pg_depend_plpgsql_check_discover_surface_error_catalog_and_gateway_handshake`, and omits `a8_core_contrib_extensions_and_operator_only_introspection` (`tier1_axioms.rs:960`) and `a1_no_stored_composite_table_columns_across_all_schemas` (`tier1_axioms.rs:1244`).
- §6 (lines 128-132) states `.github/workflows/ci.yml` runs **three** jobs and only Waves 1–3 in `a8-headless-ci`, whereas `.github/workflows/ci.yml:9-208` runs **four** jobs (adding `archify-structural-gate` at lines 167-208, ratified in `0546`), `a8-headless-ci` also runs `forma check --drift` for `atelier`/`b3zl` (`ci.yml:32-33`) plus `wave4_consumer_apps`, `wave5_interactive_atelier`, `wave6_b3zl_and_atelier_ast`, and `m8_1_self_upgrade_compat` (`ci.yml:73-88`, ratified in `0522`, `0523`, `0547`, `0529`), and §6 omits `scripts/local-ci.sh`.

## docs/05-architecture/0538-alignment-and-reconciliation-decisions.md

- §4.1 (line 61) locks EGM README retention to 16 files and deleting shallow stub READMEs, with `.egmignore` excluding stubs; the repository currently contains 58 project `README.md` files (excluding `.unlazy/`) covering every crate and `src/` subdirectory, and `.egmignore:1-3` excludes only `build/`, `docs/`, and `forma/dist/`.
- §4.5 (line 117) and §6 (line 161) state a 17-crate workspace (`17 members`, `16 default-members`); `Cargo.toml:3-43` now declares 19 `members` and 18 `default-members` after adding `crates/decisions/atelier` and `crates/decisions/b3zl` (ratified/superseded in `0522`).
- §4.5 (line 117) states moving `accepts_envelope` onto `SurfaceEnvelope`; `crates/foundation/src/lib.rs:42-46` names the method `SurfaceEnvelope::targets(&self, surface_id: &str)`, while all eight surface crates still expose free `pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool` functions (`crates/surfaces/{a2ui,cli,desktop-slint,http,mcp,rex,tui,web}/src/lib.rs`).
- §4.6 (line 131) bans `uuid/v4` workspace-wide (`v7` only in gateway/tests); `crates/surfaces/cli/Cargo.toml:14` still enables `uuid = { version = "1", features = ["v4"] }`.
- §6 (line 164) lists seven live M1 spec-vs-code divergences (`A3` leaf trigger granularity, `PureDecide` ABI, `outbox`/`command_idempotency` DDL, `contract_metadata` `schema_json`/missing `SYSTEM_USER` RLS, `LedgerDesk` column names/`WAIT FOR LSN`, unconditional `pgaaf_kernel_exec` RLS bypass, `ci.yml` vs `deny.toml`) that have since been resolved in live code (ratified/superseded in `0516`–`0543`).

## docs/05-architecture/0516-m2-forma-implementation-decisions.md

- §3 (line 51) and §4.4 (line 100) reference a 17-crate workspace; `Cargo.toml:3-43` now has 19 `members` and 18 `default-members` (ratified/superseded in `0522`).
- §4.4 (line 93) lists `forma` subcommands as `build`, `check --drift`, `schema-export`, and `lint-sql`, and `dba-ops` as `migrate apply` and `outbox replay|skip`; `crates/forma/src/bin/forma.rs:13-30` now also implements `compat` (ratified/superseded in `0529`), and `crates/bin/dba-ops/src/main.rs:29-50` also implements `migrate apply-atelier`, `migrate upgrade`, `migrate rollback`, `migrate verify-upgrade`, `backfill`, `repack`, `idempotency ensure-partitions`, and `epoch-sync` (ratified/superseded in `0543`, `0523`, `0526`, `0529`).

## docs/05-architecture/0517-m3-wave1-implementation-decisions.md

- §4.4 (line 92) specifies probing PG 19.0 `WAIT FOR LSN` with `MODE 'standby_replay'`; live code in `crates/strata/src/lib.rs:52` and `crates/conformance/tests/{wave1,wave2,wave3}_surfaces.rs` executes `WAIT FOR LSN '<lsn>' WITH (TIMEOUT '<ms>ms', NO_THROW)` without `MODE 'standby_replay'` (ratified/superseded in `0543` §4.4).
- §4.4 (line 99) states preserving the 17-crate workspace DAG; `Cargo.toml:3-43` now contains 19 `members` and 18 `default-members` (ratified/superseded in `0522`).

## docs/05-architecture/0541-m4-wave2-implementation-decisions.md

- §1 (line 40), §2 (line 44), and §4.3 (line 83) name the shared coalescing adapter `CoalescedEventStream`; no `CoalescedEventStream` type exists in `crates/foundation/src/lib.rs` — the actual exported API is the function `coalesce_event_stream(...) -> impl Stream<Item = CoalescedEvent> + Send + 'static` (`crates/foundation/src/lib.rs:815,836`).
- §4.2 (line 69) and §6 (line 128) cite `crates/forma/src/codegen_sql.rs`; that file was split into directory module `crates/forma/src/codegen_sql/` with `pgaaf_work_item_created` emitted in `crates/forma/src/codegen_sql/routines.rs:451` (ratified/superseded in `0546` Q4).
- §4.2 (line 69) states `runtime.discover_surface` `schema_version` `'3.1'` (noted as bumped to `'3.2'` in `0519` §4.1); `sql/kernel/02_runtime_schema.sql:802` now returns `'3.3'` (ratified/superseded in `0526` §7.6).

## docs/05-architecture/0519-m5-wave3-implementation-decisions.md

- §1 (line 40) and §4.5 (line 119) reference the 17-crate workspace DAG; `Cargo.toml:3-43` now has 19 `members` and 18 `default-members` (ratified/superseded in `0522`).
- §1 (line 40) and §4.1 (line 55) specify bumping `runtime.discover_surface` `schema_version` to `'3.2'`; `sql/kernel/02_runtime_schema.sql:802` now returns `'3.3'` (ratified/superseded in `0526` §7.6).
- §4.5 (line 111) describes `DesktopClient` as using `reqwest` directly; `crates/surfaces/desktop-slint/Cargo.toml:12` depends on `pgaaf-foundation` with `features = ["http-client"]` (no direct `reqwest` dependency) and `crates/surfaces/desktop-slint/src/client.rs:35-37` wraps `pgaaf_foundation::GatewayHttpClient`.

## docs/05-architecture/0543-drift-reconciliation-decisions.md

- §5 (line 124) locks keeping the 16 existing `README.md` files; the repository now has 58 project `README.md` files (excluding `.unlazy/`).
- §6 (lines 129-131) still reports pre-reconciliation Verified Facts that were subsequently resolved: `crates/strata/src/lib.rs:161,232,245,270` now wires `tokio-postgres-rustls` (`build_rustls_connector`, `check_dsn_tls`, `connect_checked`, `build_pool`); zero `crates/surfaces/*/Cargo.toml` manifests depend on `pgaaf-core-axioms`; `crates/bin/dba-ops/src/main.rs:29-50` now implements `idempotency ensure-partitions` plus `migrate apply-atelier`, `epoch-sync`, and `migrate upgrade|rollback|verify-upgrade` (ratified/superseded in `0543`, `0523`, `0526`, `0529`).
- §6 (line 132) cites `sql/kernel/02_runtime_schema.sql:510` returning `schema_version` `'3.2'`; `sql/kernel/02_runtime_schema.sql:802` now returns `'3.3'` (ratified/superseded in `0526` §7.6).
- §8 Deferred (lines 141-144) lists OAuth 2.1 interactive PKCE/Device/M2M login + OS `keyring` storage, dynamic `clap` `<schema> <proc>` subcommands, MCP Tasks protocol methods, and `FOREIGN KEY ... PERIOD` Forma codegen as deferred; all four are now implemented (`crates/bin/cli/src/oauth.rs`, `crates/surfaces/cli/src/lib.rs`, `crates/surfaces/mcp/src/lib.rs:221-224`, `crates/forma/src/ir.rs:219,370`) (ratified/superseded in `0544` Q1–Q4, with `FOREIGN KEY ... PERIOD` also used by `b3zl.warp_link` in `0547` Q3).

## docs/05-architecture/0544-post-m5-backlog-wave-decisions.md

- §2 (line 45) and §4.3 (line 82) refer to the in-memory task struct as `McpTask`; the actual Rust types in `crates/surfaces/mcp/src/types.rs:29,71` are `pub enum McpTaskStatus` and `pub(crate) struct McpTaskRecord`.
- §6 (line 111) states `crates/surfaces/mcp/src/lib.rs` defines `McpSession` and emits `execution: { taskSupport: "optional" }`; both now live in `crates/surfaces/mcp/src/types.rs:12,210` after splitting `mcp` (ratified/superseded in `0546` Q4).
- §10 Navigation (lines 128-132) omits the `Next:` link to `0522-wave4-atelier-b3zl-design-decisions.md`.

## docs/05-architecture/0522-wave4-atelier-b3zl-design-decisions.md

- §4.4 (line 99) specifies a three-entity `atelier` schema (`model_project`, `model_revision`, `release_window`) with commands `create_project`, `register_revision`, `publish_release`; `forma/atelier/models/atelier.toml:1-632` and `sql/kernel/04_atelier_app.sql` now include 7 entities (adding 4 derived SQL AST projection tables `revision_entity_proj`, `revision_column_proj`, `revision_type_proj`, `revision_operation_proj`), the `model_project_latest_revision` optional extension table (`sql/kernel/04_atelier_app.sql:142`), and additional command `update_project_status` plus 5 AST queries (ratified/superseded in `0526` and `0547` Q1).
- §4.5 (line 113) specifies a three-entity `b3zl` schema (`bead`, `lattice_link`, `warp_window`) with 4 commands (`create_bead`, `transition_bead`, `link_beads`, `schedule_warp`) and 3 queries (`list_beads`, `get_bead`, `list_links`); `forma/b3zl/models/b3zl.toml:1-404` and `sql/kernel/05_b3zl_app.sql` now include a 4th entity `warp_link` (`FOREIGN KEY ... PERIOD`), optional extension `bead_ownership` (`sql/kernel/05_b3zl_app.sql:117`), commands `clear_bead_owner` and `schedule_warp_link`, and queries `list_warp_links`, `search_beads`, and `list_reachable_beads` (ratified/superseded in `0526` and `0547` Q2–Q4).
- §6 (lines 131-133) states pre-Wave-4 facts (`CommandKind` has only 3 `LedgerDesk` variants; `gateway` hardcodes `desk.*`; `web`/`tui`/`a2ui`/`desktop-slint` hardcode `desk.list_work_items`); `crates/forma/src/ir.rs:467-474` now has 6 `CommandKind` variants, `crates/bin/gateway/src/registry.rs:44,74,633` implements `DomainModule`/`DomainRegistry`/`AtelierDomainModule`, and all surfaces generalize across discovered schemas (implemented by `0522` Q2–Q3 and `0523` Q1–Q3).
- §7 (line 140) states `LedgerDesk` `FORMA_IR_SHA256` stays `f40d8e35a12432cc4e6a1356613ff72b32dabd9bbe6bbd6dff1b6fb60190753b`; `crates/decisions/ledgerdesk/src/generated/mod.rs:7` is now `ba71a46918b6d5fb72bf94ef34fd189e65d5655642f3961ab619a0f0a6ebb250` (ratified/superseded in `0526` Wave 4 custom datatypes migration).
- §8 Deferred (lines 145-146) lists SQL AST projection tables in `Atelier` and the `Desktop-Slint` multi-app switcher as deferred; both are now implemented (`forma/atelier/models/atelier.toml:47-109` ratified/superseded in `0547` Q1; `crates/surfaces/desktop-slint/src/lib.rs:56,145` and `crates/surfaces/desktop-slint/ui/app.slint:164` ratified/superseded in `0523` Q2).
- §10 Navigation (lines 152-156) omits the `Next:` link to `0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md`.

## docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md

- §4.4 (`0523:153`) documents `dba-ops migrate apply-atelier` with only `--dsn`, `--atelier-dsn`, `--project`, and `--revision | --channel`; `crates/bin/dba-ops/src/main.rs:52,147-157` now also accepts `--allow-upgrade`, `--allow-self-upgrade`, `--from-manifest`, `--contract`, and `--report-out` (ratified/extended in `0529`).
- §4.4 (`0523:161`) and §6 (`0523:189`) state `crates/bin/dba-ops/Cargo.toml` stays pure `pgaaf-forma` plus `pgaaf-strata`; `crates/bin/dba-ops/Cargo.toml:8` now also depends on `pgaaf-core-axioms` (ratified in `0526`).
- §6 (`0523:186,188`) retains pre-implementation facts stating `TuiConfig`/`run_interactive`/`run_smoke` still target `desk.list_work_items`, `INLINE_JS` is ~530 bytes, and `handle_web_events` hardcodes `desk.list_work_items` and `#board-region`; these were replaced by schema-aware implementations in `crates/surfaces/tui/src/client.rs:26,257,813`, `crates/surfaces/web/src/views.rs:12-14`, and `crates/surfaces/web/src/router.rs:613`.
- §8 (`0523:203-204`) lists M8 (`S-1027`) and M8.1 (`ADR-022`, `ADR-032`, `ADR-033`) as deferred fog; both are now ratified and implemented (`0547`, `0529`).
- §10 Navigation (`0523:210-214`) omits a `Next:` link to `0546-archify-findings-resolution-design.md`.

## docs/05-architecture/0546-archify-findings-resolution-design.md

- §Q1 (`0546:31`) and §Routine choices Q3 (`0546:89`) state `archify.config.json` configures Rust `src/lib.rs` entry-file rules; `archify.config.json:46` instead suppresses `"coupling/internal-leak"` via `"ignore": ["coupling/internal-leak"]` with no entry-file configuration.
- §Q1 (`0546:31`) states `analysis-baseline.json` records Baseline Acceptance entries for `pgaaf_foundation`, inherent walkers, and Rust mod cycles; `analysis-baseline.json:3-10` records only one accepted entry (`COUP-b489c54c6a81` for `pgaaf_foundation` `coupling/concentration`) and no entries for walkers or mod cycles.
- Frontmatter `related:` (`0546:9`) omits `docs/0501` and `docs/0598`, and the document has no `Navigation` section (`Up`/`Previous`/`Next`/`Index`).

## docs/05-architecture/0526-pg19-custom-datatypes-architecture-design.md

- §7.1 (`0526:191-198`) enumerates five kernel finite-state enums (`surface_kind`, `subscription_tier`, `instance_status`, `surface_tier`, `contract_type_kind`); `sql/kernel/02_runtime_schema.sql:1003` now also defines `runtime.migration_action` (`'apply'`, `'upgrade'`, `'rollback'`) (ratified in `0529`).
- §7.4 (`0526:242`) states `FormaTypeRef` replaces split `ColumnDef.pg_type`/`domain` strings with one resolved enum; `crates/forma/src/ir.rs:168-176` retains three split optional fields (`pg_type`, `domain`, `enum_ref`) and resolves them via `ColumnDef::resolved_type_ref` (`crates/forma/src/ir.rs:187`).
- §7.4 (`0526:245`) and §13.1.2 item 11 (`0526:455`) describe the post-Tx-2 `runtime.schema_type_epoch` update as an autocommit statement; `crates/bin/dba-ops/src/main.rs:335-380` wraps it in an explicit `BEGIN`/`COMMIT` transaction.
- §10 (`0526:383`) states exceeding `MCP_CORE_TOKEN_CAP = 4_000` fails at runtime with `P0013` / HTTP `429`; `crates/surfaces/mcp/src/lib.rs:286-298` returns JSON-RPC `-32603` with HTTP `500`.
- §13.2 (`0526:529`) cites `npx archify check --fail-on warning`; CI (`.github/workflows/ci.yml:202-206`) and `scripts/local-ci.sh:186-190` invoke `node <archify.mjs> code-analysis check . --language rust --config archify.config.json --baseline analysis-baseline.json --fail-on warning`.

## docs/05-architecture/0547-wave6-b3zl-domain-and-atelier-ast-projections-decisions.md

- §7 Risks (`0547:190`) cites `derived_projections` as the neutral field name in `crates/forma`; `crates/forma/src/ir.rs:579` instead names the field `projection_writers: BTreeMap<String, ProjectionWriterDef>`.
- §6 Verified Facts (`0547:179-180`) retains pre-M8 statements that `crates/decisions/b3zl/src/lib.rs` checks only `source_bead_id == target_bead_id` in `LinkBeads::decide` and `forma/atelier/models/atelier.toml` uses bare `text` for `model_project.title`, `target_schema`, and `version_label`; `crates/decisions/b3zl/src/lib.rs:254-350,682-710` now enforces multi-hop DAG acyclicity and `forma/atelier/models/atelier.toml:5-6,28` uses `atelier.project_title`, `atelier.schema_ident`, and `atelier.version_label`.
- §8 Deferred (`0547:195`) lists `M8.1` (`S-1037`) as out of scope; it is now ratified and implemented (`0529`).
- §10 Navigation (`0547:203-207`) omits a `Next:` link to `0528-glossary-and-adr-reconciliation-decisions.md`.

## docs/05-architecture/0528-glossary-and-adr-reconciliation-decisions.md

- The document omits a `Navigation` section (`Up`/`Previous`/`Next`/`Index`), whereas adjacent architecture decision records (`0547`, `0529`) include `## 10. Navigation`.

## docs/05-architecture/0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions.md

- §1 (`0529:41`) states `runtime.schema_migrations` adds column `migration_action`; `sql/kernel/02_runtime_schema.sql:1003,1010` and `crates/bin/dba-ops/src/upgrade.rs:359,477` name the enum type `runtime.migration_action` and the column `action`.
- §4.4 (`0529:147`) specifies `--from-manifest` (or `--from-package`) on disk; `crates/bin/dba-ops/src/main.rs:52,154,869,906,946` implements only `--from-manifest` and does not accept `--from-package`.
- §4.5 (`0529:161`) lists permanently blocked schemas as `runtime`, `public`, `migration_staging`, `information_schema`, and `pg_*`; `crates/bin/dba-ops/src/main.rs:164-169` (`check_target_schema_allowed`) also permanently blocks `"desk"`.
- §4.1–§4.5 omit undocumented CLI surfaces implemented in `crates/bin/dba-ops/src/main.rs:34,52,152-156,254-261,867-971`: `migrate apply-atelier` requires `--allow-upgrade` to perform an upgrade on an existing schema, and `dba-ops` adds `migrate upgrade` plus flags `--contract`, `--allow-tx1-dry-run`, and `--report-out`.
- §4.5 (`0529:161`) specifies upgrading `ShadowSwap` in `crates/forma/src/codegen_sql/sidecars.rs` to preserve indexes, unique/check constraints, temporal keys, incoming sibling-entity FKs, and views, and to emit `05_rollback.sql`; `crates/forma/src/codegen_sql/sidecars.rs:69-258` was not modified (still omits those rebinds and emits only `01_expand`–`04_contract`), and `crates/forma/src/codegen_sql/routines.rs:76,88,101` still uses `ON CONFLICT (contract_id) DO NOTHING`. Full `ShadowSwap` rebinding, `contract_metadata` upsert/prune, and rollback SQL were implemented exclusively in `crates/forma/src/upgrade.rs:118-134,570-701,731-795,920-989` (emitting `01_rollback_routines_views.sql`, `02_rollback_cutover_tables.sql`, `03_rollback_restore_from_contracts.sql`).
- §6 Verified Facts (`0529:179-180`) retains pre-implementation line/behavior statements for `crates/bin/dba-ops/src/main.rs:151-157,205-207,223-228` (M8.1 deferral errors) and `sql/kernel/02_runtime_schema.sql:1003-1010` (`package_sha256 ... UNIQUE`), both replaced by `crates/bin/dba-ops/src/main.rs:160-177,246-261` and `sql/kernel/02_runtime_schema.sql:1003-1055`.

## docs/05-architecture/0598-index.md

- Frontmatter `timestamp: 2026-12-20` (`0598-index.md:6`) is stale after adding `0529` (`timestamp: 2026-12-21`) on lines 9 and 54.
- `0544-post-m5-backlog-wave-decisions.md` is listed in frontmatter `related:` (`0598-index.md:9`) but is completely missing from `## 2. Topic Index` (`0598-index.md:31-70`).
- `0598-index.md:39` still labels the Topic Index entry **Contract Metadata and Derived Projections** instead of **Derived Surface Projections** (ratified/renamed in `0528` §4.4).
- `0598-index.md:63` links to broken GFM anchor `0504-gather-decide-commit-abi-and-outbox-rls.md#64-dual-path-istrustedpooledsession-contract` (underscores stripped; actual heading at `0504:357` is `### 6.4. Dual-Path is_trusted_pooled_session() Contract`, GFM anchor `#64-dual-path-is_trusted_pooled_session-contract`).
- `0598-index.md:103` links **Read-Only Projection** to `0547-wave6-b3zl-domain-and-atelier-ast-projections-decisions.md#2-terms`, which defines **Derived AST Projection** rather than **Read-Only Projection** (defined in `0528-glossary-and-adr-reconciliation-decisions.md#2-terms`).
- `## 3. Glossary` (`0598-index.md:72-110`) omits the new terms introduced in `0547` §2 (`Derived AST Projection`, `Gate 5 Optional Seam`, `Temporal Link`) and `0529` §2 (`Compatibility Report`, `Expand/Contract Upgrade Plan`, `Rollback Verification Report`).

## crates/README.md

- Line 11 (`forma` summary) omits `pgaaf-forma`'s IR compatibility diffing (`crates/forma/src/compat.rs`: `diff_ir`, `CompatibilityReport`) and expand/contract upgrade planning (`crates/forma/src/upgrade.rs`: `plan_upgrade`, `UpgradePlan`).

## crates/bin/README.md

- Line 8 (`dba-ops` summary) describes `pgaaf-bin-dba-ops` as a migration applier and omits its expand/contract upgrade, rollback, and upgrade verification commands (`migrate upgrade|rollback|verify-upgrade` in `crates/bin/dba-ops/src/main.rs:34-38` and `crates/bin/dba-ops/src/upgrade.rs`).

## crates/bin/cli/README.md

No drift detected.

## crates/bin/cli/src/README.md

No drift detected.

## crates/bin/dba-ops/README.md

- Line 7 lists only `main.rs` under `src` and omits `crates/bin/dba-ops/src/upgrade.rs`.
- Line 4 (Overview) omits expand/contract schema upgrades, rollbacks, and rollback verification (`migrate upgrade|rollback|verify-upgrade` in `crates/bin/dba-ops/src/main.rs:34-38`).

## crates/bin/dba-ops/src/README.md

- Line 4 (Overview) lists only `main.rs` as the CLI module and omits `upgrade.rs` (despite referencing `upgrade.rs` parenthetically on line 11).
- Line 17 (Interface) documents only `main.rs` public types (`RevisionSelector`, `ApplyAtelierArgs`) and omits the public API of `crates/bin/dba-ops/src/upgrade.rs`: `ROLLBACK_REPORT_SCHEMA_VERSION` (`upgrade.rs:12`), `EntityRowParity` (`upgrade.rs:15`), `PhaseProof` / `PhaseProof::passed` (`upgrade.rs:23-43`), `RollbackVerificationReport` (`upgrade.rs:46`), `UpgradeOutcome` (`upgrade.rs:64`), `RollbackOutcome` (`upgrade.rs:76`), `verify_live_gates` (`upgrade.rs:134`), `execute_upgrade` (`upgrade.rs:255`), `execute_rollback` (`upgrade.rs:400`), and `execute_verify_upgrade` (`upgrade.rs:519`).
- Line 26 (Invariants) claims `migrate apply-atelier` unconditionally rejects `"atelier"` as a reserved target schema and rejects mismatched existing schemas; in code, `check_target_schema_allowed` (`main.rs:160-163`) allows `"atelier"` when `--allow-self-upgrade` is set, and `occupancy_outcome_with_upgrade` (`main.rs:254-258`) transitions `SchemaHashError::HashMismatch` into `Occupancy::Upgrade` when `--allow-upgrade` is set.
- Line 31 (Side Effects) omits writing JSON compatibility/rollback/verification reports to disk via `--report-out FILE` (`main.rs:803-810`, `main.rs:880-887`, `main.rs:918-931`, `main.rs:963-966`).

## crates/bin/gateway/README.md

No drift detected.

## crates/bin/gateway/src/README.md

No drift detected.

## crates/bin/gateway/src/registry/README.md

- Line 15 (Invariants) states that `LinkBeads::decide` validates self-links, duplicates, and DAG acyclicity prior to calling `b3zl.link_beads(...)`, whereas `crates/bin/gateway/src/registry/b3zl.rs:228-237` explicitly bypasses `Err(B3zlError::DuplicateLink { .. })` (`Ok(_) | Err(B3zlError::DuplicateLink { .. }) => {}`), deferring duplicate-link handling to PostgreSQL `b3zl.link_beads(...)`.

## crates/conformance/README.md

- `Subdirectories & Boundaries` (line 7) lists only `src/` and omits the `tests/` subdirectory (`crates/conformance/tests/`), which contains 11 integration test suites (`m8_1_self_upgrade_compat.rs`, `optional_seams.rs`, `static_dag_and_purity.rs`, `tier1_axioms.rs`, `tier2_distributed.rs`, `wave1_surfaces.rs`, `wave2_surfaces.rs`, `wave3_surfaces.rs`, `wave4_consumer_apps.rs`, `wave5_interactive_atelier.rs`, `wave6_b3zl_and_atelier_ast.rs`).

## crates/conformance/src/README.md

No drift detected.

## crates/core-axioms/README.md

No drift detected.

## crates/core-axioms/src/README.md

No drift detected.

## crates/forma/README.md

- `Subdirectories & Boundaries` (line 7) lists `pgaaf-forma` library modules as `(ir, ir_schema, ir_validate, linter, codegen_rust, ast_projection, package)`, omitting `compat` (`crates/forma/src/compat.rs`, `crates/forma/src/lib.rs:6`) and `upgrade` (`crates/forma/src/upgrade.rs`, `crates/forma/src/lib.rs:12`).

## crates/forma/src/README.md

- `Interface` → `lib.rs` (line 7) omits `compat` and `upgrade` from both the `pub use` re-exports (`crates/forma/src/lib.rs:18-22`) and the `pub mod` exports (`crates/forma/src/lib.rs:6,12`).
- `Interface` → `ir.rs` (line 8) omits public struct `CheckConstraintDef` (`crates/forma/src/ir.rs:356`).

## crates/forma/src/bin/README.md

- `Overview` (line 4) states `forma` exposes four subcommands (`build`, `check`, `schema-export`, `lint-sql`), omitting the fifth subcommand `compat` (`crates/forma/src/bin/forma.rs:13,18,28`).
- `Interface` (lines 7–11) omits `forma compat --from <v1/forma.toml> --to <v2/forma.toml> [--json] [--out <report.json>] [--fail-on-breaking]` (`cmd_compat`, `crates/forma/src/bin/forma.rs:89-134`).
- `Side Effects` (line 20) omits writing compatibility report JSON files via `compat --out <report.json>` (`crates/forma/src/bin/forma.rs:104-106`).

## crates/forma/src/codegen_sql/README.md

- `Interface` → `Internal submodules` (lines 12–14) omits `pub(crate)` visibility of `helpers`, `routines`, and `tables` (`crates/forma/src/codegen_sql/mod.rs:2,3,5`), as well as `pub(crate)` functions `emit_entity_table`, `emit_optional_extension_table`, `emit_live_sidecar_table`, and `emit_ledger_table` in `tables.rs` (`crates/forma/src/codegen_sql/tables.rs:116,259,303,345`) and `emit_contract_type_facets_sql`, `emit_projection_writer_function`, and `emit_command_function` in `routines.rs` (`crates/forma/src/codegen_sql/routines.rs:121,207,304`) used by `crate::upgrade`.

## crates/foundation/README.md

No drift detected.

## crates/foundation/src/README.md

No drift detected.

## crates/strata/README.md

No drift detected.

## crates/strata/src/README.md

No drift detected.

## crates/decisions/README.md

No drift detected.

## crates/decisions/atelier/README.md

No drift detected.

## crates/decisions/atelier/src/README.md

No drift detected.

## crates/decisions/atelier/src/generated/README.md

No drift detected.

## crates/decisions/b3zl/README.md

No drift detected.

## crates/decisions/b3zl/src/README.md

No drift detected.

## crates/decisions/b3zl/src/generated/README.md

No drift detected.

## crates/decisions/ledgerdesk/README.md

No drift detected.

## crates/decisions/ledgerdesk/src/README.md

No drift detected.

## crates/decisions/ledgerdesk/src/generated/README.md

No drift detected.

## crates/surfaces/README.md

No drift detected.

## crates/surfaces/a2ui/README.md

No drift detected.

## crates/surfaces/a2ui/src/README.md

No drift detected.

## crates/surfaces/cli/README.md

No drift detected.

## crates/surfaces/cli/src/README.md

No drift detected.

## crates/surfaces/desktop-slint/README.md

No drift detected.

## crates/surfaces/desktop-slint/src/README.md

No drift detected.

## crates/surfaces/desktop-slint/src/bin/README.md

No drift detected.

## crates/surfaces/desktop-slint/ui/README.md

No drift detected.

## crates/surfaces/http/README.md

No drift detected.

## crates/surfaces/http/src/README.md

No drift detected.

## crates/surfaces/mcp/README.md

No drift detected.

## crates/surfaces/mcp/src/README.md

No drift detected.

## crates/surfaces/rex/README.md

- Missing subdirectory under `## Subdirectories & Boundaries`: omits `tests/` (`crates/surfaces/rex/tests/hygiene_child_env.rs`).

## crates/surfaces/rex/src/README.md

No drift detected.

## crates/surfaces/tui/README.md

No drift detected.

## crates/surfaces/tui/src/README.md

No drift detected.

## crates/surfaces/web/README.md

No drift detected.

## crates/surfaces/web/src/README.md

No drift detected.

## sql/README.md

No drift detected.

## sql/kernel/README.md

- Undocumented enum type in `Interface > Runtime Schema > Custom types & domains` (`sql/kernel/README.md:20`): `runtime.migration_action` (`'apply'`, `'upgrade'`, `'rollback'`, added at `sql/kernel/02_runtime_schema.sql:1003`).
- Outdated `runtime.schema_migrations` description (`sql/kernel/README.md:27`): still states `package_sha256 runtime.sha256_bytes UNIQUE`, whereas `sql/kernel/02_runtime_schema.sql:1005-1061` dropped the `UNIQUE` constraint on `package_sha256` (with an idempotent upgrade block dropping pre-M8.1 unique constraints), added `action runtime.migration_action NOT NULL DEFAULT 'apply'::runtime.migration_action`, and added index `idx_schema_migrations_schema_seq` on `(schema_name, migration_seq DESC)` (`sql/kernel/02_runtime_schema.sql:1015-1016`).

## sql/seams/README.md

No drift detected.
