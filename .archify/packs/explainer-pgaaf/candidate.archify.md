# PGaAF v3 Architecture: Pure Rust Decisions over a Hardened PostgreSQL 19 Kernel {#pgaaf-v3-architecture}

PGaAF v3 separates zero-I/O domain decisions from a fail-closed PostgreSQL 19 kernel, keeping all eight UI surfaces driver-free behind one gateway boundary.

- Every surface crate depends only on `pgaaf-foundation`, which adds `ConflictContext` and strict HTTP `409` disambiguation across Web, TUI, and Desktop-Slint.[](source:foundation-types)
- Three decision crates (`ledgerdesk`, `atelier`, `b3zl`) run pure `PureDecide::decide` logic without I/O, covering LedgerDesk, Atelier SQL AST projections, and cycle-free B3zl DAGs.[](source:ledgerdesk-decide)
- `MultiStandbyRing` fences causal reads with `WAIT FOR LSN NO_THROW`; eviction-first SSE backfill reuses `runtime.outbox` with live Rex OSC `7501`/`7577` panes.[](source:sse-backfill)
- Hybrid quotas (`P0013`), `KekRing` AEAD envelopes with online rotation, `A3` crypto-shredding (`P0016`), PITR drills, and `REPACK (CONCURRENTLY)` harden production ops.[](source:strata-crypto)

@answer scope="PGaAF v3 · 19 crates · PG 19 · HEAD b5a5464"
@meta locale=en style=editorial
@source core-axioms title="CausalToken timeline fencing" path=crates/core-axioms/src/lib.rs lines=128:145
@source foundation-types title="ConflictContext and ProblemDetails" path=crates/foundation/src/lib.rs lines=35:85
@source strata-pool title="BoundedManager pod connection cap" path=crates/strata/src/pool.rs lines=892:915
@source strata-router title="CausalReadRouter standby selection" path=crates/strata/src/lib.rs lines=821:895
@source strata-crypto title="KekRing and KekProvider" path=crates/strata/src/crypto.rs lines=130:200
@source gateway-backend title="PgGatewayBackend G-D-C execution" path=crates/bin/gateway/src/backend.rs lines=916:980
@source runtime-rls title="Composite FORCE RLS helper" path=sql/kernel/02_runtime_schema.sql lines=236:256
@source sse-backfill title="SECURITY DEFINER SSE backfill reader" path=sql/kernel/02_runtime_schema.sql lines=1776:1830
@source ledgerdesk-decide title="Pure CreateWorkItem decision" path=crates/decisions/ledgerdesk/src/lib.rs lines=45:95
@source static-dag title="Static DAG and purity checks" path=crates/conformance/tests/static_dag_and_purity.rs lines=25:60
@source dba-ops-cli title="dba-ops pitr, repack, tenant, and upgrade dispatch" path=crates/bin/dba-ops/src/lib.rs lines=1:80

## How do requests move from surfaces to PostgreSQL 19? {#request-path}

@architecture id=request-flow title="PGaAF v3 request and persistence path"
| client | Client & Agent | external |
| surfaces | Zero-Driver Surfaces | frontend | source:static-dag |
| gateway | Gateway, SSE & KekRing | backend | source:gateway-backend |
| decisions | Pure Decisions | backend | source:ledgerdesk-decide |
| strata | Strata & PG 19 Cluster | database | source:strata-pool |
| client > surfaces | HTTPS / CLI / Rex | emphasis |
| surfaces > gateway | SurfaceEnvelope | emphasis |
| gateway > decisions | PureDecide | emphasis |
| gateway > strata | G-D-C + backfill | emphasis |

@steps id=request-steps
| step-client | Client & Agent | Send a command with `Idempotency-Key`, a read with `X-Pg-After-Token`, or an SSE `Last-Event-ID`. | request-flow | client |
| step-surfaces | Zero-Driver Surfaces | Validate `SurfaceEnvelope`, render `P0009` conflict dialogs, and bridge live Rex OSC `7501`/`7577` panes. | request-flow | surfaces |
| step-gateway | Gateway, SSE & KekRing | Verify Ed25519 JWT, enforce write-rate buckets, unwrap DEKs via `KekRing`, and export `/metrics` plus OTLP. | request-flow | gateway |
| step-decisions | Pure Decisions | Evaluate domain invariants in memory and return facts, outbox intents, and proofs. | request-flow | decisions |
| step-strata | Strata & PG 19 Cluster | Commit under `FORCE RLS` and quotas on primary, or serve causal reads across `MultiStandbyRing`. | request-flow | strata |

## How do causal routing, conflict UX, and SSE backfill work? {#causal-routing}

Writes return `X-Pg-Commit-Token` with `(timeline_id, LSN)`. Reads pass `X-Pg-After-Token` to `MultiStandbyRing`, which checks `timeline_id` and runs `WAIT FOR LSN NO_THROW`. Saturated fallback traffic returns HTTP `503` with `Retry-After: 1`.

On `P0009` conflicts, commands fail fast with HTTP `409` and `ConflictContext`. All three SSE endpoints subscribe to evictions before querying `runtime.read_sse_backfill`.

@sequence id=causal-seq title="Causal write-then-read fence, conflict UX, and SSE backfill"
| actor cli | Client | external |
| actor gw | Gateway | backend | source:gateway-backend |
| actor pri | PG 19 Primary | database | source:runtime-rls |
| actor stb | Standby Ring | database | source:strata-router |
| phase | Write commit and conflict guard |
| cli | gw | POST command + Idempotency-Key | emphasis |
| gw | pri | set_config(app.*) + quota + commit | emphasis |
| pri | gw | receipt + (tli, LSN) \| P0009 | return |
| gw | cli | 200 Token \| 409 ConflictContext | return |
| phase | Multi-standby causal read |
| cli | gw | GET query + X-Pg-After-Token | emphasis |
| gw | stb | ring pick + tli + WAIT FOR LSN |
| stb | gw | rows + X-Pg-Observed-Token | return |
| gw | cli | 200 + X-Pgaaf-Read-Route | return |
| phase | SSE backfill and saturation |
| gw | pri | read_sse_backfill (1..=256) | dashed |
| gw | cli | 503 Retry-After: 1 \| event: resync | security |

@code id=causal-code source=core-axioms language=rust

## What hardened across M8.1, M9, M9.1, and M10? {#ops-hardening}

| Capability | Owning Crate & Command | Operational Contract |
| --- | --- | --- |
| Forma compat diff and self-upgrade | `pgaaf-forma` + `dba-ops migrate upgrade/rollback` | Verifies compatibility diffs, logs `apply/upgrade/rollback`, and bumps `schema_type_epoch` {good:M8.1} |
| Failover chaos and telemetry | `BoundedManager`, `MultiStandbyRing`, `TelemetrySink` | Quarantines stale timelines, sheds fallback with `503`, and exports `/metrics` plus OTLP {good:M9} |
| PITR drills and `REPACK (CONCURRENTLY)` | `dba-ops pitr <backup\|verify\|drill>` and `repack` | Native `pg_basebackup`, `pg_verifybackup`, `amcheck`, and `GRANT MAINTAIN` compaction {good:M9.1} |
| Hybrid quotas and `A3` crypto-shredding | `enforce_tenant_quota`, `crypto.rs`, `dba-ops tenant offboard` | Enforces `P0013` (`429`), shreds DEKs with immutable `A3` ledgers, and returns `P0016` (`410`) {good:M9.1} |
| `P0009` UX, SSE backfill, Rex, `KekRing` | `foundation`, `gateway`, `web`, `tui`, `desktop-slint`, `rex`, `dba-ops` | Strict `409` dialogs, `(TLI, LSN)` SSE replay, OSC `7501`/`7577` panes, and online `rotate-kek` {good:M10} |

## What does static code analysis measure across the 19 crates? {#code-metrics}

Archify analyzed 86 Rust source files across 24 Cargo targets at commit `b5a5464`. The run found zero parse errors, zero cycle errors, zero unbaselined warnings, and zero unmapped modules. Non-Rust files in the worktree (12 TypeScript and 14 Python files) are outside the Rust adapter scope.

```mermaid title="Largest Cargo targets by analyzed LOC (measured via Archify Rust code-analysis at HEAD b5a5464)"
xychart-beta horizontal
  x-axis ["pgaaf_forma", "bin_dba_ops", "pgaaf_strata", "bin_gateway", "surface_a2ui", "bin_cli", "surface_tui", "foundation"]
  y-axis "LOC" 0 --> 14000
  bar "Analyzed LOC" [12802, 7996, 7019, 5212, 3336, 3182, 3130, 2455]
```

@facts
| Analyzed Rust files | 86 files (0 parse errors) |
| Cargo targets and edges | 24 lib/bin targets · 48 directed edges |
| Structural findings | 0 errors · 0 unbaselined warnings (1 accepted) · 75 info · 0 off-diagram |
| Highest fan-in hubs | `pgaaf_core_axioms` (fan-in 17, 91% reach) · `pgaaf_foundation` (fan-in 11, 57% reach, accepted) |
| Top complexity signals | `router::handle_web_command` (CC 24, 133 lines) · `router::handle_web_events` (CC 24, 280 lines) · `ir_validate::validate_generic_command` (CC 23, 110 lines) |

## How are the 8 surfaces and 3 apps isolated? {#surface-isolation}

| Layer | Crates | Isolation boundary |
| --- | --- | --- |
| Server surfaces | `http`, `mcp`, `web`, `a2ui`, `rex` | Hosted by `pgaaf-bin-gateway`; zero PG drivers {good:Enforced} |
| Client surfaces | `cli`, `tui`, `desktop-slint` | Use `GatewayHttpClient`; `desktop-slint` stays in its own GUI lane |
| Pure decisions | `ledgerdesk`, `atelier`, `b3zl` | Depend only on `core-axioms` and `serde`; zero I/O {good:Axiom A4} |
| Kernel and ops | `strata`, `forma`, `bin-dba-ops` | Only layer holding `deadpool-postgres` and `KekRing` AEAD keys {caution:Privileged} |

@callout level=note title="Fail-closed safety and memory guarantees"
| 17 of 19 workspace crates enforce `#![forbid(unsafe_code)]`; `rex` and `desktop-slint` isolate `#[allow(unsafe_code)]` to env scrubbing and Slint FFI.
| `GatewayServer::start` checks compiled `FORMA_IR_SHA256` against `runtime.schema_migrations` before serving traffic.

## How to verify the architecture locally {#verify-architecture}

- [ ] Run the fast static and blocking Archify boundary gates (`--fast`).
- [ ] Run the isolated GUI Slint lane to preserve Axiom A8 headless separation.
- [ ] Run the live PG 19, Gate 5 seams, 3-node chaos, and PITR drill lanes.

```bash title="Run PGaAF v3 workspace verification lanes (7 lanes)"
./scripts/local-ci.sh --fast
./scripts/local-ci.sh --lane gui-slint
./scripts/local-ci.sh --lane pg19
./scripts/local-ci.sh --lane seams
./scripts/local-ci.sh --lane chaos
./scripts/local-ci.sh --lane pitr
```
