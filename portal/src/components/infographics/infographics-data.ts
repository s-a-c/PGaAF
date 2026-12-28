export interface AxiomRow {
  id: string;
  name: string;
  tier: 'Tier 1' | 'Tier 2' | 'Tier 1 + Tier 2';
  invariant: string;
  falsifier: string;
}

export interface ErrorCatalogRow {
  sqlstate: string;
  name: string;
  status: 'Active' | 'Pruned' | 'Reserved';
  http: string;
  exitCode: string;
  retryable: 'Yes' | 'No' | 'N/A';
  layer: 'domain' | 'gateway' | 'kernel' | 'blocked';
  summary: string;
  urn: string;
}

export interface RoleTrustRow {
  role: string;
  authPath: 'Pooled Gateway' | 'NOLOGIN Exec' | 'Worker Loop' | 'Migration Owner' | 'Direct mTLS';
  login: 'LOGIN' | 'NOLOGIN';
  sessionRule: string;
  rlsPosture: string;
  privileges: string;
  ownsTables: 'No' | 'Schema DDL';
}

export const AXIOM_ROWS: AxiomRow[] = [
  {
    id: 'A1',
    name: 'PG 19 Relational Authority',
    tier: 'Tier 1',
    invariant: 'PostgreSQL 19 owns all writes and enforces CHECK, FOREIGN KEY, UNIQUE, EXCLUDE, and WITHOUT OVERLAPS in ACID transactions.',
    falsifier: 'Direct psql writes bypassing Rust fail with SQLSTATE 23xxx or 22xxx.',
  },
  {
    id: 'A2',
    name: 'Non-Superuser Fail-Closed RLS',
    tier: 'Tier 1',
    invariant: 'Every runtime role uses NOSUPERUSER NOBYPASSRLS NOINHERIT. Governed tables enforce ENABLE and FORCE RLS. SECURITY DEFINER pins search_path.',
    falsifier: 'pg_roles and pg_class checks confirm zero superuser runtime roles and zero unforced tables.',
  },
  {
    id: 'A3',
    name: 'Append-Only Fact Ledger & Null-Impossible Domain',
    tier: 'Tier 1',
    invariant: 'Fact ledgers enforce ENABLE ALWAYS triggers raising P0007. Domain and migration_staging columns enforce NOT NULL with zero allowlists.',
    falsifier: 'UPDATE/DELETE/TRUNCATE fail with 42501 or P0007. Zero nullable columns in governed schemas.',
  },
  {
    id: 'A4',
    name: 'Pure Decision, Atomic Commit, Outbox Effect',
    tier: 'Tier 1 + Tier 2',
    invariant: 'Pure crates/decisions/* contain zero async or I/O crates. Commits run atomically with post-commit FOR UPDATE SKIP LOCKED outbox delivery.',
    falsifier: 'cargo metadata bans I/O crates in decisions/*. Aborted commits leave zero runtime.outbox rows.',
  },
  {
    id: 'A5',
    name: 'Single Live Meta-Circular Catalog',
    tier: 'Tier 1',
    invariant: 'Every operation, type, policy, and error projects from pg_catalog joined with runtime.contract_metadata under FORCE RLS.',
    falsifier: 'Emitted manifest matches discover_surface() with zero diff. plpgsql_check returns zero errors.',
  },
  {
    id: 'A6',
    name: 'Commit-Monotonic Causal Observation',
    tier: 'Tier 2',
    invariant: 'Reads advance monotonically by (timeline_id, lsn). Gateways parse PgLsn and execute bounded WAIT FOR LSN WITH (TIMEOUT, NO_THROW).',
    falsifier: 'Two-node suite injects lag, timeline promotion T -> T+1, and SQL-injection LSN headers.',
  },
  {
    id: 'A7',
    name: 'One-Way State Ownership',
    tier: 'Tier 1',
    invariant: 'Leaf surface crates depend only on crates/foundation with zero PG drivers. CLI and TUI route via gateway. Direct PG tasks stay in dba-ops.',
    falsifier: 'cargo metadata and deny.toml ban PG drivers outside strata and conformance.',
  },
  {
    id: 'A8',
    name: 'Single-Toolchain Rust & PG 19 Boundary',
    tier: 'Tier 1 + Tier 2',
    invariant: 'All headless crates live in Cargo default-members and pass inside a container with only Rust, cargo-deny, and PG 19.0.',
    falsifier: 'Headless container executes full Tier 1 and Tier 2 conformance with exit 0.',
  },
];

export const ERROR_CATALOG_ROWS: ErrorCatalogRow[] = [
  { sqlstate: 'P0001', name: 'DOMAIN_RULE_VIOLATION', status: 'Active', http: '422', exitCode: '65', retryable: 'No', layer: 'domain', summary: 'Pure decision rejected command invariant.', urn: 'urn:pgaaf:error:domain-rule-violation' },
  { sqlstate: 'P0002', name: 'RESOURCE_NOT_FOUND', status: 'Active', http: '404', exitCode: '66', retryable: 'No', layer: 'domain', summary: 'Target entity or aggregate was not found.', urn: 'urn:pgaaf:error:resource-not-found' },
  { sqlstate: 'P0003', name: 'INVALID_CAUSAL_CURSOR', status: 'Active', http: '400', exitCode: '64', retryable: 'No', layer: 'gateway', summary: 'Malformed PgLsn or timeline cursor.', urn: 'urn:pgaaf:error:invalid-causal-cursor' },
  { sqlstate: 'P0004', name: 'POLICY_EPOCH_STALE', status: 'Active', http: '409', exitCode: '75', retryable: 'Yes', layer: 'gateway', summary: 'Principal policy epoch advanced. Rediscover surface.', urn: 'urn:pgaaf:error:policy-epoch-stale' },
  { sqlstate: 'P0005', name: 'UNAUTHORIZED_PRINCIPAL', status: 'Active', http: '401', exitCode: '77', retryable: 'No', layer: 'gateway', summary: 'Missing or unverified principal binding.', urn: 'urn:pgaaf:error:unauthorized-principal' },
  { sqlstate: 'P0006', name: 'FORBIDDEN_OPERATION', status: 'Active', http: '403', exitCode: '77', retryable: 'No', layer: 'kernel', summary: 'Operation denied by FORCE RLS or role policy.', urn: 'urn:pgaaf:error:forbidden-operation' },
  { sqlstate: 'P0007', name: 'IMMUTABLE_FACT_LEDGER', status: 'Active', http: '403', exitCode: '77', retryable: 'No', layer: 'kernel', summary: 'Append-only fact ledger mutation is forbidden.', urn: 'urn:pgaaf:error:immutable-fact-ledger' },
  { sqlstate: 'P0008', name: 'STRUCTURALLY_BLOCKED', status: 'Pruned', http: '—', exitCode: '—', retryable: 'N/A', layer: 'blocked', summary: 'Blocked by CHECK (sqlstate NOT IN (\'P0008\', \'P0014\')) per 0507 §5.4.', urn: '—' },
  { sqlstate: 'P0009', name: 'PRECONDITION_CONFLICT', status: 'Active', http: '409', exitCode: '75', retryable: 'Yes', layer: 'kernel', summary: 'Optimistic concurrency ledger_seq mismatch.', urn: 'urn:pgaaf:error:precondition-conflict' },
  { sqlstate: 'P0010', name: 'IDEMPOTENCY_PAYLOAD_MISMATCH', status: 'Active', http: '409', exitCode: '65', retryable: 'No', layer: 'kernel', summary: 'Idempotency key reused with different request_sha256.', urn: 'urn:pgaaf:error:idempotency-mismatch' },
  { sqlstate: 'P0011', name: 'CAUSAL_WAIT_TIMEOUT', status: 'Active', http: '503', exitCode: '75', retryable: 'Yes', layer: 'gateway', summary: 'Standby causal wait budget exhausted.', urn: 'urn:pgaaf:error:causal-wait-timeout' },
  { sqlstate: 'P0012', name: 'UNSUPPORTED_SCHEMA_MAJOR', status: 'Active', http: '400', exitCode: '64', retryable: 'No', layer: 'kernel', summary: 'Unsupported discover_surface client major version.', urn: 'urn:pgaaf:error:unsupported-schema-major' },
  { sqlstate: 'P0013', name: 'RATE_OR_BUDGET_EXCEEDED', status: 'Active', http: '429', exitCode: '75', retryable: 'Yes', layer: 'gateway', summary: 'Subscription quota or surface token budget exceeded.', urn: 'urn:pgaaf:error:rate-or-budget-exceeded' },
  { sqlstate: 'P0014', name: 'STRUCTURALLY_BLOCKED', status: 'Pruned', http: '—', exitCode: '—', retryable: 'N/A', layer: 'blocked', summary: 'Blocked by CHECK (sqlstate NOT IN (\'P0008\', \'P0014\')) per 0507 §5.4.', urn: '—' },
  { sqlstate: 'P0015', name: 'UNASSIGNED_RESERVED', status: 'Reserved', http: '—', exitCode: '—', retryable: 'N/A', layer: 'blocked', summary: 'Unassigned slot in runtime.error_catalog range.', urn: '—' },
  { sqlstate: 'P0016', name: 'TENANT_OFFBOARDED', status: 'Active', http: '410', exitCode: '77', retryable: 'No', layer: 'kernel', summary: 'Tenant is offboarded and its encryption keys are destroyed.', urn: 'urn:pgaaf:error:tenant-offboarded' },
];

export const ROLE_TRUST_ROWS: RoleTrustRow[] = [
  {
    role: 'pgaaf_gateway_role',
    authPath: 'Pooled Gateway',
    login: 'LOGIN',
    sessionRule: 'is_trusted_pooled_session() = true with app.tenant_id, app.instance_id, app.principal_id via set_config(..., true).',
    rlsPosture: 'NOSUPERUSER · NOBYPASSRLS · NOINHERIT · FORCE RLS enforced',
    privileges: 'SELECT principal_bindings, EXECUTE pg_control_checkpoint / pg_current_wal_lsn / pg_last_wal_replay_lsn.',
    ownsTables: 'No',
  },
  {
    role: 'pgaaf_kernel_exec',
    authPath: 'NOLOGIN Exec',
    login: 'NOLOGIN',
    sessionRule: 'Executes scoped kernel routines under caller session context (pooled or direct mTLS).',
    rlsPosture: 'NOSUPERUSER · NOBYPASSRLS · NOINHERIT · FORCE RLS enforced',
    privileges: 'SELECT principal_bindings, EXECUTE pg_control_checkpoint / pg_current_wal_lsn.',
    ownsTables: 'No',
  },
  {
    role: 'pgaaf_outbox_worker',
    authPath: 'Worker Loop',
    login: 'LOGIN',
    sessionRule: 'Claims post-commit events via FOR UPDATE SKIP LOCKED on runtime.outbox.',
    rlsPosture: 'NOSUPERUSER · NOBYPASSRLS · NOINHERIT · FORCE RLS enforced',
    privileges: 'Zero reads on non-outbox user tables. EXECUTE is_trusted_pooled_session().',
    ownsTables: 'No',
  },
  {
    role: 'pgaaf_migration_owner',
    authPath: 'Migration Owner',
    login: 'NOLOGIN',
    sessionRule: 'Isolated schema migration identity. Never used for routine runtime or gateway traffic.',
    rlsPosture: 'NOSUPERUSER · NOBYPASSRLS · NOINHERIT · FORCE RLS policy required',
    privileges: 'Explicit migration_owner policies, WAL LSN inspection, blocked by P0007 fact-ledger triggers.',
    ownsTables: 'Schema DDL',
  },
  {
    role: 'pgaaf_direct_operator',
    authPath: 'Direct mTLS',
    login: 'LOGIN',
    sessionRule: 'sslmode=verify-full mTLS cert auth matched via system_user_dn = SYSTEM_USER (NOT is_trusted_pooled_session()).',
    rlsPosture: 'NOSUPERUSER · NOBYPASSRLS · NOINHERIT · FORCE RLS enforced',
    privileges: 'pg_read_all_stats, pg_stat_scan_tables, pg_stat_statements, amcheck functions, MAINTAIN principal_bindings.',
    ownsTables: 'No',
  },
];
