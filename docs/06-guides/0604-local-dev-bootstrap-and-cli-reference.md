---
type: playbook
title: Local Dev Bootstrap and CLI Reference
description: Reference for Homebrew PostgreSQL 19 vs Docker Compose setup and flags for forma new, pgaaf init, and dba-ops dev-bootstrap.
tags: [guides, reference, cli, forma, dba-ops, pg19, dx1]
timestamp: 2026-12-27
provenance: agent
status: stable
related: [docs/0502, docs/0508, docs/0561, docs/0564, docs/0601, docs/0602, docs/0608, docs/0698]
---

# Local Dev Bootstrap and CLI Reference

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Local PostgreSQL 19 Options](#1-local-postgresql-19-options)
- [2. Non-Superuser Roles and Security Defaults](#2-non-superuser-roles-and-security-defaults)
- [3. forma new Flags](#3-forma-new-flags)
- [4. pgaaf init Flags](#4-pgaaf-init-flags)
- [5. dba-ops dev-bootstrap Flags](#5-dba-ops-dev-bootstrap-flags)
- [6. pgaaf completions Flags](#6-pgaaf-completions-flags)
- [7. Navigation](#7-navigation)

</details>

---

## 1. Local PostgreSQL 19 Options

Choose one loopback PostgreSQL 19 target for local work:

| Target | Default Endpoint | Start Command | Best For |
| --- | --- | --- | --- |
| Homebrew `postgresql@19` | `127.0.0.1:5432` | `brew services start postgresql@19` | Fast Tier 1 local iteration |
| Docker Compose harness | `127.0.0.1:55432` (primary), `55433` (standby) | `docker compose -f infra/pg19-harness/docker-compose.yml up -d --wait` | Full Tier 1 and Tier 2 parity with `plpgsql_check` |

Always run `dba-ops dev-bootstrap --admin-dsn <DSN> --check-only` first to confirm PostgreSQL 19 and all six Core extensions (`btree_gist`, `plpgsql_check`, `pg_stat_statements`, `pg_trgm`, `pgstattuple`, `amcheck`).

## 2. Non-Superuser Roles and Security Defaults

`dba-ops dev-bootstrap` enforces these defaults:

- **Loopback only by default:** Non-loopback `--admin-dsn` hosts fail closed unless `--allow-remote-mtls` passes `sslmode=verify-full` and client certificates.
- **No password output:** Generated passwords never print to stdout or stderr. Pass `--env-out <FILE>` to store them with mode `0600`.
- **Least-privilege roles:** `pgaaf_gateway_role`, `pgaaf_outbox_worker`, `pgaaf_direct_operator`, and the dev migrator login are all `NOSUPERUSER NOBYPASSRLS`.
- **Idempotent reruns:** Re-running `dba-ops dev-bootstrap` skips app bundles already recorded in `runtime.schema_migrations`.

## 3. forma new Flags

```sh
forma new <app> [--schema <schema>] [--entity <entity>] [--template minimal|temporal] [--out-dir <dir>] [--rust-crate <path>] [--force] [--dry-run] [--json]
```

| Flag | Default | Purpose |
| --- | --- | --- |
| `<app>` | required | Lowercase ASCII snake_case application name. |
| `--schema` | `<app>` | Target PostgreSQL 19 schema. Rejects reserved kernel schemas. |
| `--entity` | `item` | Primary aggregate head table name. |
| `--template` | `minimal` | `minimal` (CRUD + ledger) or `temporal` (adds `WITHOUT OVERLAPS`). |
| `--out-dir` | `forma` | Parent directory where the CLI writes `<app>/`. |
| `--rust-crate` | `crates/decisions/<app>` | Rust crate path written to `forma.toml`. |
| `--force` | false | Allow overwriting existing generated files. |
| `--dry-run` | false | Confirm and render in memory without writing files. |
| `--json` | false | Print the full JSON result object. |

## 4. pgaaf init Flags

```sh
pgaaf init [app] [--schema <schema>] [--entity <entity>] [--template minimal|temporal] [--out-dir <dir>] [--rust-crate <path>] [--gateway-url <url>] [--probe-gateway] [--force] [--dry-run]
```

`pgaaf init` (canonical binary name `pgaaf`, compatibility alias `pgaaf-bin-cli`) links driver-free `pgaaf-forma` directly (zero PostgreSQL drivers). It loads `<state_dir>/config.json` fail-closed and exits `65` on malformed JSON.

| Flag | Default | Purpose |
| --- | --- | --- |
| `[app]` | none | Optional consumer app name to scaffold under `<out-dir>/<app>`. |
| `--schema` | `<app>` | Target PostgreSQL 19 schema. Rejects reserved kernel schemas. |
| `--entity` | `item` | Primary aggregate head table name. |
| `--rust-crate` | `crates/decisions/<app>` | Rust crate path written to `forma.toml`. |
| `--gateway-url` | `--gateway` or `http://127.0.0.1:8080` | Gateway URL saved to the active CLI profile. |
| `--probe-gateway` | false | Probe `GET <gateway>/healthz`, `GET <gateway>/readyz`, and `GET <gateway>/v3/surface?surface=cli&tier=core` with a 3-second timeout. |
| `--template` | `minimal` | `minimal` or `temporal` starter template. |
| `--out-dir` | `forma` | Parent directory for the scaffolded app folder. |
| `--force` | false | Allow overwriting existing scaffold files. |
| `--dry-run` | false | Preview config and scaffold actions without writing files. |

## 5. dba-ops dev-bootstrap Flags

```sh
dba-ops dev-bootstrap --admin-dsn <DSN> [--target-db <name>] [--sql-dir <dir>] [--dev-migrator-role <role>] [--env-out <file>] [--allow-remote-mtls] [--check-only] [--format json|table]
```

| Flag | Default | Purpose |
| --- | --- | --- |
| `--admin-dsn` | required | Maintenance PostgreSQL 19 DSN (loopback only unless `--allow-remote-mtls`). |
| `--target-db` | `pgaaf_dev` | Target database created if missing. |
| `--sql-dir` | `sql/kernel` | Directory containing `01_roles_and_extensions.sql`, `02_runtime_schema.sql`, and app bundles. |
| `--dev-migrator-role` | `pgaaf_dev_migrator` | Non-superuser `INHERIT` login granted `pgaaf_migration_owner` and `pgaaf_kernel_exec`. |
| `--env-out` | none | Output path for mode `0600` DSN and password file. |
| `--allow-remote-mtls` | false | Permit remote hosts only with `sslmode=verify-full` and client certificates. |
| `--check-only` | false | Run version and extension preflight without modifying PostgreSQL. |
| `--format` | `json` | Output format (`json` or `table`). |

## 6. pgaaf completions Flags

```sh
pgaaf completions <bash|zsh|fish|powershell|elvish> [--dynamic] [--surface-json <PATH>]
```

| Flag | Default | Purpose |
| --- | --- | --- |
| `<shell>` | required | Target shell (`bash`, `zsh`, `fish`, `powershell`, or `elvish`). |
| `--dynamic` | false | Emit a `CompleteEnv` registration hook that reads `<state_dir>/surface.json` on Tab with zero network calls. |
| `--surface-json` | `<state_dir>/surface.json` | Explicit `DiscoveryEnvelope` JSON fixture path for static scripts. Exits `66` if missing and `65` if malformed. |

See [Multi-App MCP Budgets, Task Streaming, and Shell Completions](0608-mcp-budgets-task-streaming-and-shell-completions.md#4-configure-pgaaf-shell-completions) for shell installation snippets.

## 7. Navigation

- Up: [Guides Documentation Contents](0601-contents.md)
- Previous: [Build Your First Consumer App in Atelier](0602-build-your-first-consumer-app-in-atelier.md)
- Index: [Guides Semantic Index and Glossary](0698-index.md)
