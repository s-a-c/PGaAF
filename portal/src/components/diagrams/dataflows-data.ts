export type DfdCategory =
  | 'Runtime & Reactivity'
  | 'Compiler & Surfaces'
  | 'Security & Ops'
  | 'Portal & CI';

export interface DfdStageRow {
  stage: string;
  input: string;
  transform: string;
  output: string;
  guarantees: string;
}

export interface DataflowDiagramSpec {
  id: string;
  code: string;
  title: string;
  category: DfdCategory;
  summary: string;
  anchors: string[];
  relatedLinks: Array<{ label: string; href: string }>;
  mermaid: string;
  stages: DfdStageRow[];
}

const BASE = '/PGaAF';

export const DATAFLOW_DIAGRAMS: DataflowDiagramSpec[] = [
  {
    id: 'dfd-1-gdc-causal',
    code: 'DFD-1',
    title: 'Command Write & Causal Read Dataflow (Gather → Decide → Commit → Standby)',
    category: 'Runtime & Reactivity',
    summary:
      'Traces every state-changing command through zero-driver surfaces, OAuth 2.1 verification, pure Axiom A4 decision logic, transactional PostgreSQL 19 commit, and causal standby fencing via WAIT FOR LSN.',
    anchors: [
      'crates/core-axioms/src/lib.rs',
      'crates/decisions/ledgerdesk/src/lib.rs',
      'crates/strata/src/lib.rs',
      'crates/bin/gateway/src/backend.rs',
    ],
    relatedLinks: [
      { label: 'Diagram #11 (G-D-C)', href: `${BASE}/diagrams/11-gather-decide-commit-causal/` },
      { label: 'Complete ERD & Schemas', href: `${BASE}/diagrams/erd-and-schemas/#runtime-kernel-erd` },
    ],
    mermaid: `flowchart TB
  S1["Zero-Driver Surface (CLI/HTTP/MCP/Web/TUI/Slint/A2UI/Rex)"]
  S2["OAuth 2.1 JWKS Auth & Tenant Scope"]
  S3["Gather: Read DecisionSlice (FORCE RLS)"]
  S4["Decide: Pure Axiom A4 Function (Zero I/O)"]
  S5["Commit: set_config + ledger_seq + idempotency"]
  S6["CausalToken (timeline_id, lsn) Returned"]
  S7["Read Standby: WAIT FOR LSN NO_THROW"]
  S8["Fallback to Primary if Standby Lags"]
  S1 --> S2 --> S3 --> S4 --> S5 --> S6
  S6 --> S7
  S7 -. "timeout / mismatch" .-> S8`,
    stages: [
      {
        stage: '1. Ingress',
        input: 'Typed command envelope + Idempotency-Key',
        transform: 'Validate envelope shape inside driver-free surface crate',
        output: 'Authorized GatewayRequest',
        guarantees: 'Zero PG driver symbols in surface crates',
      },
      {
        stage: '2. Gather',
        input: 'Tenant & principal claims',
        transform: 'Read minimal DecisionSlice under composite FORCE RLS',
        output: 'Immutable DecisionSlice snapshot',
        guarantees: 'Scoped strictly to (tenant_id, app_instance_id)',
      },
      {
        stage: '3. Decide',
        input: 'DecisionSlice + command payload',
        transform: 'Execute pure Rust PureDecide::decide logic',
        output: 'Validated intents or P0009 ConflictContext',
        guarantees: 'Axiom A4 zero I/O, deterministic unit-testable',
      },
      {
        stage: '4. Commit',
        input: 'Approved intents + ledger_seq precondition',
        transform: 'Atomic tx writes row, fact ledger, idempotency receipt, and outbox',
        output: 'strict_command_receipt_v1 + CausalToken (TLI, LSN)',
        guarantees: 'P0007 immutability & P0010 idempotency safety',
      },
      {
        stage: '5. Causal Read',
        input: 'Read query + CausalToken (TLI, LSN)',
        transform: 'Route to streaming standby executing WAIT FOR LSN ... NO_THROW',
        output: 'Read-your-writes consistent projection',
        guarantees: 'Automatic primary fallback on lag or timeline switch',
      },
    ],
  },
  {
    id: 'dfd-2-reactivity-sse',
    code: 'DFD-2',
    title: 'Two-Plane Reactivity, Outbox & Eviction-First SSE Backfill Dataflow',
    category: 'Runtime & Reactivity',
    summary:
      'Separates fast ephemeral invalidations (Plane 1 pg_notify coalesced at 50 ms) from durable transactional events (Plane 3 runtime.outbox with SKIP LOCKED), anchored by eviction-first policy_epoch checks.',
    anchors: [
      'sql/kernel/02_runtime_schema.sql',
      'crates/bin/gateway/src/backend.rs',
      'crates/surfaces/rex/src/lib.rs',
    ],
    relatedLinks: [
      { label: 'Diagram #12 (Reactivity)', href: `${BASE}/diagrams/12-two-plane-reactivity/` },
      { label: 'Diagram #15 (Policy Epoch)', href: `${BASE}/diagrams/15-policy-epoch-mcp-offboarding/` },
    ],
    mermaid: `flowchart TB
  TX["PG 19 Commit (Domain + Outbox + Policy Bump)"]
  P1["Plane 1: pg_notify Channel"]
  P3["Plane 3: runtime.outbox (FOR UPDATE SKIP LOCKED)"]
  EV["Policy Epoch Check (pgaaf_policy_epoch)"]
  CS["CoalescedEventStream (50 ms window)"]
  BF["SseBackfillCursor Replay"]
  W["pgaaf_outbox_worker Delivery"]
  UI["Web (SSE) / MCP Tasks / Rex OSC 7501/7577"]
  EXT["External Webhooks & Downstream Consumers"]
  TX --> P1 --> CS --> EV --> UI
  TX --> P3
  P3 --> BF --> EV
  P3 --> W --> EXT`,
    stages: [
      {
        stage: '1. Commit Emit',
        input: 'Domain state mutation',
        transform: 'Emit pg_notify signal and insert durable runtime.outbox row in same tx',
        output: 'Coherent dual-plane event record',
        guarantees: 'No ghost notifications on rolled-back tx',
      },
      {
        stage: '2. Plane 1 Coalesce',
        input: 'Raw pg_notify bursts',
        transform: 'CoalescedEventStream batches keys over 50 ms window',
        output: 'Compact invalidation frames',
        guarantees: 'Prevents thundering-herd fan-out under write spikes',
      },
      {
        stage: '3. Eviction Guard',
        input: 'pgaaf_policy_epoch bumps',
        transform: 'match_eviction_epoch() checks active stream bindings first',
        output: 'Revoke with P0004 before replaying events',
        guarantees: 'Zero post-revocation data leakage',
      },
      {
        stage: '4. SSE Backfill',
        input: 'Reconnect Last-Event-ID cursor',
        transform: 'Query missed rows from runtime.outbox via SECURITY DEFINER reader',
        output: 'Ordered replay stream to Web/MCP/Rex',
        guarantees: 'Gap-free reconnection with live Rex OSC 7501/7577',
      },
      {
        stage: '5. Plane 3 Worker',
        input: 'Pending outbox rows',
        transform: 'pgaaf_outbox_worker claims via FOR UPDATE SKIP LOCKED',
        output: 'Idempotent webhook/integration dispatch',
        guarantees: 'At-least-once durable delivery (Plane 2 stays deferred)',
      },
    ],
  },
  {
    id: 'dfd-3-forma-compiler',
    code: 'DFD-3',
    title: 'Forma Compiler & Eight-Surface Contract Discovery Dataflow',
    category: 'Compiler & Surfaces',
    summary:
      'Turns declarative TOML models into 3VL-checked SQL DDL packages, Rust ADTs, and live runtime.discover_surface() 3.3 catalogs consumed uniformly across all eight surfaces.',
    anchors: [
      'crates/forma/src/lib.rs',
      'forma/atelier/forma.toml',
      'forma/b3zl/forma.toml',
      'crates/foundation/src/lib.rs',
    ],
    relatedLinks: [
      { label: 'Diagram #5 (8 Surfaces)', href: `${BASE}/diagrams/05-eight-surface-projection/` },
      { label: 'Diagram #10 (Forma Pipeline)', href: `${BASE}/diagrams/10-forma-compiler-pipeline/` },
    ],
    mermaid: `flowchart TB
  TOML["forma/*/models/*.toml"]
  IR["FormaIR Intermediate Representation"]
  LINT["3VL SQL AST Linter & Null-Impossible Check"]
  PKG["FormaPackage (01_types..05_app.sql + Rust ADTs)"]
  PG["PG 19 Catalog + runtime.contract_metadata"]
  DISC["runtime.discover_surface() 3.3 (TypeCatalog $defs)"]
  CL["CLI / TUI / Desktop-Slint / Rex"]
  SV["HTTP / MCP / Web / A2UI"]
  TOML --> IR --> LINT --> PKG --> PG --> DISC
  DISC --> CL
  DISC --> SV`,
    stages: [
      {
        stage: '1. Model Parse',
        input: 'forma/{atelier,b3zl,ledgerdesk} TOML models',
        transform: 'Parse entities, enums, domains, operations, and constraints',
        output: 'Typed FormaIR graph',
        guarantees: 'Null-impossible FormaTypeRef (Builtin | Domain | Enum)',
      },
      {
        stage: '2. 3VL Lint',
        input: 'FormaIR predicates & expressions',
        transform: 'Reject unsafe SQL three-valued logic & unindexed FK/RLS patterns',
        output: 'Verified IR or deterministic compiler diagnostic',
        guarantees: 'Catches NULL-trap bugs before DDL hits PostgreSQL',
      },
      {
        stage: '3. Codegen',
        input: 'Verified FormaIR',
        transform: 'Emit deterministic SQL DDL package, Rust ADTs, OpenAPI 3.1, and MCP specs',
        output: 'Versioned forma/dist/<sha256>/ artifacts',
        guarantees: 'Bit-for-bit reproducible package digests',
      },
      {
        stage: '4. Catalog Seed',
        input: 'Applied DDL + contract metadata',
        transform: 'Populate runtime.contract_metadata & contract_type_facets + bump epoch',
        output: 'Live PostgreSQL contract catalog',
        guarantees: 'Verified via plpgsql_check inside CI lanes',
      },
      {
        stage: '5. Surface Fan-Out',
        input: 'runtime.discover_surface() 3.3 JSON',
        transform: 'Shared pgaaf-foundation envelopes drive all 8 UIs/APIs',
        output: 'Synchronized CLI, HTTP, MCP, Web, TUI, Slint, A2UI, Rex',
        guarantees: 'Single contract source with zero surface drift',
      },
    ],
  },
  {
    id: 'dfd-4-security-crypto',
    code: 'DFD-4',
    title: 'Dual-Path Session Trust, KekRing AEAD & Tenant Offboarding Dataflow',
    category: 'Security & Ops',
    summary:
      'Illustrates the two mutually exclusive trust paths (pooled OAuth 2.1 gateway vs. direct mTLS dba-ops), envelope encryption through KekRing, and irreversible P0016 crypto-shredding.',
    anchors: [
      'sql/kernel/01_roles_and_extensions.sql',
      'crates/strata/src/crypto.rs',
      'crates/bin/dba-ops/src/lib.rs',
    ],
    relatedLinks: [
      { label: 'Diagram #16 (Session Trust)', href: `${BASE}/diagrams/16-dual-path-session-trust/` },
      { label: 'Infographic: Trust & RLS', href: `${BASE}/infographics/session-trust-rls/` },
    ],
    mermaid: `flowchart TB
  OA["OAuth 2.1 Bearer JWT (Pooled Gateway)"]
  MT["mTLS Client Cert SYSTEM_USER (dba-ops)"]
  TR1["is_trusted_pooled_session() Check"]
  TR2["pgaaf_direct_operator Role Guard"]
  RLS["Composite FORCE RLS (tenant_id, app_instance_id)"]
  KR["KekRing AEAD (DEK wrapped in runtime.tenant_keys)"]
  SHRED["P0016 Crypto-Shred + offboarding_receipt"]
  OA --> TR1 --> RLS
  MT --> TR2 --> RLS
  RLS --> KR
  TR2 --> SHRED
  SHRED -. "destroys DEK" .-> KR`,
    stages: [
      {
        stage: '1. Auth Path A',
        input: 'OAuth 2.1 Bearer JWT',
        transform: 'Verify JWKS signature, map principal_bindings, bind session settings',
        output: 'Trusted pooled pgaaf_gateway_role session',
        guarantees: 'Fail-closed if policy_epoch or tenant binding missing',
      },
      {
        stage: '2. Auth Path B',
        input: 'sslmode=verify-full mTLS certificate',
        transform: 'Bind SYSTEM_USER directly to pgaaf_direct_operator',
        output: 'Audited operator session',
        guarantees: 'Separated from pooled web traffic',
      },
      {
        stage: '3. Isolation',
        input: 'Any table query or mutation',
        transform: 'Enforce composite FORCE RLS on (tenant_id, app_instance_id)',
        output: 'Tenant-bounded result rows',
        guarantees: 'Applies even to table owners (NOBYPASSRLS)',
      },
      {
        stage: '4. Envelope Crypto',
        input: 'Sensitive tenant payload',
        transform: 'Encrypt with per-tenant DEK wrapped by KekRing online-rotatable KEK',
        output: 'AEAD ciphertext stored with key_version',
        guarantees: 'Zero-downtime online KEK rotation',
      },
      {
        stage: '5. Offboarding',
        input: 'dba-ops tenant offboard command',
        transform: 'Delete/shred runtime.tenant_keys and emit immutable receipt',
        output: 'tenant_offboarding_receipt + P0016 block',
        guarantees: 'Irreversible cryptographic erasure',
      },
    ],
  },
  {
    id: 'dfd-5-migrations-ops',
    code: 'DFD-5',
    title: 'Schema Evolution, Sidecar Expand/Contract & Operational Maintenance Dataflow',
    category: 'Security & Ops',
    summary:
      'Coordinates zero-downtime PostgreSQL 19 upgrades via two-transaction enum/DDL splits, 1:1 migration_staging sidecars, REPACK (CONCURRENTLY), and automated PITR recovery drills.',
    anchors: [
      'sql/kernel/03_ledgerdesk_reference.sql',
      'crates/bin/dba-ops/src/lib.rs',
      'infra/pg19-harness/docker-compose.pitr.yml',
    ],
    relatedLinks: [
      { label: 'Diagram #14 (Two-Tx Upgrade)', href: `${BASE}/diagrams/14-sidecar-two-tx-upgrade/` },
      { label: 'Episode #9 (PITR & REPACK)', href: `${BASE}/explainers/09-pitr-drills-and-repack-concurrently/` },
    ],
    mermaid: `flowchart TB
  TX1["Tx 1: Enum-Only 01_types.sql Commit"]
  TX2["Tx 2: DDL/Facets + schema_type_epoch Bump"]
  EX["Expand: 1:1 NOT NULL migration_staging Sidecar"]
  BF["Backfill: Batched Copy Without Long Locks"]
  CT["Cutover: Atomic View/Function Switch"]
  CN["Contract: Drop Legacy Column / Table"]
  OPS["REPACK (CONCURRENTLY) + Automated PITR Drill"]
  TX1 --> TX2 --> EX --> BF --> CT --> CN --> OPS`,
    stages: [
      {
        stage: '1. Enum Tx 1',
        input: 'New PostgreSQL enum values',
        transform: 'Commit 01_types.sql independently outside DDL tx',
        output: 'Usable enum labels in catalog',
        guarantees: 'Avoids PG unsafe-new-enum-value error',
      },
      {
        stage: '2. Contract Tx 2',
        input: 'Updated tables, functions, and facets',
        transform: 'Apply DDL and bump runtime.schema_type_epoch',
        output: 'Updated discover_surface() contract version',
        guarantees: 'Clients detect schema epoch drift cleanly',
      },
      {
        stage: '3. Sidecar Backfill',
        input: 'Existing entity rows',
        transform: 'Populate 1:1 migration_staging.* table in bounded batches',
        output: 'Verified complete NOT NULL sidecar',
        guarantees: 'Zero table-wide AccessExclusive rewrite lock',
      },
      {
        stage: '4. Cutover/Contract',
        input: 'Dual-write parity verified',
        transform: 'Switch reads to new structure then retire legacy fields',
        output: 'Clean target schema state',
        guarantees: 'Rollback-safe until final Contract step',
      },
      {
        stage: '5. Maintenance',
        input: 'WAL archive & live table bloat metrics',
        transform: 'Run REPACK (CONCURRENTLY) and scheduled PITR restore verification',
        output: 'Healthy storage footprint & proven RTO/RPO',
        guarantees: 'Exercised in CI chaos & pitr lanes',
      },
    ],
  },
  {
    id: 'dfd-6-portal-ci',
    code: 'DFD-6',
    title: 'Documentation Portal, Graph Pipeline & Separated A8 CI Dataflow',
    category: 'Portal & CI',
    summary:
      'Maps read-only source artifacts (docs/, .archify/, graphify-out/, sql/, Cargo.toml) through refresh-graphs.mjs into the isolated Astro 7 Portal CI Lane while fencing Axiom A8 Rust CI strictly away from Bun/Node.',
    anchors: [
      'portal/scripts/refresh-graphs.mjs',
      'portal/scripts/build-graphify-chunks.mjs',
      'portal/scripts/verify-a8-isolation.mjs',
      '.github/workflows/portal.yml',
      '.github/workflows/ci.yml',
    ],
    relatedLinks: [
      { label: 'Archify Viewer', href: `${BASE}/archify/` },
      { label: 'Graphify Explorer', href: `${BASE}/graphify/` },
      { label: 'Understand Dashboard', href: `${BASE}/understand/dashboard/` },
    ],
    mermaid: `flowchart TB
  SRC["Sources: docs/ + .archify/packs/ + graphify-out/ + sql/ + Cargo.toml"]
  RG["portal/scripts/refresh-graphs.mjs"]
  PUB["portal/public/{archify,graphify,understand}/ + .ua/"]
  AST["Astro 7 + Starlight 0.43 + 22-Theme Token Matrix"]
  VAL["astro check + link validator + verify-a8-isolation.mjs"]
  GHP["GitHub Pages (s-a-c.github.io/PGaAF/)"]
  A8["Axiom A8 Rust + PG 19 CI (Zero Bun/Node/Astro)"]
  SRC --> RG --> PUB --> AST --> VAL --> GHP
  A8 -. "fenced out" .- AST`,
    stages: [
      {
        stage: '1. Upstream Inputs',
        input: 'docs/, .archify/packs/, graphify-out/, sql/, Cargo.toml',
        transform: 'Read-only ingestion (docs/ symlinked directly into Starlight)',
        output: 'Zero duplicated authored Markdown',
        guarantees: 'Single source of truth with OKF frontmatter',
      },
      {
        stage: '2. Graph Refresh',
        input: 'Curated packs, 6.9 MB graph.json, repo DDL/Cargo manifests',
        transform: 'Mirror packs & stage dashboard, emit 16 Graphify shards, synthesize .ua/',
        output: 'portal/public/{archify,graphify,understand}/',
        guarantees: 'Zero symlinks to ../.archify, zero ?token= gates',
      },
      {
        stage: '3. Portal Build',
        input: 'Astro pages, Starlight docs, Mermaid & SVG components',
        transform: 'Static SSG build with 22-theme bootstrap & persisted Web Audio SFX',
        output: 'portal/dist/ static site under /PGaAF/',
        guarantees: 'Prefers-reduced-motion & WCAG AA/AAA tokens',
      },
      {
        stage: '4. Portal CI Checks',
        input: 'portal/dist/ & workflow files',
        transform: 'Run astro check, link validation, and verify-a8-isolation.mjs',
        output: 'Verified artifact ready for Pages deploy',
        guarantees: 'Blocks any Bun/Node leak into Rust CI',
      },
      {
        stage: '5. A8 Boundary',
        input: 'Cargo.toml, scripts/local-ci.sh, .github/workflows/ci.yml',
        transform: 'Execute Rust + PG 19 lanes independently',
        output: 'Clean headless Axiom A8 runtime image',
        guarantees: 'Zero JS toolchain inside core runtime',
      },
    ],
  },
];
