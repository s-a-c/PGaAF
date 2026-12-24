# Binaries (`crates/bin`)

## Overview
Groups the three Composition Binary crates for PGaAF v3: the zero-driver user CLI, the PostgreSQL 19 operator CLI, and the multi-surface Gateway and Event Outbox worker.

## Subdirectories & Boundaries
- `cli`: [./cli/README.md](./cli/README.md) - `pgaaf-bin-cli` zero-driver CLI, OAuth 2.1 login, MCP stdio proxy, Ratatui TUI launcher, and RexLivePane streaming.
- `dba-ops`: [./dba-ops/README.md](./dba-ops/README.md) - `pgaaf-bin-dba-ops` (`dba-ops`) migrations, Atelier deployments, expand-contract upgrades, Direct Operator Introspection, partition rollover, PITR Verification Drills, `REPACK (CONCURRENTLY)`, tenant offboarding, and KekRing rotation.
- `gateway`: [./gateway/README.md](./gateway/README.md) - `pgaaf-bin-gateway` HTTP/OpenAPI, MCP 2026-07-28, Web, A2UI, and SSE server plus Event Outbox worker, `TelemetrySink`, and `KekRing` envelope support.
