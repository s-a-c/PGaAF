---
type: spec
title: Runtime Contract Metadata, Surface Discovery, and Pruned Error Catalog DDL
description: Normative PostgreSQL 19 DDL for runtime.contract_metadata, runtime.v_contract_realization, runtime.discover_surface(), runtime.principal_bindings, and the pruned v3 runtime.error_catalog.
tags: [architecture, postgresql-19, contract-metadata, discover-surface, error-catalog, rls, s-1001]
timestamp: 2026-12-14
provenance: agent
status: ratified
related: [docs/0319, docs/0501, docs/0502, docs/0504, docs/0598]
---

# Runtime Contract Metadata, Surface Discovery, and Pruned Error Catalog DDL

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Scope and Locked Intent](#1-scope-and-locked-intent)
- [2. Terms](#2-terms)
- [3. Architecture Overview](#3-architecture-overview)
- [4. Ratified Decisions](#4-ratified-decisions)
  - [4.1. Four-Primitive Metadata and Derived Projections (q1)](#41-four-primitive-metadata-and-derived-projections-q1)
  - [4.2. Dual-Path FORCE RLS and Policy Epoch Revocation (q2)](#42-dual-path-force-rls-and-policy-epoch-revocation-q2)
  - [4.3. Pruned v3 Error Catalog and Surface Mapping (q3)](#43-pruned-v3-error-catalog-and-surface-mapping-q3)
  - [4.4. Versioned Discovery Envelope and MCP Token Budget (q4)](#44-versioned-discovery-envelope-and-mcp-token-budget-q4)
  - [4.5. Contract Realization Anti-Drift View and CI Gate (q5)](#45-contract-realization-anti-drift-view-and-ci-gate-q5)
  - [4.6. Uncataloged SQLSTATE Fail-Closed Fallback (q6)](#46-uncataloged-sqlstate-fail-closed-fallback-q6)
- [5. Normative PostgreSQL 19 DDL Reference](#5-normative-postgresql-19-ddl-reference)
  - [5.1. Principal Bindings and Policy Epoch Trigger](#51-principal-bindings-and-policy-epoch-trigger)
  - [5.2. Contract Metadata Table and FORCE RLS](#52-contract-metadata-table-and-force-rls)
  - [5.3. Contract Realization View and Discovery Function](#53-contract-realization-view-and-discovery-function)
  - [5.4. Pruned v3 Error Catalog DDL and Mapping Table](#54-pruned-v3-error-catalog-ddl-and-mapping-table)
- [6. Mechanical Falsification and CI Gates](#6-mechanical-falsification-and-ci-gates)
- [7. Deferred Items and Wave Handoffs](#7-deferred-items-and-wave-handoffs)

</details>

---

## 1. Scope and Locked Intent

This specification locks the PostgreSQL 19 catalog DDL for Linear issue `S-1001`.
It closes the final blocker of Milestone `M0` under [Ratified Axiom Core (A1-A8), Rejection Gate, and Cargo Workspace DAG](0502-axiom-core-rejection-gate-and-workspace-dag.md).
It builds directly on [Gather-Decide-Commit ABI, Outbox RLS, and Optimistic Concurrency](0504-gather-decide-commit-abi-and-outbox-rls.md) and [Gateway Connection Semaphore, Sharded LISTEN Coordinator, and (TLI, LSN) Causal Routing](../03-research/0319-gateway-semaphore-listen-and-causal-routing.md).

All six design questions (`q1` through `q6`) passed human-in-the-loop review on `2026-12-14` with Option `A` accepted for every decision.
Wave 1 surface crates (`crates/surfaces/cli`, `crates/surfaces/http`, and `crates/surfaces/mcp`) consume this contract through `crates/foundation` with zero raw SQL.

## 2. Terms

- **Contract Realization View**: The read-only view `runtime.v_contract_realization` that `INNER JOIN`s `runtime.contract_metadata` against `pg_catalog.pg_proc` and `pg_type` so orphaned metadata fails visibly.
- **Derived Projection**: A surface concept (`Resource` from keyed `Query`, or `Task` from `Command` plus `Event`) declared via typed columns on `runtime.contract_metadata`.
- **Error Catalog**: The pruned v3 table `runtime.error_catalog` mapping PostgreSQL `SQLSTATE` codes to CLI exit codes, HTTP `RFC 9457` Problem Details, and MCP `isError` flags.
- **Principal Policy Epoch**: A monotonic `bigint` counter per principal in `runtime.principal_bindings` that increments on role revocation and triggers `NOTIFY` on `pgaaf_policy_epoch`.
- **Surface Discovery Envelope**: The versioned `jsonb` document returned by `runtime.discover_surface()` containing `schema_version`, `policy_epoch`, operations, derived projections, and error catalog rows.

## 3. Architecture Overview

PostgreSQL 19 owns the single live catalog (`A5`).
Every operation routine in `pg_catalog.pg_proc` pairs with one row in `runtime.contract_metadata`.
`FORCE ROW LEVEL SECURITY` filters both `runtime.contract_metadata` and `runtime.principal_bindings` before `runtime.discover_surface()` projects the caller envelope.

```mermaid
---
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
    PG["pg_catalog.pg_proc + pg_type"] --> VIEW["runtime.v_contract_realization (INNER JOIN)"]
    META["runtime.contract_metadata (FORCE RLS)"] --> VIEW
    BIND["runtime.principal_bindings (FORCE RLS)"] --> RLS["runtime.caller_roles()"]
    RLS --> META
    VIEW --> DISC["runtime.discover_surface() (SECURITY INVOKER)"]
    ERR["runtime.error_catalog (Pruned v3)"] --> DISC
    DISC --> FND["crates/foundation Wire Envelope (v3.0)"]
    FND --> CLI["crates/surfaces/cli"]
    FND --> HTTP["crates/surfaces/http (RFC 9457)"]
    FND --> MCP["crates/surfaces/mcp (<= 4,000 tokens)"]
```

Diagram summary: Live `pg_catalog` metadata joins with `FORCE RLS`-governed `runtime.contract_metadata` inside `runtime.v_contract_realization` and feeds Wave 1 surfaces through `runtime.discover_surface()`.

## 4. Ratified Decisions

| Question | Decision | Outcome |
| --- | --- | --- |
| `q1` | 4-primitive enum + typed derivation columns and `CHECK` constraints | Accepted `A` |
| `q2` | `FORCE RLS` via `is_trusted_pooled_session()` + `principal_bindings` and `pgaaf_policy_epoch` trigger | Accepted `A` |
| `q3` | Normalized `runtime.error_catalog` (`sqlstate` PK) pruning v2 `P0014`, `P0008`, and Plane 2 codes | Accepted `A` |
| `q4` | Versioned `discover_surface()` envelope (`3.0`) + additive Waves 2-3 + MCP `core` tier (`<= 4,000` tokens) | Accepted `A` |
| `q5` | `SECURITY INVOKER` `v_contract_realization` strict `INNER JOIN` + Tier 1 CI orphan and `plpgsql_check` gate | Accepted `A` |
| `q6` | Uncataloged `SQLSTATE` fail-closed fallback (CLI `70`, HTTP `500` `RFC 9457`, MCP `isError=true`) + redaction | Accepted `A` |

### 4.1. Four-Primitive Metadata and Derived Projections (q1)

**Decision:** Accept Option `A`.
`runtime.contract_metadata` uses a strict four-value enum `runtime.primitive_kind` (`command`, `query`, `event`, `policy`).
Typed columns and PostgreSQL `CHECK` constraints derive `Resource` and `Task` projections without adding new core primitives:

1. A `Resource` projection requires `primitive_kind = 'query'` and a non-empty `resource_key_columns text[]`.
2. A `Task` projection requires `primitive_kind = 'command'` and a matching 1:1 zero-`NULL` row in `runtime.contract_task_bindings` referencing an `event` row (`0516` §4.3).
3. No untyped `jsonb` annotation bag holds structural invariants.

**Rejected alternatives:**
- Option `B` (six-primitive enum): Violates the four-primitive rule and duplicates catalog rows for one underlying routine.
- Option `C` (untyped `jsonb` bag): Forfeits DDL `CHECK` constraints and pushes schema checks into Wave 1 Rust crates.

### 4.2. Dual-Path FORCE RLS and Policy Epoch Revocation (q2)

**Decision:** Accept Option `A`.
Both `runtime.contract_metadata` and `runtime.principal_bindings` enforce `ENABLE` and `FORCE ROW LEVEL SECURITY` (`A2`).
`runtime.caller_roles()` delegates to `runtime.is_trusted_pooled_session()` from `0504`:

1. **Pooled gateway path (`session_user = 'pgaaf_gateway_role'`):** Reads transaction-local `app.roles` set with `set_config(..., true)`.
2. **Direct mTLS path (`session_user <> 'pgaaf_gateway_role'`):** Ignores `app.*` GUCs completely and reads `role_grants` from `runtime.principal_bindings` matched by PostgreSQL 19 `SYSTEM_USER`.
3. **Policy epoch revocation:** An `AFTER UPDATE OF policy_epoch` trigger on `runtime.principal_bindings` executes `pg_notify('pgaaf_policy_epoch', payload)` so the sharded `LISTEN` coordinator (`0319`) cancels revoked streams immediately.

```mermaid
---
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
    participant Admin as Role Admin Transaction
    participant Bind as runtime.principal_bindings
    participant Notify as pgaaf_policy_epoch Channel
    participant GW as Gateway LISTEN Shard
    participant Sub as Active Client Stream

    Admin->>Bind: UPDATE role_grants, policy_epoch = policy_epoch + 1
    Bind->>Notify: pg_notify('pgaaf_policy_epoch', principal_id + epoch)
    Notify-->>GW: AsyncMessage::Notification
    GW->>Sub: Cancel token (subscribed_epoch < new_epoch)
    Sub-->>GW: Stream closed; client must re-run discover_surface()
```

Diagram summary: Incrementing `policy_epoch` in `runtime.principal_bindings` emits a `pgaaf_policy_epoch` notification that evicts stale gateway streams immediately.

**Rejected alternatives:**
- Option `B` (`has_function_privilege()` without `FORCE RLS`): Leaks unauthorized operations under pooled `pgaaf_gateway_role`.
- Option `C` (`SECURITY DEFINER` `discover_surface()`): Expands the `SECURITY DEFINER` attack surface (`A2`) and breaks `A5`.

### 4.3. Pruned v3 Error Catalog and Surface Mapping (q3)

**Decision:** Accept Option `A`.
`runtime.error_catalog` is the single authoritative mapping from PostgreSQL `SQLSTATE` to CLI exit code, HTTP `RFC 9457` Problem JSON, and MCP `isError`.
All obsolete v2 codes are removed permanently:

- `P0014` (v2 local-only sync conflict) is removed and never allocated in v3.
- `P0008` (v2 PGlite single-writer lock) is removed and never allocated in v3.
- Deferred Plane 2 federation and embedded-browser error codes are excluded from Wave 1.

**Rejected alternatives:**
- Option `B` (retain v2 codes with `deprecated = true`): Carries dead PGlite baggage into Wave 1 crates (`A1`).
- Option `C` (hardcode mappings in Rust surface crates): Causes cross-surface status-code drift and violates `A5`.

### 4.4. Versioned Discovery Envelope and MCP Token Budget (q4)

**Decision:** Accept Option `A`.
One `SECURITY INVOKER` routine `runtime.discover_surface(p_surface text, p_client_major int, p_mcp_tier text)` serves all waves:

1. Returns a versioned `jsonb` envelope (currently `schema_version = '3.3'` per `0526`, evolving additively from `3.0`/`3.1`/`3.2`) with the caller's current `policy_epoch`, per-operation `arg_specs`, and top-level `types` catalog backed by `runtime.contract_type_facets`.
2. Minor bumps (`3.1`, `3.2`, `3.3`) add optional fields without breaking Wave 1 parsers.
3. Unsupported `p_client_major` values raise `P0012` (`UNSUPPORTED_SCHEMA_MAJOR`).
4. When `p_surface = 'mcp'` and `p_mcp_tier = 'core'`, the projection returns only `mcp_tier = 'core'` rows capped at `<= 4,000` estimated tokens, plus one built-in `pgaaf_discover_tools` search routine for `extended` tools.

**Rejected alternatives:**
- Option `B` (unversioned flat array): Breaks Wave 2-3 evolution and exceeds the `4,000`-token MCP default context budget.
- Option `C` (separate SQL functions per wave and surface): Fragments `A5` and duplicates `FORCE RLS` logic.

### 4.5. Contract Realization Anti-Drift View and CI Gate (q5)

**Decision:** Accept Option `A`.
`runtime.v_contract_realization` is a `SECURITY INVOKER` view using strict `INNER JOIN` from `runtime.contract_metadata` to `pg_catalog.pg_proc` and `pg_catalog.pg_namespace`.
Tier 1 CI enforces three checks on every migration:

1. `COUNT(*) FROM runtime.contract_metadata` equals `COUNT(*) FROM runtime.v_contract_realization` under the migration audit role (zero orphaned rows).
2. Every `LANGUAGE sql` routine uses `BEGIN ATOMIC` and registers `pg_depend` links.
3. Every `LANGUAGE plpgsql` routine passes `plpgsql_check v2.11+` with zero errors.

**Rejected alternatives:**
- Option `B` (`LEFT JOIN` with null signatures): Hides broken migrations until runtime surfaces fail.
- Option `C` (`MATERIALIZED VIEW`): Introduces stale catalog rows and breaks per-session `FORCE RLS`.

### 4.6. Uncataloged SQLSTATE Fail-Closed Fallback (q6)

**Decision:** Accept Option `A`.
Any PostgreSQL `SQLSTATE` absent from `runtime.error_catalog` maps to a fail-closed fallback in `crates/foundation`:

- **CLI:** Exit code `70` (`EX_SOFTWARE`) with concise safe summary and `correlation_id`.
- **HTTP:** `500 Internal Server Error` with `RFC 9457` payload (`type = "urn:pgaaf:error:internal"`, `title = "Internal Error"`, `status = 500`, `instance = correlation_id`).
- **MCP:** `isError = true`, `retryable = false`, and safe error code `INTERNAL_ERROR`.
- **Redaction:** Raw PostgreSQL `DETAIL`, `HINT`, `CONTEXT`, and `SQLSTATE` stay in structured server logs and never cross external HTTP or MCP boundaries.

```mermaid
---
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
flowchart TD
    PGERR["PG 19 Error (SQLSTATE + DETAIL + HINT)"] --> LOOKUP{"In runtime.error_catalog?"}
    LOOKUP -- "Yes" --> CAT["Apply Catalog Row (cli_exit, http_status, mcp_is_error)"]
    LOOKUP -- "No" --> FALL["Fail-Closed Fallback (CLI 70 / HTTP 500 RFC 9457 / MCP isError)"]
    CAT --> REDACT["Strip Raw DETAIL/HINT; Attach correlation_id"]
    FALL --> REDACT
    REDACT --> LOG["Log Full PG Diagnostics Server-Side"]
    REDACT --> WIRE["Emit Deterministic Surface Response"]
```

Diagram summary: Every database error resolves through `runtime.error_catalog` or fails closed to a redacted internal error with server-side correlation logging.

**Rejected alternatives:**
- Option `B` (forward raw PostgreSQL diagnostics): Leaks internal table, column, and policy names over external wire surfaces.
- Option `C` (panic or abort worker): Turns a single unmapped error into a denial-of-service crash.

## 5. Normative PostgreSQL 19 DDL Reference

All objects below live in schema `runtime`, owned by `pgaaf_migration_owner`.
No runtime or worker role (`pgaaf_gateway_role`, `pgaaf_kernel_exec`, `pgaaf_outbox_worker`) owns any table (`A2`).

### 5.1. Principal Bindings and Policy Epoch Trigger

```sql
CREATE TABLE runtime.principal_bindings (
    tenant_id       uuid        NOT NULL,
    app_instance_id uuid        NOT NULL,
    principal_id    uuid        NOT NULL,
    system_user_dn  text        NOT NULL UNIQUE,
    role_grants     runtime.no_null_ident_array NOT NULL DEFAULT '{}',
    policy_epoch    bigint      NOT NULL DEFAULT 1 CHECK (policy_epoch >= 1),
    updated_at      timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (tenant_id, app_instance_id, principal_id)
);

ALTER TABLE runtime.principal_bindings ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.principal_bindings FORCE ROW LEVEL SECURITY;

CREATE POLICY principal_bindings_self_read ON runtime.principal_bindings
    FOR SELECT
    USING (
        (runtime.is_trusted_pooled_session()
            AND tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
            AND app_instance_id = nullif(current_setting('app.instance_id', true), '')::uuid
            AND principal_id = nullif(current_setting('app.principal_id', true), '')::uuid)
        OR
        (NOT runtime.is_trusted_pooled_session()
            AND system_user_dn = SYSTEM_USER)
    );

CREATE POLICY principal_bindings_migration_owner ON runtime.principal_bindings
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);

CREATE FUNCTION runtime.notify_policy_epoch()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    IF NEW.policy_epoch > OLD.policy_epoch THEN
        PERFORM pg_catalog.pg_notify(
            'pgaaf_policy_epoch',
            jsonb_build_object(
                'tenant_id', NEW.tenant_id,
                'app_instance_id', NEW.app_instance_id,
                'principal_id', NEW.principal_id,
                'policy_epoch', NEW.policy_epoch
            )::text
        );
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER trg_principal_bindings_policy_epoch
    AFTER UPDATE OF policy_epoch ON runtime.principal_bindings
    FOR EACH ROW
    EXECUTE FUNCTION runtime.notify_policy_epoch();

CREATE FUNCTION runtime.caller_roles()
RETURNS text[]
LANGUAGE sql
STABLE
SECURITY INVOKER
BEGIN ATOMIC
    SELECT CASE
        WHEN runtime.is_trusted_pooled_session() THEN
            COALESCE(
                string_to_array(nullif(current_setting('app.roles', true), ''), ','),
                '{}'::text[]
            )
        ELSE
            COALESCE(
                (SELECT pb.role_grants
                 FROM runtime.principal_bindings pb
                 WHERE pb.system_user_dn = SYSTEM_USER),
                '{}'::text[]
            )
    END;
END;
```

### 5.2. Contract Metadata Table and FORCE RLS

```sql
CREATE TYPE runtime.primitive_kind AS ENUM ('command', 'query', 'event', 'policy');
CREATE TYPE runtime.mcp_tier AS ENUM ('core', 'extended', 'hidden');

CREATE TABLE runtime.contract_metadata (
    contract_id          text                   PRIMARY KEY,
    proc_oid             regprocedure           NOT NULL UNIQUE,
    primitive_kind       runtime.primitive_kind NOT NULL,
    summary              text                   NOT NULL CHECK (length(trim(summary)) > 0),
    required_roles       runtime.no_null_ident_array     NOT NULL DEFAULT '{}',
    surface_visibility   runtime.surface_visibility_list NOT NULL DEFAULT '{cli,http,mcp,web,tui,desktop-slint,a2ui,rex}',
    mcp_tier             runtime.mcp_tier                NOT NULL DEFAULT 'extended',
    idempotent           boolean                         NOT NULL DEFAULT false,
    read_only            boolean                         NOT NULL DEFAULT false,
    resource_key_columns runtime.no_null_ident_array     NOT NULL DEFAULT '{}',
    min_schema_minor     smallint               NOT NULL DEFAULT 0 CHECK (min_schema_minor >= 0),
    CONSTRAINT chk_query_read_only
        CHECK (primitive_kind <> 'query' OR read_only = true),
    CONSTRAINT chk_resource_derives_from_query
        CHECK (cardinality(resource_key_columns) = 0 OR primitive_kind = 'query')
);

-- Zero-NULL 1:1 companion table for Task derivation (0516 §4.3, 0526 FORCE RLS + validation trigger).
CREATE TABLE runtime.contract_task_bindings (
    command_proc_oid regprocedure PRIMARY KEY REFERENCES runtime.contract_metadata(proc_oid) ON DELETE CASCADE,
    event_proc_oid   regprocedure NOT NULL REFERENCES runtime.contract_metadata(proc_oid) ON DELETE RESTRICT
);

ALTER TABLE runtime.contract_task_bindings ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.contract_task_bindings FORCE ROW LEVEL SECURITY;
-- Enforced by trg_validate_contract_task_binding (sql/kernel/02_runtime_schema.sql).

ALTER TABLE runtime.contract_metadata ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.contract_metadata FORCE ROW LEVEL SECURITY;

CREATE POLICY contract_metadata_visibility ON runtime.contract_metadata
    FOR SELECT
    USING (
        cardinality(required_roles) = 0
        OR required_roles && runtime.caller_roles()
    );

-- Required under FORCE ROW LEVEL SECURITY so pgaaf_migration_owner can seed contracts (0514 §5, 0538 §4.2).
CREATE POLICY contract_metadata_migration_owner ON runtime.contract_metadata
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);
```

### 5.3. Contract Realization View and Discovery Function

```sql
CREATE VIEW runtime.v_contract_realization
WITH (security_invoker = true) AS
SELECT
    cm.contract_id,
    cm.proc_oid,
    n.nspname AS schema_name,
    p.proname AS proc_name,
    cm.primitive_kind,
    cm.summary,
    cm.surface_visibility,
    cm.mcp_tier,
    cm.idempotent,
    cm.read_only,
    cm.resource_key_columns,
    cm.min_schema_minor,
    pg_catalog.pg_get_function_identity_arguments(p.oid) AS identity_args,
    pg_catalog.format_type(p.prorettype, NULL) AS return_type,
    (cm.primitive_kind = 'query' AND cardinality(cm.resource_key_columns) > 0) AS is_resource,
    (cm.primitive_kind = 'command' AND EXISTS (
        SELECT 1 FROM runtime.contract_task_bindings tb WHERE tb.command_proc_oid = cm.proc_oid
    )) AS is_task,
    -- Plus constraint_hash_matches joining runtime.contract_type_facets & live pg_enum (0526; see sql/kernel/02_runtime_schema.sql)
    true AS constraint_hash_matches
FROM runtime.contract_metadata cm
INNER JOIN pg_catalog.pg_proc p ON p.oid = cm.proc_oid
INNER JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace;

CREATE FUNCTION runtime.discover_surface(
    p_surface text DEFAULT 'all',
    p_client_major integer DEFAULT 3,
    p_mcp_tier text DEFAULT 'core'
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_epoch bigint;
    v_ops   jsonb;
    v_errs  jsonb;
BEGIN
    IF p_client_major <> 3 THEN
        RAISE EXCEPTION USING
            ERRCODE = 'P0012',
            MESSAGE = 'Unsupported discover_surface major version';
    END IF;

    SELECT COALESCE(MAX(pb.policy_epoch), 1)
      INTO v_epoch
      FROM runtime.principal_bindings pb;

    SELECT COALESCE(jsonb_agg(
        jsonb_build_object(
            'contract_id', v.contract_id,
            'schema', v.schema_name,
            'proc', v.proc_name,
            'primitive', v.primitive_kind,
            'summary', v.summary,
            'args', v.identity_args,
            'returns', v.return_type,
            'idempotent', v.idempotent,
            'read_only', v.read_only,
            'is_resource', v.is_resource,
            'resource_key_columns', v.resource_key_columns,
            'is_task', v.is_task,
            'mcp_tier', v.mcp_tier
        ) ORDER BY v.contract_id
    ), '[]'::jsonb)
      INTO v_ops
      FROM runtime.v_contract_realization v
     WHERE (p_surface = 'all' OR p_surface = ANY(v.surface_visibility))
       AND (p_surface <> 'mcp' OR p_mcp_tier = 'all' OR v.mcp_tier::text = p_mcp_tier);

    SELECT COALESCE(jsonb_agg(
        jsonb_build_object(
            'sqlstate', e.sqlstate,
            'error_code', e.error_code,
            'http_status', e.http_status,
            'cli_exit_code', e.cli_exit_code,
            'mcp_is_error', e.mcp_is_error,
            'retryable', e.retryable,
            'problem_type_uri', e.problem_type_uri,
            'title', e.title
        ) ORDER BY e.sqlstate
    ), '[]'::jsonb)
      INTO v_errs
      FROM runtime.error_catalog e;

    -- Schema 3.3 adds per-operation `arg_specs` and top-level `types` catalog from runtime.contract_type_facets (0526; sql/kernel/02_runtime_schema.sql).
    RETURN jsonb_build_object(
        'schema_version', '3.3',
        'surface', p_surface,
        'policy_epoch', v_epoch,
        'operations', v_ops,
        'types', v_types,
        'error_catalog', v_errs
    );
END;
$$;
```

### 5.4. Pruned v3 Error Catalog DDL and Mapping Table

```sql
CREATE TABLE runtime.error_catalog (
    sqlstate         char(5)  PRIMARY KEY CHECK (sqlstate ~ '^[0-9A-Z]{5}$'),
    error_code       text     NOT NULL UNIQUE,
    http_status      smallint NOT NULL CHECK (http_status BETWEEN 400 AND 599),
    cli_exit_code    smallint NOT NULL CHECK (cli_exit_code BETWEEN 1 AND 125),
    mcp_is_error     boolean  NOT NULL DEFAULT true,
    retryable        boolean  NOT NULL DEFAULT false,
    problem_type_uri text     NOT NULL,
    title            text     NOT NULL,
    detail_template  text     NOT NULL,
    surface_tier     runtime.surface_tier NOT NULL,
    CONSTRAINT chk_no_pruned_v2_codes
        CHECK (sqlstate NOT IN ('P0008', 'P0014'))
);
```

| `SQLSTATE` | `error_code` | HTTP (`RFC 9457`) | CLI Exit | MCP `isError` | Retryable | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `P0001` | `DOMAIN_RULE_VIOLATION` | `422` | `65` | `true` | `false` | Pure `Decide` domain rejection |
| `P0002` | `RESOURCE_NOT_FOUND` | `404` | `66` | `true` | `false` | Missing aggregate or entity |
| `P0003` | `INVALID_CAUSAL_CURSOR` | `400` | `64` | `true` | `false` | Malformed `PgLsn` or timeline cursor (`A6`) |
| `P0004` | `POLICY_EPOCH_STALE` | `409` | `75` | `true` | `true` | Caller epoch behind `principal_bindings.policy_epoch` |
| `P0005` | `UNAUTHORIZED_PRINCIPAL` | `401` | `77` | `true` | `false` | Missing or unverified principal binding |
| `P0006` | `FORBIDDEN_OPERATION` | `403` | `77` | `true` | `false` | Denied by `FORCE RLS` or role policy |
| `P0007` | `IMMUTABLE_FACT_LEDGER` | `403` | `77` | `true` | `false` | Forbidden mutation on append-only fact ledger (`A3`) |
| `P0009` | `PRECONDITION_CONFLICT` | `409` | `75` | `true` | `true` | `ledger_seq` optimistic concurrency mismatch (`0504`) |
| `P0010` | `IDEMPOTENCY_PAYLOAD_MISMATCH` | `409` | `65` | `true` | `false` | Reused `idempotency_key` with different `request_sha256` (`0504`) |
| `P0011` | `CAUSAL_WAIT_TIMEOUT` | `503` | `75` | `true` | `true` | Standby wait budget or semaphore exhausted (`0319`) |
| `P0012` | `UNSUPPORTED_SCHEMA_MAJOR` | `400` | `64` | `true` | `false` | Unsupported `discover_surface()` major version |
| `P0013` | `RATE_OR_BUDGET_EXCEEDED` | `429` | `75` | `true` | `true` | Surface quota or token budget exceeded |
| `23P01` | `TEMPORAL_OVERLAP_VIOLATION` | `409` | `65` | `true` | `false` | Overlapping temporal range rejected by `WITHOUT OVERLAPS` |
| `23502` | `NOT_NULL_VIOLATION` | `400` | `65` | `true` | `false` | Required non-null attribute was missing |
| `23505` | `UNIQUE_CONSTRAINT_CONFLICT` | `409` | `65` | `true` | `false` | Standard PostgreSQL unique violation |
| `23503` | `FOREIGN_KEY_VIOLATION` | `422` | `65` | `true` | `false` | Standard PostgreSQL referential violation |
| `40001` | `SERIALIZATION_FAILURE` | `409` | `75` | `true` | `true` | Retryable transaction conflict |
| `42501` | `INSUFFICIENT_PRIVILEGE` | `403` | `77` | `true` | `false` | PostgreSQL privilege or RLS denial |
| `55P03` | `LOCK_NOT_AVAILABLE` | `503` | `75` | `true` | `true` | Bounded lock wait timeout |
| `57014` | `STATEMENT_TIMEOUT` | `504` | `75` | `true` | `true` | PostgreSQL statement timeout |
| *(pruned)* | `P0008`, `P0014` | — | — | — | — | Blocked by `chk_no_pruned_v2_codes` |
| *(fallback)* | `INTERNAL_ERROR` | `500` | `70` | `true` | `false` | Fail-closed redacted fallback (`q6`) |

## 6. Mechanical Falsification and CI Gates

| Check | Tier | Pass Criterion |
| --- | --- | --- |
| `FORCE RLS` audit | Tier 1 | `pg_class` reports `relrowsecurity AND relforcerowsecurity` on `runtime.contract_metadata` and `runtime.principal_bindings`. |
| Dual-path visibility parity | Tier 1 | Pooled `pgaaf_gateway_role` and direct `SYSTEM_USER` return identical `discover_surface()` operation sets for the same principal. |
| Zero orphan metadata | Tier 1 | `COUNT(runtime.contract_metadata) = COUNT(runtime.v_contract_realization)` under the migration audit role. |
| Routine static check | Tier 1 | `BEGIN ATOMIC` routines bind `pg_depend`, and `plpgsql_check v2.11+` reports zero errors on `discover_surface()` and `notify_policy_epoch()`. |
| Pruned v2 code guard | Tier 1 | Inserting `P0008` or `P0014` into `runtime.error_catalog` fails `chk_no_pruned_v2_codes`. |
| MCP token budget gate | Tier 1 | `discover_surface('mcp', 3, 'core')` serializes to `<= 4,000` estimated tokens. |
| Policy epoch eviction | Tier 2 | Incrementing `policy_epoch` triggers `pgaaf_policy_epoch` and cancels active streams before the next delta (`0319`). |

## 7. Deferred Items and Wave Handoffs

1. **Wave 1 Rust wire types (`S-1003`):** Project `discover_surface()` JSONB and `runtime.error_catalog` into `crates/foundation` structs and `RFC 9457` serializers.
2. **Wave 1 surface adapters (`S-1004`, `S-1005`):** Bind `crates/surfaces/{cli,http,mcp}` strictly to `crates/foundation` with zero SQL strings.
3. **Waves 2 and 3 additive fields:** Introduce `3.1` and `3.2` optional presentation hints for `tui`, `web`, `a2ui`, `rex`, and `desktop-slint` without breaking `3.0`.
