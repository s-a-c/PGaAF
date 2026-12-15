# EGM Drift Report — 2026-12-15

- Target directory: `docs/05-architecture/`
- Documents audited: 14
- Clean: 1 (`0501-contents.md`)
- With drift: 13

## docs/05-architecture/0501-contents.md

No drift detected.

## docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md

- Section 4.2, Section 6.1 (`A7`), and Section 6.3 require `crates/surfaces/*` to depend directly only on `crates/foundation`. Seven surface manifests (`a2ui`, `cli`, `desktop-slint`, `http`, `mcp`, `tui`, `web`) also depend directly on `pgaaf-core-axioms`.
- Section 6.1 (`A7`) states that `cargo metadata` checks exact allowed workspace edges on `crates/surfaces/*` and `crates/foundation`. In `crates/conformance/tests/static_dag_and_purity.rs:148-176`, `check_a7_zero_pg_drivers` checks only forbidden PostgreSQL driver crates.
- Section 6.3 allows `crates/bin/cli` to depend on `foundation`, `surfaces/cli`, and `surfaces/tui`. `crates/bin/cli/Cargo.toml:9,12` also depends on `pgaaf-core-axioms` and `pgaaf-surface-rex`.
- Section 4.2, Section 6.1 (`A2`), and Section 6.3 require `sslmode=verify-full` and mTLS `cert` auth for direct PostgreSQL connections. `crates/strata/src/lib.rs:112-132` passes `NoTls` to `tokio_postgres::connect` and `deadpool_postgres::Manager::from_config`.
- Section 6.1 (`A6`) requires `WAIT FOR LSN` to include `MODE 'standby_replay'`. `crates/strata/src/lib.rs:37-43` formats `WAIT FOR LSN '{}' WITH (TIMEOUT '{}ms', NO_THROW)` without `MODE 'standby_replay'`.
- Section 6.3 lists `SqlState` as an export of `crates/core-axioms`. `crates/core-axioms/src/lib.rs` defines no `SqlState` type.
- Section 2 and Section 6.3 place runnable binaries solely under `crates/bin/*`. `crates/surfaces/desktop-slint/Cargo.toml:7-9` defines the `pgaaf-desktop` binary target (ratified later in `0519` Section 4.5).
- Section 10 cites `build/egm_artefacts/s-999/consolidated_review_report.md`. That file does not exist in `build/egm_artefacts/`.

## docs/05-architecture/0504-gather-decide-commit-abi-and-outbox-rls.md

- Section 6.1 defines `DecisionContext` with five fields. `crates/core-axioms/src/lib.rs:131-139` adds `app_instance_id: AppInstanceId` and `policy_epoch: i64`.
- Section 6.1 defines `OutboxIntent` with three fields. `crates/core-axioms/src/lib.rs:148-153` adds `aggregate_key: AggregateKey`.
- Section 6.2 partitions `runtime.command_idempotency` by `created_at` with primary key `(tenant_id, aggregate_key, idempotency_key, created_at)`. `sql/kernel/02_runtime_schema.sql:526-536` adds `app_instance_id` and `bucket_day`, and partitions by `bucket_day` (per `0516` Section 4.1).
- Section 6.3 omits `app_instance_id` from `runtime.outbox`. `sql/kernel/02_runtime_schema.sql:582` adds `app_instance_id uuid NOT NULL`.
- Section 6.4 checks `app.tenant_id` and `app.principal_id` in `runtime.is_trusted_pooled_session()`. `sql/kernel/02_runtime_schema.sql:15-26` also requires `app.instance_id`.
- Section 4.6 requires private mTLS for `pgaaf_gateway_role` connections. `crates/strata/src/lib.rs:114,127` connects using `NoTls`.

## docs/05-architecture/0507-contract-metadata-discover-surface-and-error-catalog.md

- Section 4.1, Section 5.2, and Section 5.3 place nullable `task_event_proc` on `runtime.contract_metadata`. `sql/kernel/02_runtime_schema.sql:263-304` removes `task_event_proc` and uses `runtime.contract_task_bindings` instead (per `0516` Section 4.3).
- Section 5.1 keys `runtime.principal_bindings` on `(tenant_id, principal_id)`. `sql/kernel/02_runtime_schema.sql:31-40` adds `app_instance_id` to the primary key and to `notify_policy_epoch()` payloads (per `0515` Section 4.7).
- Section 5.2 sets the `surface_visibility` default to `'{cli,http,mcp}'`. `sql/kernel/02_runtime_schema.sql:269` sets the default to `'{cli,http,mcp,web,tui,desktop-slint,a2ui,rex}'`.
- Section 5.3 returns `schema_version` `'3.0'` from `runtime.discover_surface()`. `sql/kernel/02_runtime_schema.sql:510` returns `'3.2'` (per `0519` Section 4.1).
- Section 5.4 lists 18 rows in `runtime.error_catalog`. `sql/kernel/02_runtime_schema.sql:413-436` seeds 20 rows, adding `23P01` (`TEMPORAL_OVERLAP_VIOLATION`) and `23502` (`NOT_NULL_VIOLATION`).

## docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md

- Section 6.5 specifies a three-parameter `runtime.ensure_ledger_partition(p_parent, p_from, p_to)`. `sql/kernel/02_runtime_schema.sql:649-655` and `crates/forma/src/codegen_sql.rs:324` use five parameters including `p_leaf_schema` and `p_leaf_table`.
- Section 6.5 partitions `runtime.command_idempotency` by `created_at` and probes `created_at >= clock_timestamp() - interval '7 days'`. `crates/forma/src/codegen_sql.rs:518,547` probes and conflicts on UTC `bucket_day` (per `0516` Section 4.1).
- Section 4.5 lists `FOREIGN KEY ... PERIOD` as a generated PG 19 feature. `crates/forma/src/codegen_sql.rs` emits `WITHOUT OVERLAPS` but emits no `FOREIGN KEY ... PERIOD` syntax.
- Section 6.1 and Section 6.2 show `work_item` with `primary_key = ["tenant_id", "work_item_id"]`, monthly ledger partitions, and `WorkItemSlice.work_item_id`. `forma/ledgerdesk/models/work_item.toml:1-32` uses dual-key `aggregate_head = true` (`internal_id` + `public_id` + `app_instance_id`) and yearly ledger partitions.

## docs/05-architecture/0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md

- Section 4.1, Section 6.1, and Section 6.5 specify `pgaaf auth {login,logout,status}`, `pgaaf config`, `pgaaf surface refresh`, PKCE/Device/M2M login, and OS `keyring` storage. `crates/bin/cli/src/main.rs:66-109` omits those subcommands and uses `MemoryTokenStore` (deferred in `0517` Section 4.2).
- Section 4.5 and Section 6.5 require dynamic `clap` domain subcommands (`pgaaf <schema> <proc>`), `--after-token`, `--no-causal`, and `--input -`. `crates/bin/cli/src/main.rs:20-109` exposes only static `pgaaf run <contract_id>` and `--causal-token`.
- Section 6.2 states `POST /v3/commands/{contract_id}` returns `200 OK` or `202` for `is_task`. `crates/surfaces/http/src/router.rs:165-169` returns `201 CREATED` for new commands, `200 OK` for replays, and never returns `202`.
- Section 6.3 specifies `rmcp` and MCP Tasks support in `crates/surfaces/mcp`. `crates/surfaces/mcp/src/lib.rs:48,168-180` uses a custom pure-Rust JSON-RPC server (per `0517` Section 4.1) without MCP Tasks methods.
- Section 6.4 places `LedgerDesk` under `examples/ledgerdesk/` with `work_item_id`, `desk.work_status`, `assignee_id`, `reserved_during`, and one event. Actual `forma/ledgerdesk/models/work_item.toml` uses `id`/`public_id`, `status text`, `assignee text`, `valid_during`, and two events (`work_item_created`, `work_item_assigned`).
- Section 6.5 limits `crates/bin/cli` to `foundation` and `surfaces/{cli,tui}`. `crates/bin/cli/Cargo.toml:9,12` also depends on `pgaaf-core-axioms` and `pgaaf-surface-rex`.

## docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md

- Section 2.1, Section 3, and Section 5 state that `crates/surfaces/{web,tui}` depend only on `crates/foundation`. `crates/surfaces/web/Cargo.toml:11` and `crates/surfaces/tui/Cargo.toml:10` also depend directly on `pgaaf-core-axioms`.
- Section 2.1 states `crates/surfaces/web` consumes `discover_surface('web', 3, 'all')` at minor version `3.1`. `sql/kernel/02_runtime_schema.sql:510` returns `schema_version` `'3.2'` (per `0519` Section 4.1).

## docs/05-architecture/0514-two-tier-pg19-harness-and-axiom-falsification-ci.md

- Section 6 states `.github/workflows/ci.yml` runs two jobs (`a8-headless-ci` and `gui-slint-lane`). `.github/workflows/ci.yml:113-150` adds a third job (`optional-seams-lane`).
- Section 6 omits `forma check --drift`, per-surface crate tests, and `wave1_surfaces`, `wave2_surfaces`, and `wave3_surfaces` from the `a8-headless-ci` summary. `.github/workflows/ci.yml:30-72` runs all of those steps.
- Section 6 describes `gui-slint-lane` as running only `cargo clippy`. `.github/workflows/ci.yml:106-111` also runs `cargo test --package pgaaf-surface-desktop-slint` and workspace `cargo-deny`.

## docs/05-architecture/0515-alignment-and-reconciliation-decisions.md

- Section 4.1 limits retained READMEs to root plus six deep modules (`sql/kernel`, `infra/pg19-harness`, `core-axioms`, `strata`, `decisions/ledgerdesk`, `conformance`). The repository retains 16 `README.md` files, including `crates/forma/README.md`, parent index READMEs, and nested `src/README.md` files.
- Section 4.5 names the helpers `build_clean_pool` in `strata` and `ensure_tenant_rls` in `sql/kernel`. Actual symbols are `build_pool` (`crates/strata/src/lib.rs:124`) and `runtime.ensure_tenant_instance_rls` (`sql/kernel/02_runtime_schema.sql:169`).
- Section 6 states `static_dag_and_purity` passes 5 of 5 tests. `crates/conformance/tests/static_dag_and_purity.rs` contains 7 test functions.
- Section 10 Navigation omits a `Next` link to `0516-m2-forma-implementation-decisions.md`.

## docs/05-architecture/0516-m2-forma-implementation-decisions.md

- Section 6 states `dba-ops` maintains future daily `runtime.command_idempotency` partitions. `crates/bin/dba-ops/src/main.rs:25-39` implements `migrate apply`, `outbox replay`, `outbox skip`, `backfill`, and `repack`, with no partition maintenance command.
- Section 9 Navigation omits a `Next` link to `0517-m3-wave1-implementation-decisions.md`.

## docs/05-architecture/0517-m3-wave1-implementation-decisions.md

- Section 4.1 states `crates/surfaces/mcp` depends only on `pgaaf-foundation`, `serde`, and `serde_json`. `crates/surfaces/mcp/Cargo.toml:8,12,13` also depends on `pgaaf-core-axioms`, `tokio`, and `uuid`.
- Section 9 Navigation omits a `Next` link to `0518-m4-wave2-implementation-decisions.md`.

## docs/05-architecture/0518-m4-wave2-implementation-decisions.md

- Section 4.2 bumps `runtime.discover_surface` `schema_version` to `3.1`. `sql/kernel/02_runtime_schema.sql:510` returns `'3.2'` (per `0519` Section 4.1).
- Section 9 Navigation omits a `Next` link to `0519-m5-wave3-implementation-decisions.md`.

## docs/05-architecture/0519-m5-wave3-implementation-decisions.md

- Section 4.4 states `crates/surfaces/desktop-slint` default features enable `backend-winit`, `renderer-skia`, `renderer-software`, `wayland`, `x11`, and `fontconfig`. `crates/surfaces/desktop-slint/Cargo.toml:20-21` enables `std`, `backend-winit`, `renderer-skia`, `renderer-software`, `accessibility`, and `compat-1-2` (no explicit `wayland`, `x11`, or `fontconfig` features) and adds a direct `skia-safe` dependency.
- Section 5 states `deny.toml` defines `[[licenses.exceptions]]` for `slint`, `slint-build`, and `i-slint-core`. `deny.toml:16-70` defines 14 `[[licenses.exceptions]]` entries across 11 Slint crates plus `clipboard-win`, `error-code`, and `libfuzzer-sys`.

## docs/05-architecture/0598-index.md

- Frontmatter `related` stops at `docs/0517` and omits `docs/0518` and `docs/0519`.
- Section 2 Topic Index omits entries for `0518-m4-wave2-implementation-decisions.md` and `0519-m5-wave3-implementation-decisions.md`.
- Section 3 Glossary omits `CoalescedEventStream`, `WebSurfaceState` (`0518` Section 2), `A2uiSurfaceState`, and `RexSecretHygiene` (`0519` Section 2).
