---
type: playbook
title: Build Your First Consumer App in Atelier
description: Step-by-step tutorial to bootstrap local PostgreSQL 19, scaffold a consumer app, register it in Atelier, deploy it, and check schema compatibility.
tags: [guides, tutorial, atelier, forma, scaffolding, pg19, dx1]
timestamp: 2026-12-26
provenance: agent
status: stable
related: [docs/0502, docs/0508, docs/0522, docs/0523, docs/0529, docs/0561, docs/0601, docs/0604, docs/0698]
---

# Build Your First Consumer App in Atelier

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Overview](#1-overview)
- [2. Prerequisites](#2-prerequisites)
- [3. Bootstrap Local PostgreSQL 19](#3-bootstrap-local-postgresql-19)
- [4. Scaffold and Compile a Starter App](#4-scaffold-and-compile-a-starter-app)
- [5. Register the Revision in Atelier](#5-register-the-revision-in-atelier)
- [6. Deploy with dba-ops migrate apply-atelier](#6-deploy-with-dba-ops-migrate-apply-atelier)
- [7. Discover Contracts Across Surfaces](#7-discover-contracts-across-surfaces)
- [8. Evolve Safely with forma compat](#8-evolve-safely-with-forma-compat)
- [9. Navigation](#9-navigation)

</details>

---

## 1. Overview

This tutorial walks through the full PGaAF v3 consumer-app authoring loop using pure-Rust tools and PostgreSQL 19. Every step keeps `A1` through `A8` invariants intact.

```mermaid
---
title: End-to-End Consumer App Authoring Loop in Atelier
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
    BOOT["1. dba-ops dev-bootstrap"]
    INIT["2. pgaaf init / forma new"]
    BUILD["3. forma build + check --drift"]
    ATL["4. Atelier register_revision"]
    DEPLOY["5. dba-ops migrate apply-atelier"]
    SURF["6. pgaaf surface inspect"]
    COMPAT["7. forma compat"]

    BOOT --> INIT --> BUILD --> ATL --> DEPLOY --> SURF --> COMPAT
```

Diagram summary: Start with `dba-ops dev-bootstrap`, scaffold and compile the app, register a revision in `Atelier`, deploy it through `dba-ops migrate apply-atelier`, inspect discovered surfaces, and check future edits with `forma compat`.

## 2. Prerequisites

Build the three headless workspace binaries from the repository root:

```sh
cargo build --package pgaaf-forma --bin forma
cargo build --package pgaaf-bin-cli --package pgaaf-bin-dba-ops
export PATH="$PWD/target/debug:$PATH"
alias pgaaf=pgaaf-bin-cli
```

Cargo outputs `target/debug/pgaaf-bin-cli` for the client CLI package, so the alias lets you run `pgaaf` directly.

Start either local Homebrew `postgresql@19` on `127.0.0.1:5432` or the two-node Docker Compose harness:

```sh
docker compose -f infra/pg19-harness/docker-compose.yml up -d --wait
```

See [Local Dev Bootstrap and CLI Reference](0604-local-dev-bootstrap-and-cli-reference.md) for Homebrew setup details.

## 3. Bootstrap Local PostgreSQL 19

Run the read-only preflight first. It checks the PostgreSQL 19 version and all six required Core extensions without writing to the database:

```sh
dba-ops dev-bootstrap \
  --admin-dsn postgres://postgres:pgaaf_test_pw@127.0.0.1:55432/postgres \
  --check-only
```

Provision the `pgaaf_dev` database, non-superuser roles, dev migrator login, and `pgaaf_direct_operator` principal binding. Write generated credentials to a mode `0600` file:

```sh
dba-ops dev-bootstrap \
  --admin-dsn postgres://postgres:pgaaf_test_pw@127.0.0.1:55432/postgres \
  --target-db pgaaf_dev \
  --env-out .pgaaf-dev.env
```

Load the generated DSNs into your shell without printing them:

```sh
set -a && source .pgaaf-dev.env && set +a
```

## 4. Scaffold and Compile a Starter App

Scaffold a temporal consumer app named `inventory` into a temporary directory outside the repository `forma/dist/` folder:

```sh
pgaaf init inventory \
  --template temporal \
  --out-dir /tmp/pgaaf-apps \
  --state-dir /tmp/pgaaf-state
```

`pgaaf init` writes three files under `/tmp/pgaaf-apps/inventory/`:

- `forma.toml` — package metadata, `NOT NULL` domain, and finite-state enum definitions.
- `models/inventory.toml` — aggregate head, yearly `A3` ledger, `WITHOUT OVERLAPS` window entity, queries, events, and generic commands.
- `GLOSSARY.md` — bounded-context domain terms for the new app.

You can also invoke the compiler CLI directly with `forma new inventory --template temporal --out-dir /tmp/pgaaf-apps`.

Compile the app and check zero byte drift:

```sh
forma build \
  --manifest /tmp/pgaaf-apps/inventory/forma.toml \
  --out /tmp/pgaaf-dist \
  --rust-out /tmp/pgaaf-gen/mod.rs \
  --sql-bundle-out /tmp/pgaaf-gen/inventory.sql

forma check --drift \
  --manifest /tmp/pgaaf-apps/inventory/forma.toml \
  --out /tmp/pgaaf-dist \
  --rust-out /tmp/pgaaf-gen/mod.rs \
  --sql-bundle-out /tmp/pgaaf-gen/inventory.sql
```

`forma build` runs the pure-Rust 3VL linter on every query and check expression inside `FormaIR`. You can also lint any standalone query SQL file:

```sh
printf 'SELECT public_id, title FROM inventory.item ORDER BY created_at DESC;\n' > /tmp/pgaaf-gen/query.sql
forma lint-sql /tmp/pgaaf-gen/query.sql
```

Live PostgreSQL 19 verifies generated utility DDL (`DO $$`, `BEGIN ATOMIC`, and `WITHOUT OVERLAPS`) during deployment.

## 5. Register the Revision in Atelier

Start the gateway against `pgaaf_dev` with your OAuth 2.1 issuer (`PGAAF_JWKS_URL`, `PGAAF_OAUTH_ISSUER`) and `PGAAF_PRIMARY_DSN`. Next, use the `pgaaf` CLI or HTTP API with an `atelier_author` token to register the project and revision:

1. Call `POST /v3/commands/atelier.create_project` with `slug`, `title`, and `target_schema: "inventory"`.
2. Call `POST /v3/commands/atelier.register_revision` with `project_id`, `version_label: "v1.0.0"`, `manifest_toml`, and `models_toml`.
3. Call `POST /v3/commands/atelier.publish_release` with `project_id`, `revision_id`, `active_during`, and `channel: "stable"`.

You can preview TOML diagnostics in the browser at `/web/apps/atelier` before committing a revision.

## 6. Deploy with dba-ops migrate apply-atelier

Pull the active `stable` release under `SYSTEM_USER` `FORCE RLS` (`PGAAF_OPERATOR_DSN`), compile it in memory, and apply DDL through the non-superuser migrator login (`PGAAF_MIGRATION_DSN`):

```sh
dba-ops migrate apply-atelier \
  --dsn "$PGAAF_MIGRATION_DSN" \
  --atelier-dsn "$PGAAF_OPERATOR_DSN" \
  --project "$PROJECT_ID" \
  --channel stable
```

The command enforces Gate 1 (`runtime.v_contract_realization` zero orphans), Gate 2 (`plpgsql_check` zero errors), and records the digest in `runtime.schema_migrations`.

## 7. Discover Contracts Across Surfaces

Refresh the CLI discovery cache and inspect the live `discover_surface()` catalog:

```sh
pgaaf --state-dir /tmp/pgaaf-state surface refresh
pgaaf --state-dir /tmp/pgaaf-state surface inspect --tier core
```

Open `/web/apps/inventory` in a browser or start the terminal UI on the new schema:

```sh
pgaaf --state-dir /tmp/pgaaf-state tui --schema inventory
```

Note that gateway command execution remains bound to compiled `DomainModule` implementations (`A4`).

## 8. Evolve Safely with forma compat

Before registering a second revision, compare the old and new manifests:

```sh
forma compat \
  --from /tmp/pgaaf-apps/inventory/forma.toml \
  --to /tmp/pgaaf-apps/inventory_v2/forma.toml \
  --json \
  --fail-on-breaking
```

`forma compat` prints `Compatible`, `ExpandContractRequired`, or `Breaking` plus directional rollback status. It exits non-zero when `--fail-on-breaking` detects a breaking change.

## 9. Navigation

- Up: [Guides Documentation Contents](0601-contents.md)
- Next: [Local Dev Bootstrap and CLI Reference](0604-local-dev-bootstrap-and-cli-reference.md)
- Index: [Guides Semantic Index and Glossary](0698-index.md)
