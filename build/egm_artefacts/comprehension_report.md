# Stage 6 — Comprehension Test Report

**Target:** `docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions.md` (FeatureRange: 1–206; DetailedRange: 207–275; zero external context)

### What this proposes

This document locks six architectural decisions (`q1`–`q6`, `ADR-059`–`ADR-063`) for Milestone `M9` (Wave 7) to harden production operations, multi-standby failover, partitioning, and observability. In `crates/strata`, it adds a `BoundedManager` pool seam (pod-wide global semaphore, cross-pool LRU idle eviction, `Pool::retain` TTL sweeper, multi-standby ring, `standby_wait_sem` cap, `pg_notification_queue_usage()` poller, and a `503 Retry-After: 1` primary-fallback circuit breaker) alongside a pure-Rust `TelemetrySink` (in-process Prometheus `0.0.4` `/metrics` admin listener plus OTLP/HTTP JSON trace export via `opentelemetry-otlp` over `reqwest-rustls`). In `crates/bin/dba-ops`, it adds least-privilege PostgreSQL 19 introspection (`dba-ops inspect <statements|bloat|integrity>` as `pgaaf_direct_operator` over mTLS) and Core partition management (`dba-ops partition <rollover|detach|status>` with an opt-in, fail-closed `--partman-adapter` for optional `seam_partman`). To verify these seams, it adds a dedicated 3-node Docker Compose chaos overlay (`docker-compose.chaos.yml`) and `--lane chaos` CI job testing live `pg_promote()` timeline fencing and `503` pool saturation across `desk`, `atelier`, and `b3zl` on all seven headless surfaces.

### How the existing system works, per this document

The existing system is a 19-crate Rust workspace hosting three live applications (`desk`, `atelier`, `b3zl`) across eight surfaces (seven headless surfaces—`cli`, `http`, `mcp`, `web`, `tui`, `a2ui`, `rex`—and one GUI surface, `desktop-slint`, isolated in `gui-slint-lane`), tested against a shared 2-node PostgreSQL 19 harness. Currently, `crates/strata` provides `EpochAwareManager`, `StrataPool`, `build_epoch_pool`, `format_wait_for_lsn`, `format_application_name`, and `OutboxFifoWorker`, while `crates/bin/gateway` accepts only a single `PGAAF_STANDBY_DSN` and exports neither Prometheus metrics nor OTLP traces. The database kernel (`sql/kernel/01_roles_and_extensions.sql`) already installs `pg_stat_statements`, `pg_trgm`, `pgstattuple`, and `amcheck` and grants introspection privileges solely to `pgaaf_direct_operator`, while `sql/seams/04_pg_partman_a3_seam.sql` isolates optional `pg_partman` into `partman` and `seam_partman`. `crates/bin/dba-ops` currently implements `migrate`, `epoch-sync`, `backfill`, `repack`, `outbox`, and `idempotency ensure-partitions`, and `deny.toml` enforces permissive licenses while banning `libpq-sys`, `pq-sys`, `libdbus-sys`, and `openssl-sys`.

---

### Comprehension Findings

1. **[Major]** Unlinked internal doc IDs (`0319`, `0331`, `0514`, `0528`) without relative links or inline summaries (especially the four `0319` §5.1 metric names/labels/buckets).
2. **[Major]** Project-specific terms (`A3` Fact Ledger, Gate 5, `pgaaf_migration_owner`, `OutboxFifoWorker`) used without inline definitions or links to `GLOSSARY.md`.
3. **[Major]** `BoundedManager` locking contradiction ("lock-free" in §10.1 vs registry lock in §4.5/§7) and missing numeric budgets for `standby_wait_sem`, circuit breaker, and queue poller threshold actions.
4. **[Major]** Unclear integration between new `BoundedManager`/`StrataCluster` and existing `EpochAwareManager`/`PGAAF_STANDBY_DSN` + causal `token` type and auto-primary-routing vs `ERR_STANDBY_TIMELINE_FENCED`.
5. **[Nit]** Missing `10.` prefix on `## Detailed Implementation Plan` heading vs TOC.
6. **[Nit]** Minor unexplained workflow/env notations (`q1`–`q6` vs `Q1`–`Q5`, `OTEL_EXPORTER_OTLP_ENDPOINT`, `$OPERATOR_DSN`).
