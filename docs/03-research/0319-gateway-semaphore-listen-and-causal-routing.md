---
type: research
title: Gateway Connection Semaphore, Sharded LISTEN Coordinator, and Causal Routing
description: Primary-source design for PGaAF v3 gateway pooling, sharded LISTEN/NOTIFY coordination, failover-safe (TLI, LSN) causal routing, telemetry, and A3 ledger partitioning.
tags: [research, gateway, postgresql, pg19, rust, pooling, listen-notify, causal-routing, observability]
timestamp: 2026-12-14
provenance: agent
status: ratified
related: [docs/0301, docs/0307, docs/0316, docs/0317, docs/0398, docs/0502]
---

# Gateway Connection Semaphore, Sharded LISTEN Coordinator, and Causal Routing

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary and Primary-Source Nuances](#1-summary-and-primary-source-nuances)
- [2. Gateway Connection Semaphore and Recycling Safety](#2-gateway-connection-semaphore-and-recycling-safety)
  - [2.1. RecyclingMethod::Clean and Axum Cancellation Safety](#21-recyclingmethodclean-and-axum-cancellation-safety)
  - [2.2. Lazy min_idle = 0 and Idle TTL Eviction](#22-lazy-min_idle--0-and-idle-ttl-eviction)
  - [2.3. Physical-Connection Global Semaphore Across Per-App Pools](#23-physical-connection-global-semaphore-across-per-app-pools)
- [3. Sharded Rust Listener Coordinator](#3-sharded-rust-listener-coordinator)
  - [3.1. Dedicated Session Connection and Ref-Counted Lifecycle](#31-dedicated-session-connection-and-ref-counted-lifecycle)
  - [3.2. Coalesced Delta Buffer, Queue Monitoring, and Policy Eviction](#32-coalesced-delta-buffer-queue-monitoring-and-policy-eviction)
- [4. Failover-Safe (TLI, LSN) Causal Routing](#4-failover-safe-tli-lsn-causal-routing)
  - [4.1. PG 19 WAIT FOR LSN and Timeline Source](#41-pg-19-wait-for-lsn-and-timeline-source)
  - [4.2. Connection Pinning, Timeline Fencing, and Circuit-Broken Fallback](#42-connection-pinning-timeline-fencing-and-circuit-broken-fallback)
- [5. Observability Contract and A3 Fact-Ledger Partitioning](#5-observability-contract-and-a3-fact-ledger-partitioning)
  - [5.1. W3C traceparent in application_name and OTel Metrics](#51-w3c-traceparent-in-application_name-and-otel-metrics)
  - [5.2. Declarative Range Partitioning for A3 Fact Ledgers](#52-declarative-range-partitioning-for-a3-fact-ledgers)
- [6. Primary Sources](#6-primary-sources)

</details>

---

## 1. Summary and Primary-Source Nuances

This research specification resolves [S-1002](https://linear.app/s-a-c/issue/S-1002/design-gateway-connection-semaphore-sharded-listen-coordinator-and-tli) against primary PostgreSQL 19, `deadpool-postgres`, `tokio-postgres`, W3C Trace Context, and OpenTelemetry sources. It builds directly on the ratified axioms in [0502-axiom-core-rejection-gate-and-workspace-dag.md](../05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md) (`A2`, `A3`, `A6`, `A7`, and `A8`).

Primary-source checking surfaced three concrete implementation rules that downstream tickets (`S-1003`, `S-1004`, and `S-1005`) MUST enforce:

1. **Partitioned `A3` statement triggers do not clone:** PostgreSQL clones `FOR EACH ROW` triggers to child partitions, not `FOR EACH STATEMENT` triggers. Every leaf partition MUST attach its own `BEFORE UPDATE OR DELETE OR TRUNCATE FOR EACH STATEMENT` trigger with `ENABLE ALWAYS TRIGGER`.
2. **`deadpool` has no built-in idle timeout:** `deadpool-postgres` starts lazily (`min_idle = 0` implicitly) and spawns zero background sweepers. Idle TTL eviction requires a periodic Tokio task calling `Pool::retain`.
3. **`pg_current_wal_lsn()` supersedes `0307` diagram:** Under `synchronous_commit = on`, gateways MUST call `pg_current_wal_lsn()` (per `0502` `A6`), not `pg_current_wal_insert_lsn()` shown in the older [0307](../03-research/0307-pg19-server-only-relational-invariants.md) diagram.

## 2. Gateway Connection Semaphore and Recycling Safety

### 2.1. RecyclingMethod::Clean and Axum Cancellation Safety

`deadpool-postgres` defaults to `RecyclingMethod::Fast`, which checks `Client::is_closed()` only and runs zero SQL cleanup ([deadpool-postgres docs](https://docs.rs/deadpool-postgres/latest/deadpool_postgres/enum.RecyclingMethod.html)). Per `0502` `A2`, `crates/strata` MUST enforce `RecyclingMethod::Clean`.

`RecyclingMethod::Clean` executes the following cleanup script via `simple_query` while keeping the prepared statement cache intact (it intentionally omits `DEALLOCATE ALL` and `DISCARD PLANS` from `DISCARD ALL`):

```sql
CLOSE ALL;
SET SESSION AUTHORIZATION DEFAULT;
RESET ALL;
UNLISTEN *;
SELECT pg_advisory_unlock_all();
DISCARD TEMP;
DISCARD SEQUENCES;
```

When Axum cancels an in-flight HTTP request mid-transaction, `tokio_postgres::Transaction::drop` queues an unawaited `ROLLBACK` on the background `Connection` task ([tokio-postgres Transaction](https://docs.rs/tokio-postgres/latest/tokio_postgres/struct.Transaction.html), [transaction.rs](https://github.com/rust-postgres/rust-postgres/blob/master/tokio-postgres/src/transaction.rs)). If the connection remains in an aborted `25P02` state, `RecyclingMethod::Clean` fails immediately and `deadpool` discards that physical connection. Because individual statements in `Clean` can succeed inside a non-aborted raw transaction block, `crates/strata` MUST forbid raw `BEGIN` strings and wrap every transaction in `tokio_postgres::Transaction`.

### 2.2. Lazy min_idle = 0 and Idle TTL Eviction

`deadpool::managed::Pool::builder(manager).max_size(k).build()` opens zero initial connections (`min_idle = 0` implicitly). Because `deadpool` provides no `idle_timeout` setting, `crates/strata` MUST run a background Tokio sweeper invoking `Pool::retain` ([deadpool Pool::retain](https://docs.rs/deadpool/latest/deadpool/managed/struct.Pool.html#method.retain), [Metrics](https://docs.rs/deadpool/latest/deadpool/managed/struct.Metrics.html)):

```rust
pool.retain(|_, metrics| {
    metrics.last_used() < idle_ttl && metrics.age() < max_lifetime
});
```

Recommended production defaults per gateway pod: `idle_ttl = 60s`, `max_lifetime = 30m`, sweeper interval `15s`, and `wait` timeout `500ms`.

### 2.3. Physical-Connection Global Semaphore Across Per-App Pools

To bound total PostgreSQL 19 backends across `M` per-app `deadpool_postgres::Pool` instances (`N` pods x `M` apps <= cluster `max_connections`), `crates/strata` MUST use a **Physical-Connection-Scoped `BoundedManager`** backed by a pod-wide `Arc<tokio::sync::Semaphore>` (`C_global` permits):

1. `BoundedManager::create()` calls `global_sem.try_acquire_owned()` first.
2. On permit exhaustion, `BoundedManager` triggers **on-demand cross-pool LRU idle eviction** (sweeping the oldest idle connections across all other per-app pools via `Pool::retain`) before awaiting `tokio::time::timeout(acquire_timeout, global_sem.acquire_owned())`.
3. The acquired `OwnedSemaphorePermit` lives inside the pooled connection wrapper and drops automatically when the physical connection closes or evicts.
4. Each per-app pool enforces `per_app_max_size <= C_global` (default `min(16, C_global / 2)`) so one hot app cannot starve sibling apps.
5. On timeout, the gateway fails closed with HTTP `503 Service Unavailable` and increments `pgaaf_pool_wait_ms` (`outcome = "timeout"`).

```mermaid
---
title: Physical-Connection Global Semaphore and RecyclingMethod::Clean Architecture
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#313244"
    primaryTextColor: "#cdd6f4"
    primaryBorderColor: "#89b4fa"
    lineColor: "#74c7ec"
    secondaryColor: "#45475a"
    secondaryTextColor: "#cdd6f4"
    secondaryBorderColor: "#cba6f7"
    tertiaryColor: "#181825"
    tertiaryTextColor: "#cdd6f4"
    tertiaryBorderColor: "#94e2d5"
    mainBkg: "#313244"
    secondBkg: "#45475a"
    tertiaryBkg: "#181825"
    textColor: "#cdd6f4"
    nodeTextColor: "#cdd6f4"
    nodeBorder: "#89b4fa"
    clusterBkg: "#181825"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
flowchart LR
    REQ["Axum Request (app_db)"] --> POOL["Per-App deadpool Pool (min_idle = 0)"]
    POOL -- "Idle Hit" --> CLEAN["RecyclingMethod::Clean (Discard on Error)"]
    POOL -- "Pool Miss" --> TRY["global_sem.try_acquire_owned()"]
    TRY -- "Permit Free" --> CONN["Open PG 19 Backend + Store Permit"]
    TRY -- "Saturated" --> EVICT["Cross-Pool LRU Idle Eviction (Pool::retain)"]
    EVICT --> AWAIT["Bounded acquire_owned(500ms)"]
    AWAIT -- "Acquired" --> CONN
    AWAIT -- "Timeout" --> E503["Fail Closed: HTTP 503"]
    CLEAN --> TX["tokio_postgres::Transaction + set_config(..., true)"]
    CONN --> TX
```

Diagram summary: A pod-wide physical-connection semaphore with on-demand cross-pool idle eviction caps total PG 19 backends while `RecyclingMethod::Clean` discards unclean connections.

## 3. Sharded Rust Listener Coordinator

### 3.1. Dedicated Session Connection and Ref-Counted Lifecycle

`LISTEN` MUST NEVER execute on a `deadpool` pooled connection because `RecyclingMethod::Clean` runs `UNLISTEN *`. Instead, the **Sharded Rust Listener Coordinator** opens dedicated session-mode `tokio_postgres::connect()` connections from a separate listener budget outside `C_global`.

In `tokio-postgres`, spawning `connection` directly discards notifications. Each shard task MUST drive `connection.poll_message(cx)` via `futures_util::stream::poll_fn` and handle `AsyncMessage::Notification(n)` ([Connection::poll_message](https://docs.rs/tokio-postgres/latest/tokio_postgres/struct.Connection.html#method.poll_message), [AsyncMessage](https://docs.rs/tokio-postgres/latest/tokio_postgres/enum.AsyncMessage.html)).

Channel subscriptions use reference counting per `(app_db, channel)`:

- **Transition `0 -> 1`:** Open or reuse the shard's dedicated PG 19 connection and execute `LISTEN <quoted_channel>`.
- **Transition `1 -> 0`:** Start a `30s` grace timer. If subscriber count stays `0` at expiry, execute `UNLISTEN <quoted_channel>`. Close the dedicated connection once the shard holds zero active channels.
- **Disconnect recovery:** On stream error or EOF, broadcast a resync event to active subscribers. Reconnect with exponential backoff plus jitter only while subscriber count remains positive.

### 3.2. Coalesced Delta Buffer, Queue Monitoring, and Policy Eviction

PostgreSQL limits `NOTIFY` payloads to strictly under **8,000 bytes** in the default build ([PostgreSQL NOTIFY](https://www.postgresql.org/docs/current/sql-notify.html)). Commit routines MUST emit compact wakeup hints `(entity_key, fact_seq, lsn)` only. The coordinator buffers recent hints in a bounded per-channel ring buffer and coalesces rapid bursts so clients fetch incremental deltas via `WHERE fact_seq > $cursor`.

The cluster-wide notification queue (`pg_notify/`) can grow up to roughly 8 GB and stalls if any listener sits idle in transaction ([PostgreSQL Functions](https://www.postgresql.org/docs/current/functions-admin.html), [notify_buffers](https://www.postgresql.org/docs/current/runtime-config-resource.html)). Reaching `1.0` fails subsequent `COMMIT` statements with `SQLSTATE 54000`. The coordinator MUST:

1. Never open transactions on listener connections and set `idle_in_transaction_session_timeout = '5s'`.
2. Poll `SELECT pg_notification_queue_usage()` (`float8` in `0.0..1.0`) every `10s`, export `pgaaf_notify_queue_usage_ratio`, alert warning at `>= 0.25`, and alert critical at `>= 0.50`.
3. Store `(principal_id, subscribed_policy_epoch, CancellationToken)` per active subscriber. When `principal_policy_epoch` increments on role revocation (delivered on control channel `pgaaf_policy_epoch`), immediately cancel every matching stream with `subscribed_policy_epoch < new_epoch` before delivering further deltas.

```mermaid
---
title: Sharded Listener Coordinator, Coalesced Wakeups, and Policy Epoch Eviction
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#313244"
    primaryTextColor: "#cdd6f4"
    primaryBorderColor: "#89b4fa"
    lineColor: "#74c7ec"
    secondaryColor: "#45475a"
    secondaryTextColor: "#cdd6f4"
    secondaryBorderColor: "#cba6f7"
    tertiaryColor: "#181825"
    tertiaryTextColor: "#cdd6f4"
    tertiaryBorderColor: "#94e2d5"
    mainBkg: "#313244"
    secondBkg: "#45475a"
    tertiaryBkg: "#181825"
    textColor: "#cdd6f4"
    nodeTextColor: "#cdd6f4"
    nodeBorder: "#89b4fa"
    clusterBkg: "#181825"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
flowchart TB
    PG["PG 19 Primary NOTIFY (< 8 KB Hint)"] --> SHARD["Shard Task: poll_message(cx) (Dedicated Conn)"]
    SHARD --> DISP{"Channel Type?"}
    DISP -- "pgaaf_policy_epoch" --> EVICT["Cancel Subscribers: epoch < new_epoch"]
    DISP -- "Domain Wakeup" --> RING["Coalesced Ring Buffer (entity_key, fact_seq, lsn)"]
    RING --> SUB["Active SSE / WS Subscribers (ref_count > 0)"]
    SUB --> DELTA["Client Refetch: WHERE fact_seq > $cursor"]
    MON["10s Poller: pg_notification_queue_usage()"] --> GAUGE["pgaaf_notify_queue_usage_ratio (Warn 0.25 / Crit 0.50)"]
```

Diagram summary: Dedicated shard tasks poll `AsyncMessage::Notification`, evict revoked principals via `principal_policy_epoch`, coalesce domain wakeups into cursor deltas, and monitor queue usage.

## 4. Failover-Safe (TLI, LSN) Causal Routing

### 4.1. PG 19 WAIT FOR LSN and Timeline Source

PostgreSQL 19 supports top-level causal replay waits ([PostgreSQL WAIT](https://www.postgresql.org/docs/devel/sql-wait.html)):

```sql
WAIT FOR LSN '0/16B3748' WITH (MODE 'standby_replay', TIMEOUT '250ms', NO_THROW);
```

Primary-source constraints enforced by `crates/strata`:

- **Return statuses under `NO_THROW`:** `'success'`, `'timeout'`, or `'not in recovery'` (returned on a primary or after standby promotion). Omitting `TIMEOUT` waits forever.
- **Protocol constraints:** PG 19 forbids `WAIT FOR LSN` inside functions, inside `DO` blocks, after an active snapshot, or with `$1` bind parameters. Gateways MUST execute it via `Client::simple_query()`.
- **Post-commit token capture:** Under `synchronous_commit = on`, capture `lsn` in a separate post-`COMMIT` statement via `pg_current_wal_lsn()` ([PostgreSQL Admin Functions](https://www.postgresql.org/docs/current/functions-admin.html)). Capture `timeline_id` (`integer`) from `pg_control_checkpoint().timeline_id` using least-privilege `GRANT EXECUTE ON FUNCTION pg_control_checkpoint() TO <gateway_role>;` rather than broad `pg_monitor` membership ([Predefined Roles](https://www.postgresql.org/docs/current/predefined-roles.html)).

### 4.2. Connection Pinning, Timeline Fencing, and Circuit-Broken Fallback

Every causal read carrying `(client_tli, client_lsn)` executes six strict steps:

1. **Typed `PgLsn` check:** Parse `client_tli` as `u32` and check `client_lsn` against `^[0-9A-Fa-f]{1,8}/[0-9A-Fa-f]{1,8}$`, normalizing to `u64` before formatting `{:X}/{:X}`. Reject malformed inputs with HTTP `400`.
2. **Timeline fencing:** Compare `client_tli` against the cached standby `server_tli`. On `client_tli != server_tli`, NEVER compare raw LSNs across timelines. Route fail-closed to primary (or return a causal resync directive if `client_tli > primary_tli`).
3. **Standby wait-slot cap:** Acquire a permit from `standby_wait_sem` (capped at `50%` of standby pool size) before waiting so lag spikes cannot starve non-causal reads.
4. **Pinned `simple_query`:** Borrow one `deadpool_postgres::Object` from the standby pool and execute `Client::simple_query("WAIT FOR LSN ...")` followed immediately by the read transaction on that exact connection.
5. **Outcome handling:** Proceed with the read on `'success'` or `'not in recovery'` (refreshing node role metadata on `'not in recovery'`).
6. **Circuit-broken primary fallback:** On `'timeout'` or `standby_wait_sem` saturation, fall back to primary only if the primary fallback circuit breaker allows a token. When exhausted, return HTTP `503 Service Unavailable` with `Retry-After: 1` instead of saturating the primary.

```mermaid
---
title: Failover-Safe (TLI, LSN) Causal Read Sequence with Circuit Breaker
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#313244"
    primaryTextColor: "#cdd6f4"
    primaryBorderColor: "#89b4fa"
    lineColor: "#74c7ec"
    secondaryColor: "#45475a"
    secondaryTextColor: "#cdd6f4"
    secondaryBorderColor: "#cba6f7"
    tertiaryColor: "#181825"
    tertiaryTextColor: "#cdd6f4"
    tertiaryBorderColor: "#94e2d5"
    mainBkg: "#313244"
    secondBkg: "#45475a"
    tertiaryBkg: "#181825"
    textColor: "#cdd6f4"
    nodeTextColor: "#cdd6f4"
    nodeBorder: "#89b4fa"
    clusterBkg: "#181825"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
sequenceDiagram
    participant C as Client
    participant GW as Rust Gateway
    participant S as PG 19 Standby
    participant P as PG 19 Primary
    C->>GW: Read (X-Pg-After-Token: TLI, LSN)
    GW->>GW: Parse PgLsn + Check client_tli == standby_tli
    alt TLI Mismatch
        GW->>P: Fail-Closed Primary Route / Resync Check
        P-->>GW: Rows or Resync Directive
    else TLI Match
        GW->>GW: Try standby_wait_sem (<= 50% standby pool)
        GW->>S: Pinned Client::simple_query(WAIT FOR LSN ... TIMEOUT 250ms NO_THROW)
        alt success or not in recovery
            S-->>GW: Status OK
            GW->>S: Same Connection: BEGIN + set_config(..., true) + SELECT
            S-->>GW: Snapshot Rows
        else timeout or slot exhausted
            alt Primary Fallback Breaker Closed
                GW->>P: Capped Primary Fallback Read
                P-->>GW: Snapshot Rows
            else Breaker Open
                GW-->>C: HTTP 503 Service Unavailable + Retry-After
            end
        end
    end
```

Diagram summary: Gateways check typed `PgLsn` and `timeline_id` first, pin `WAIT FOR LSN` and the read to one standby connection, and shed excess lag load with `503 Retry-After`.

## 5. Observability Contract and A3 Fact-Ledger Partitioning

### 5.1. W3C traceparent in application_name and OTel Metrics

W3C Trace Context v00 `traceparent` (`00-<32hex>-<16hex>-<2hex>`) is always **55 ASCII bytes** ([W3C Trace Context](https://www.w3.org/TR/trace-context/#traceparent-header)). PostgreSQL `application_name` accepts up to `NAMEDATALEN - 1` (**63 bytes** in standard builds) before silent truncation ([PostgreSQL application_name](https://www.postgresql.org/docs/current/runtime-config-logging.html#GUC-APPLICATION-NAME)).

Encoding `pgaaf:` (6 bytes) + `traceparent` (55 bytes) = **61 bytes**, fitting inside `application_name` with zero truncation. Gateways MUST set it transaction-locally via `SELECT set_config('application_name', $1, true)` inside every pooled transaction so `pg_stat_activity` and slow-query logs correlate directly to distributed traces without leaking across requests.

Required Prometheus and OpenTelemetry metrics ([OTel Database Metrics](https://opentelemetry.io/docs/specs/semconv/database/database-metrics/)) use strictly low-cardinality labels (never `tenant_id`, `principal_id`, `lsn`, or `trace_id`):

| Metric Name (Prometheus `pgaaf_` Prefix) | Type | Unit | Bounded Labels | Histogram Buckets |
| --- | --- | --- | --- | --- |
| `wait_for_lsn_outcome_total` (`pgaaf_wait_for_lsn_outcome_total`) | Counter | `{event}` | `outcome` (`success`, `timeout`, `not_in_recovery`, `tli_mismatch`, `fallback_503`, `slot_exhausted`), `role` | None |
| `pool_wait_ms` (`pgaaf_pool_wait_ms`) | Histogram | `ms` | `pool_role` (`primary`, `standby`), `outcome` (`acquired`, `timeout`, `evicted_retry`) | `[0.5, 1, 2.5, 5, 10, 25, 50, 100, 250, 500, 1000, 5000]` |
| `notify_queue_usage_ratio` (`pgaaf_notify_queue_usage_ratio`) | Gauge | `1` (`0.0..1.0`) | `cluster` (`primary`) | None |
| `outbox_lag_seconds` (`pgaaf_outbox_lag_seconds`) | Histogram | `s` | `app_db` (deployed app slug), `state` (`pending`, `in_flight`, `dlq`) | `[0.01, 0.05, 0.1, 0.5, 1, 5, 15, 60, 300]` |

### 5.2. Declarative Range Partitioning for A3 Fact Ledgers

Unbounded `A3` immutable fact ledgers MUST use PostgreSQL 19 declarative `PARTITION BY RANGE (recorded_at)` (monthly or weekly partitions):

1. **Primary Key partition-key rule:** PostgreSQL requires every `PRIMARY KEY` and `UNIQUE` constraint on a partitioned table to include all partition key columns (for example, `PRIMARY KEY (tenant_id, fact_seq, recorded_at)`) ([PostgreSQL Partitioning](https://www.postgresql.org/docs/current/ddl-partitioning.html)).
2. **Per-partition `ENABLE ALWAYS TRIGGER` rule:** PostgreSQL clones `FOR EACH ROW` triggers to child partitions, NOT `FOR EACH STATEMENT` triggers ([PostgreSQL CREATE TRIGGER](https://www.postgresql.org/docs/current/sql-createtrigger.html), [ALTER TABLE](https://www.postgresql.org/docs/current/sql-altertable.html)). Because `TRUNCATE` triggers MUST be `FOR EACH STATEMENT`, `crates/forma` (`S-1004`) and partition-rotation tasks MUST attach `BEFORE UPDATE OR DELETE OR TRUNCATE FOR EACH STATEMENT` + `ENABLE ALWAYS TRIGGER` to **both** the parent partitioned table **and** every leaf partition on creation. `S-1003` CI MUST assert `pg_trigger` coverage over every `pg_class` row with `relispartition = true`.
3. **Zero-DML archival via `DETACH PARTITION CONCURRENTLY`:** Rotate cold partitions with `ALTER TABLE <ledger> DETACH PARTITION <leaf> CONCURRENTLY;` (acquiring `SHARE UPDATE EXCLUSIVE`, never blocking live inserts). Because leaf-owned statement triggers survive `DETACH`, detached tables stay immutable during checksummed WORM archive export before final `DROP TABLE` by `pgaaf_migration_owner`.

## 6. Primary Sources

1. `deadpool-postgres` `RecyclingMethod` API: https://docs.rs/deadpool-postgres/latest/deadpool_postgres/enum.RecyclingMethod.html
2. `deadpool` `Pool::retain` & `Metrics` API: https://docs.rs/deadpool/latest/deadpool/managed/struct.Pool.html#method.retain and https://docs.rs/deadpool/latest/deadpool/managed/struct.Metrics.html
3. `tokio-postgres` `Transaction` & `Drop` implementation: https://docs.rs/tokio-postgres/latest/tokio_postgres/struct.Transaction.html and https://github.com/rust-postgres/rust-postgres/blob/master/tokio-postgres/src/transaction.rs
4. `tokio-postgres` `Connection::poll_message` & `AsyncMessage`: https://docs.rs/tokio-postgres/latest/tokio_postgres/struct.Connection.html#method.poll_message and https://docs.rs/tokio-postgres/latest/tokio_postgres/enum.AsyncMessage.html
5. PostgreSQL 19 `WAIT FOR LSN` reference: https://www.postgresql.org/docs/devel/sql-wait.html
6. PostgreSQL `DISCARD`, `NOTIFY`, Admin Functions, Predefined Roles, and `notify_buffers`: https://www.postgresql.org/docs/current/sql-discard.html, https://www.postgresql.org/docs/current/sql-notify.html, https://www.postgresql.org/docs/current/functions-admin.html, https://www.postgresql.org/docs/current/predefined-roles.html, and https://www.postgresql.org/docs/current/runtime-config-resource.html
7. PostgreSQL Table Partitioning, `CREATE TRIGGER`, and `ALTER TABLE`: https://www.postgresql.org/docs/current/ddl-partitioning.html, https://www.postgresql.org/docs/current/sql-createtrigger.html, and https://www.postgresql.org/docs/current/sql-altertable.html
8. W3C Trace Context (`traceparent`), PostgreSQL `application_name`, and OpenTelemetry Database Metrics: https://www.w3.org/TR/trace-context/#traceparent-header, https://www.postgresql.org/docs/current/runtime-config-logging.html#GUC-APPLICATION-NAME, and https://opentelemetry.io/docs/specs/semconv/database/database-metrics/
