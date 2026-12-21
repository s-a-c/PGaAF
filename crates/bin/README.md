# Binaries (`crates/bin`)

## Overview
Container directory grouping the executable binary crates for PGaAF v3: the zero-driver user CLI, the PostgreSQL 19 DBA operations CLI, and the multi-surface API gateway / outbox worker.

## Subdirectories & Boundaries
- `cli`: [./cli/README.md](./cli/README.md) - `pgaaf-bin-cli` zero-driver CLI, OAuth 2.1 login, MCP stdio proxy, Ratatui TUI launcher, and Rex integration.
- `dba-ops`: [./dba-ops/README.md](./dba-ops/README.md) - `pgaaf-bin-dba-ops` migration applier (disk packages and Atelier revisions), diff-driven expand/contract schema upgrades, rollbacks, and upgrade verification (`migrate upgrade|rollback|verify-upgrade`), epoch sync, backfill, `REPACK (CONCURRENTLY)`, outbox recovery, and partition management.
- `gateway`: [./gateway/README.md](./gateway/README.md) - `pgaaf-bin-gateway` combined HTTP/OpenAPI, MCP 2026-07-28, Web, and A2UI server plus FIFO outbox worker.
