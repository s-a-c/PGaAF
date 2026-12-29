import fs from 'node:fs';
import path from 'node:path';

export interface ParsedColumn {
  name: string;
  sqlType: string;
  flags: string[];
}

export interface ParsedForeignKey {
  targetTable: string;
  temporal: boolean;
}

export interface ParsedTable {
  name: string;
  schema: string;
  table: string;
  sourceFile: string;
  line: number;
  category: SchemaCategory;
  columns: ParsedColumn[];
  foreignKeys: ParsedForeignKey[];
  forceRls: boolean;
  partitioned: boolean;
}

export type SchemaCategory =
  | 'Core Kernel'
  | 'Application'
  | 'Migration Sidecar'
  | 'Gate 5 Seam'
  | 'Isolated GPL-2.0+ Seam';

export interface ParsedType {
  name: string;
  schema: string;
  kind: 'ENUM' | 'COMPOSITE';
  sourceFile: string;
  line: number;
}

export interface SchemaSummary {
  name: string;
  category: SchemaCategory;
  tableCount: number;
  typeCount: number;
  sourceFiles: string[];
}

export interface PgRoleInfo {
  name: string;
  authPath: string;
  privilege: string;
  purpose: string;
}

export interface ErdSection {
  id: string;
  badge: string;
  title: string;
  summary: string;
  sourceFiles: string[];
  mermaid: string;
  orientation: 'TB' | 'LR';
}

export interface CompleteSqlCatalog {
  schemas: SchemaSummary[];
  tables: ParsedTable[];
  types: ParsedType[];
  viewCount: number;
  functionCount: number;
  roles: PgRoleInfo[];
  erdSections: ErdSection[];
}

const PG_ROLES: PgRoleInfo[] = [
  {
    name: 'pgaaf_gateway_role',
    authPath: 'Pooled OAuth 2.1 JWKS',
    privilege: 'NOSUPERUSER, NOBYPASSRLS, NOLOGIN',
    purpose: 'Executes tenant commands & reads via runtime.* SECURITY DEFINER gateways under FORCE RLS.',
  },
  {
    name: 'pgaaf_kernel_exec',
    authPath: 'Internal SECURITY DEFINER owner',
    privilege: 'NOLOGIN, controlled DDL/DML',
    purpose: 'Owns trusted kernel functions that verify principal_bindings, quotas, and idempotency.',
  },
  {
    name: 'pgaaf_outbox_worker',
    authPath: 'Pooled worker session',
    privilege: 'NOSUPERUSER, SKIP LOCKED claim',
    purpose: 'Claims and delivers Plane 3 runtime.outbox events and SSE backfill replay cursors.',
  },
  {
    name: 'pgaaf_migration_owner',
    authPath: 'Direct dba-ops mTLS',
    privilege: 'DDL owner, two-tx upgrade',
    purpose: 'Runs enum-first Tx 1, DDL/facet Tx 2, and sidecar Expand/Backfill/Cutover/Contract upgrades.',
  },
  {
    name: 'pgaaf_direct_operator',
    authPath: 'Direct sslmode=verify-full mTLS',
    privilege: 'SYSTEM_USER audited operator',
    purpose: 'Executes PITR drills, REPACK (CONCURRENTLY), KEK rotation, and P0016 tenant offboarding.',
  },
];

function schemaCategory(schema: string): SchemaCategory {
  if (schema === 'runtime') return 'Core Kernel';
  if (schema === 'migration_staging') return 'Migration Sidecar';
  if (schema === 'seam_spatial') return 'Isolated GPL-2.0+ Seam';
  if (schema.startsWith('seam_') || schema === 'partman') return 'Gate 5 Seam';
  return 'Application';
}

function lineNumberAt(text: string, offset: number): number {
  let count = 1;
  for (let i = 0; i < offset; i += 1) {
    if (text.charCodeAt(i) === 10) count += 1;
  }
  return count;
}

function parseColumnsAndFks(body: string): { columns: ParsedColumn[]; foreignKeys: ParsedForeignKey[] } {
  const columns: ParsedColumn[] = [];
  const foreignKeys: ParsedForeignKey[] = [];
  const seenFk = new Set<string>();

  for (const fkMatch of body.matchAll(/REFERENCES\s+([a-zA-Z0-9_]+\.[a-zA-Z0-9_]+)(\s*\([^)]*\))?/gi)) {
    const targetTable = fkMatch[1];
    const temporal = Boolean(fkMatch[2] && /\bPERIOD\b/i.test(fkMatch[2]));
    const key = `${targetTable}|${temporal}`;
    if (!seenFk.has(key)) {
      seenFk.add(key);
      foreignKeys.push({ targetTable, temporal });
    }
  }

  for (const rawLine of body.split(/\r?\n/)) {
    const line = rawLine.replace(/--.*$/, '').trim().replace(/,$/, '');
    if (!line) continue;
    if (/^(CONSTRAINT|PRIMARY\s+KEY|UNIQUE|CHECK|FOREIGN\s+KEY|EXCLUDE|LIKE\b|\))/i.test(line)) continue;
    const match = line.match(/^([a-zA-Z_][a-zA-Z0-9_]*)\s+([a-zA-Z0-9_."[\]]+(?:\([^)]*\))?)/);
    if (!match) continue;
    const name = match[1];
    const sqlType = match[2];
    const flags: string[] = [];
    if (/\bPRIMARY\s+KEY\b/i.test(line)) flags.push('PK');
    if (/\bREFERENCES\b/i.test(line)) flags.push('FK');
    if (/\bNOT\s+NULL\b/i.test(line)) flags.push('NOT NULL');
    if (/\bUNIQUE\b/i.test(line)) flags.push('UNIQUE');
    if (/\bGENERATED\b/i.test(line)) flags.push('GEN');
    columns.push({ name, sqlType, flags });
  }

  return { columns, foreignKeys };
}

function resolveRepoRoot(): string {
  return path.resolve(process.cwd(), '..');
}

function buildErdSections(): ErdSection[] {
  return [
    {
      id: 'master-cross-schema',
      badge: 'Overview',
      title: 'Master Cross-Schema & Role Architecture (10 Schemas · 41 Tables)',
      summary:
        'Connects all 5 least-privilege PG 19 roles to the runtime kernel, 3 application schemas, migration sidecar, and 5 Gate 5 optional adapter seams.',
      sourceFiles: ['sql/kernel/01_roles_and_extensions.sql', 'sql/kernel/02_runtime_schema.sql', 'sql/seams/README.md'],
      orientation: 'TB',
      mermaid: `flowchart TB
  subgraph ROLES["Least-Privilege PG 19 Roles"]
    GW["pgaaf_gateway_role"]
    OP["pgaaf_direct_operator"]
  end
  subgraph KERNEL["Core Kernel Schema"]
    RT["runtime (14 tables)"]
    MS["migration_staging (1 sidecar)"]
  end
  subgraph APPS["Application Schemas (FORCE RLS)"]
    DK["desk (4 tables)"]
    AT["atelier (9 tables)"]
    BZ["b3zl (6 tables)"]
  end
  subgraph SEAMS["Gate 5 Optional Seams"]
    SC["seam_contrib & seam_audit (2 tables)"]
    SV["seam_vector (2 tables)"]
    SP["seam_partman (2 tables)"]
    SG["seam_spatial PostGIS (1 table)"]
  end
  GW --> RT
  OP --> MS
  RT --> DK
  RT --> AT
  RT --> BZ
  DK --> MS
  BZ --> SV
  RT --> SC
  RT --> SP
  RT --> SG`,
    },
    {
      id: 'runtime-kernel-erd',
      badge: 'Core Kernel',
      title: 'runtime Schema Complete ERD (14 Tables)',
      summary:
        'Tenant entitlements, principal bindings, KEK crypto keys, offboarding receipts, surface contract discovery, error catalog, command idempotency, outbox, and migrations.',
      sourceFiles: ['sql/kernel/02_runtime_schema.sql'],
      orientation: 'TB',
      mermaid: `erDiagram
  runtime_tenant_entitlements ||--o{ runtime_app_instances : "scopes"
  runtime_tenant_entitlements ||--o{ runtime_tenant_quota_usage : "tracks"
  runtime_tenant_entitlements ||--o{ runtime_tenant_keys : "encrypts"
  runtime_tenant_entitlements ||--o{ runtime_tenant_offboarding_receipt : "shreds"
  runtime_tenant_entitlements ||--o{ runtime_principal_bindings : "authorizes"
  runtime_contract_metadata ||--o{ runtime_contract_task_bindings : "binds_task"
  runtime_app_instances ||--o{ runtime_command_idempotency : "deduplicates"
  runtime_app_instances ||--o{ runtime_outbox : "emits"

  runtime_tenant_entitlements {
    uuid tenant_id PK
    subscription_tier subscription_tier
    integer max_app_instances
    bigint max_entities_per_instance
    bigint max_storage_bytes
    integer max_writes_per_minute
    text lifecycle_state
  }
  runtime_app_instances {
    uuid tenant_id PK
    uuid app_instance_id PK
    text app_slug
    instance_status status
    text schema_name
    timestamptz created_at
  }
  runtime_tenant_quota_usage {
    uuid tenant_id PK
    uuid app_instance_id PK
    bigint entity_count
    bigint storage_bytes
    timestamptz updated_at
  }
  runtime_tenant_keys {
    uuid tenant_id PK
    integer key_version PK
    text kek_id
    bytea wrapped_dek
    text status
    timestamptz rotated_at
  }
  runtime_tenant_offboarding_receipt {
    uuid receipt_id PK
    uuid tenant_id
    text reason
    integer shredded_key_versions
    text operator_id
    timestamptz completed_at
  }
  runtime_principal_bindings {
    uuid tenant_id PK
    text principal_id PK
    text role_name
    bigint policy_epoch
    boolean revoked
  }
  runtime_schema_type_epoch {
    text schema_name PK
    bigint type_epoch
    text contract_version
    timestamptz bumped_at
  }
  runtime_contract_type_facets {
    text schema_name PK
    text type_name PK
    contract_type_kind kind
    jsonb facets_json
  }
  runtime_contract_metadata {
    text operation_id PK
    text schema_name
    surface_kind surface
    primitive_kind primitive
    mcp_tier mcp_tier
    text description
  }
  runtime_contract_task_bindings {
    text operation_id PK
    text task_kind PK
  }
  runtime_error_catalog {
    text sqlstate PK
    integer http_status
    integer cli_sysexit
    boolean retryable
    text owner_layer
  }
  runtime_command_idempotency {
    uuid tenant_id PK
    uuid app_instance_id PK
    text idempotency_key PK
    text request_hash
    jsonb receipt_json
    bigint ledger_seq
  }
  runtime_outbox {
    bigint event_id PK
    uuid tenant_id
    uuid app_instance_id
    outbox_status status
    outbox_ordering ordering
    text topic
    jsonb payload
    bigint ledger_seq
  }
  runtime_schema_migrations {
    text migration_id PK
    migration_action action
    text schema_name
    text checksum
    timestamptz applied_at
  }`,
    },
    {
      id: 'atelier-app-erd',
      badge: 'Application',
      title: 'atelier Schema Complete ERD (9 Tables)',
      summary:
        'Atelier metamodel projects, latest-revision pointers, immutable fact ledger, release windows, and the four read-only AST projection tables.',
      sourceFiles: ['sql/kernel/04_atelier_app.sql'],
      orientation: 'TB',
      mermaid: `erDiagram
  atelier_model_project ||--o| atelier_model_project_latest_revision : "points_to"
  atelier_model_project ||--o{ atelier_model_project_fact : "records"
  atelier_model_project ||--o{ atelier_model_revision : "versions"
  atelier_model_revision ||--o{ atelier_revision_entity_proj : "projects_entity"
  atelier_model_revision ||--o{ atelier_revision_column_proj : "projects_col"
  atelier_model_revision ||--o{ atelier_revision_operation_proj : "projects_op"
  atelier_model_revision ||--o{ atelier_revision_type_proj : "projects_type"
  atelier_model_revision ||--o{ atelier_release_window : "schedules"

  atelier_model_project {
    uuid tenant_id PK
    uuid app_instance_id PK
    bigint id PK
    uuid public_id UK
    text slug
    project_status status
    bigint ledger_seq
  }
  atelier_model_project_latest_revision {
    uuid tenant_id PK
    uuid app_instance_id PK
    bigint id PK
    uuid revision_id
    timestamptz updated_at
  }
  atelier_model_project_fact {
    uuid tenant_id PK
    uuid app_instance_id PK
    bigint seq PK
    uuid project_public_id
    text event_type
    jsonb payload
    timestamptz recorded_at
  }
  atelier_model_revision {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid public_id UK
    bigint project_id
    integer version_num
    text ast_digest
    text compatibility_status
  }
  atelier_release_window {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid public_id UK
    uuid revision_id
    release_channel channel
    tstzrange active_during
  }
  atelier_revision_entity_proj {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid revision_id FK
    text entity_name
    text table_name
    boolean force_rls
  }
  atelier_revision_column_proj {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid revision_id FK
    text entity_name
    text column_name
    text type_ref
  }
  atelier_revision_operation_proj {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid revision_id FK
    text operation_name
    ast_operation_kind op_kind
  }
  atelier_revision_type_proj {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid revision_id FK
    text type_name
    ast_type_kind type_kind
  }`,
    },
    {
      id: 'b3zl-app-erd',
      badge: 'Application',
      title: 'b3zl Schema Complete ERD (6 Tables · Temporal DAG)',
      summary:
        'Work ledger beads, ownership extension, immutable fact ledger, cycle-guarded lattice_link DAG, and PG 19 temporal PERIOD containment between warp_window and warp_link.',
      sourceFiles: ['sql/kernel/05_b3zl_app.sql'],
      orientation: 'TB',
      mermaid: `erDiagram
  b3zl_bead ||--o| b3zl_bead_ownership : "owned_by"
  b3zl_bead ||--o{ b3zl_bead_fact : "records"
  b3zl_bead ||--o{ b3zl_lattice_link : "source_target"
  b3zl_bead ||--o{ b3zl_warp_window : "scheduled_in"
  b3zl_warp_window ||--o{ b3zl_warp_link : "PERIOD_contains"

  b3zl_bead {
    uuid tenant_id PK
    uuid app_instance_id PK
    bigint id PK
    uuid public_id UK
    text title
    bead_state state
    bigint ledger_seq
  }
  b3zl_bead_ownership {
    uuid tenant_id PK
    uuid app_instance_id PK
    bigint id PK
    text owner_principal
    timestamptz assigned_at
  }
  b3zl_bead_fact {
    uuid tenant_id PK
    uuid app_instance_id PK
    bigint seq PK
    uuid bead_public_id
    text event_type
    jsonb payload
    timestamptz recorded_at
  }
  b3zl_lattice_link {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid source_bead_id FK
    uuid target_bead_id FK
    relation_kind relation
    text note
  }
  b3zl_warp_window {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid bead_id FK
    warp_strand strand
    tstzrange scheduled_during "WITHOUT OVERLAPS"
  }
  b3zl_warp_link {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid source_bead_id FK
    uuid target_bead_id FK
    tstzrange valid_during "PERIOD FK"
    warp_strand strand
  }`,
    },
    {
      id: 'desk-staging-erd',
      badge: 'Reference & Sidecar',
      title: 'desk & migration_staging Complete ERD (5 Tables)',
      summary:
        'LedgerDesk reference application demonstrating dual-key entities, optional 1:1 extensions, immutable fact ledgers, resource reservations, and Expand/Contract sidecars.',
      sourceFiles: ['sql/kernel/03_ledgerdesk_reference.sql'],
      orientation: 'TB',
      mermaid: `erDiagram
  desk_work_item ||--o| desk_work_item_assignment : "assigned_via"
  desk_work_item ||--o| migration_staging_work_item__priority : "sidecar_1to1"
  desk_work_item ||--o{ desk_work_item_fact : "records"
  desk_work_item ||--o{ desk_resource_reservation : "reserves"

  desk_work_item {
    uuid tenant_id PK
    uuid app_instance_id PK
    bigint id PK
    uuid public_id UK
    text title
    work_item_status status
    bigint ledger_seq
  }
  desk_work_item_assignment {
    uuid tenant_id PK
    uuid app_instance_id PK
    bigint id PK
    text assignee_id
    timestamptz assigned_at
  }
  migration_staging_work_item__priority {
    uuid tenant_id PK
    uuid app_instance_id PK
    bigint id PK
    integer priority_level
    text backfill_phase
  }
  desk_work_item_fact {
    uuid tenant_id PK
    uuid app_instance_id PK
    bigint seq PK
    uuid work_item_public_id
    text event_type
    jsonb payload
    timestamptz recorded_at
  }
  desk_resource_reservation {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid reservation_id PK
    text resource_key
    tstzrange reserved_during "WITHOUT OVERLAPS"
  }`,
    },
    {
      id: 'gate5-seams-erd',
      badge: 'Gate 5 Seams',
      title: 'Optional Adapter Seams Complete ERD (5 Schemas · 7 Tables)',
      summary:
        'Opt-in PostgreSQL extensions strictly separated from Core A8: ltree/pgcrypto, pgaudit, pgvector under FORCE RLS, pg_partman partitioned audit facts, and isolated GPL-2.0+ PostGIS.',
      sourceFiles: [
        'sql/seams/01_contrib_optin.sql',
        'sql/seams/02_pgaudit_seam.sql',
        'sql/seams/03_pgvector_rls_seam.sql',
        'sql/seams/04_pg_partman_a3_seam.sql',
        'sql/seams/05_b3zl_vector_seam.sql',
        'sql/seams/06_postgis_spatial_seam.sql',
      ],
      orientation: 'TB',
      mermaid: `erDiagram
  b3zl_bead ||--o| seam_vector_b3zl_bead_embedding : "embeds_opt_in"
  seam_partman_audit_fact_template ||--o{ seam_partman_audit_fact : "partition_template"

  b3zl_bead {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid public_id UK
  }
  seam_contrib_taxonomy_node {
    uuid tenant_id PK
    uuid app_instance_id PK
    ltree path "GiST"
    text label
  }
  seam_audit_sensitive_registry {
    uuid tenant_id PK
    uuid app_instance_id PK
    text target_relation
    text audit_class
  }
  seam_vector_document_embedding {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid doc_id PK
    vector embedding "HNSW FORCE RLS"
  }
  seam_vector_b3zl_bead_embedding {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid bead_public_id FK
    vector embedding "HNSW FORCE RLS"
  }
  seam_partman_audit_fact {
    uuid tenant_id PK
    uuid app_instance_id PK
    bigint seq
    timestamptz recorded_at "RANGE PARTITION"
    jsonb payload
  }
  seam_partman_audit_fact_template {
    bigint seq "template"
  }
  seam_spatial_geo_asset {
    uuid tenant_id PK
    uuid app_instance_id PK
    uuid asset_id PK
    geometry geom "PostGIS GPL-2.0+ isolated"
  }`,
    },
  ];
}

export function loadCompleteSqlCatalog(): CompleteSqlCatalog {
  const repoRoot = resolveRepoRoot();
  const tables: ParsedTable[] = [];
  const types: ParsedType[] = [];
  const schemaMap = new Map<string, { files: Set<string>; tables: number; types: number }>();
  let viewCount = 0;
  let functionCount = 0;

  const touchSchema = (name: string, file: string) => {
    let entry = schemaMap.get(name);
    if (!entry) {
      entry = { files: new Set(), tables: 0, types: 0 };
      schemaMap.set(name, entry);
    }
    entry.files.add(file);
    return entry;
  };

  for (const dir of ['sql/kernel', 'sql/seams']) {
    const absDir = path.join(repoRoot, dir);
    if (!fs.existsSync(absDir)) continue;
    for (const file of fs.readdirSync(absDir).filter((f) => f.endsWith('.sql')).sort()) {
      const rel = `${dir}/${file}`;
      const text = fs.readFileSync(path.join(absDir, file), 'utf8');

      for (const sm of text.matchAll(/CREATE\s+SCHEMA(?:\s+IF\s+NOT\s+EXISTS)?\s+([a-zA-Z0-9_]+)/gi)) {
        touchSchema(sm[1], rel);
      }

      const views = text.matchAll(/CREATE\s+(?:OR\s+REPLACE\s+)?(?:MATERIALIZED\s+)?VIEW\s+[a-zA-Z0-9_."]+/gi);
      for (const _v of views) viewCount += 1;

      const fns = text.matchAll(/CREATE\s+(?:OR\s+REPLACE\s+)?FUNCTION\s+[a-zA-Z0-9_."]+/gi);
      for (const _f of fns) functionCount += 1;

      for (const tm of text.matchAll(/CREATE\s+TYPE\s+([a-zA-Z0-9_]+)\.([a-zA-Z0-9_]+)\s+AS\s+(ENUM|\()/gi)) {
        const schema = tm[1];
        const kind: 'ENUM' | 'COMPOSITE' = tm[3].toUpperCase() === 'ENUM' ? 'ENUM' : 'COMPOSITE';
        types.push({
          name: `${schema}.${tm[2]}`,
          schema,
          kind,
          sourceFile: rel,
          line: lineNumberAt(text, tm.index ?? 0),
        });
        touchSchema(schema, rel).types += 1;
      }

      const tableRe =
        /CREATE\s+TABLE(?:\s+IF\s+NOT\s+EXISTS)?\s+([a-zA-Z0-9_]+)\.([a-zA-Z0-9_]+)\s*\(([\s\S]*?)\)\s*(PARTITION\s+BY[^;]*)?;/gi;
      for (const m of text.matchAll(tableRe)) {
        const schema = m[1];
        const table = m[2];
        const fullName = `${schema}.${table}`;
        const { columns, foreignKeys } = parseColumnsAndFks(m[3]);
        const inlineForceRls = new RegExp(
          `ALTER\\s+TABLE\\s+${schema}\\.${table}\\s+FORCE\\s+ROW\\s+LEVEL\\s+SECURITY`,
          'i',
        ).test(text);
        const helperForceRls =
          schema === 'desk' ||
          schema === 'atelier' ||
          schema === 'b3zl' ||
          schema === 'seam_contrib' ||
          schema === 'seam_audit' ||
          schema === 'seam_vector' ||
          schema === 'seam_partman' ||
          schema === 'seam_spatial';

        tables.push({
          name: fullName,
          schema,
          table,
          sourceFile: rel,
          line: lineNumberAt(text, m.index ?? 0),
          category: schemaCategory(schema),
          columns,
          foreignKeys,
          forceRls: inlineForceRls || helperForceRls,
          partitioned: Boolean(m[4]),
        });
        touchSchema(schema, rel).tables += 1;
      }
    }
  }

  const order = [
    'runtime',
    'atelier',
    'b3zl',
    'desk',
    'migration_staging',
    'seam_contrib',
    'seam_audit',
    'seam_vector',
    'seam_partman',
    'seam_spatial',
    'partman',
  ];

  const schemas: SchemaSummary[] = Array.from(schemaMap.entries())
    .map(([name, info]) => ({
      name,
      category: schemaCategory(name),
      tableCount: info.tables,
      typeCount: info.types,
      sourceFiles: Array.from(info.files).sort(),
    }))
    .filter((s) => s.tableCount > 0 || s.typeCount > 0)
    .sort((a, b) => {
      const ia = order.indexOf(a.name);
      const ib = order.indexOf(b.name);
      return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
    });

  return {
    schemas,
    tables,
    types,
    viewCount,
    functionCount,
    roles: PG_ROLES,
    erdSections: buildErdSections(),
  };
}
