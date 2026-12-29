export type ExplainerTier = 'Core Arc' | 'Deep-Dive';

export interface ExplainerStep {
  id: string;
  heading: string;
  narration: string;
  invariant: string;
  codeHint?: string;
  activeNodes: number[];
}

export interface ExplainerNode {
  label: string;
  sublabel: string;
}

export interface NarrationBundleHook {
  episodeId: string;
  slug: string;
  tier: ExplainerTier;
  voiceTarget: string;
  audioOpus: string;
  audioMp3: string;
  captionsVtt: string;
  scriptSource: string;
  status: 'ready' | 'pending-wave-5';
}

export interface ExplainerEpisode {
  number: number;
  slug: string;
  tier: ExplainerTier;
  title: string;
  summary: string;
  durationEst: string;
  diagramSlug: string;
  diagramTitle: string;
  docHref: string;
  docLabel: string;
  visualNodes: ExplainerNode[];
  steps: ExplainerStep[];
  narration: NarrationBundleHook;
}

const BASE = '/PGaAF';

function hook(number: number, slug: string, tier: ExplainerTier): NarrationBundleHook {
  const id = `ep-${String(number).padStart(2, '0')}`;
  return {
    episodeId: id,
    slug,
    tier,
    voiceTarget: 'en-US-AndrewNeural',
    audioOpus: `${BASE}/audio/${id}-${slug}.opus`,
    audioMp3: `${BASE}/audio/${id}-${slug}.mp3`,
    captionsVtt: `${BASE}/audio/${id}-${slug}.vtt`,
    scriptSource: `portal/narration/${id}-${slug}.md`,
    status: 'ready',
  };
}

export const EXPLAINER_EPISODES: ExplainerEpisode[] = [
  {
    number: 1,
    slug: '01-axiom-core-and-rejection-gate',
    tier: 'Core Arc',
    title: 'Axiom Core A1–A8 and Rejection Gate',
    summary: 'Eight falsifiable PostgreSQL 19 and Rust invariants plus the five-gate mechanical filter that blocks unnecessary runtime sprawl.',
    durationEst: '~2 min',
    diagramSlug: '01-c4-context',
    diagramTitle: 'C4 Context Diagram',
    docHref: `${BASE}/docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag/`,
    docLabel: '0502 Axiom Core & Rejection Gate',
    visualNodes: [
      { label: 'PG 19 Kernel', sublabel: 'A1 · A2 · A3 · A5' },
      { label: 'Pure Decide', sublabel: 'A4 · no_std' },
      { label: 'Causal Routing', sublabel: 'A6 · (TLI, LSN)' },
      { label: 'Surface DAG', sublabel: 'A7 · 0 PG drivers' },
      { label: 'Rejection Gate', sublabel: 'A8 · Gates 1–5' },
    ],
    steps: [
      {
        id: 's1',
        heading: 'Database owns relational truth (A1)',
        narration: 'PostgreSQL 19 enforces CHECK, FOREIGN KEY, UNIQUE, EXCLUDE, and WITHOUT OVERLAPS inside ACID transactions.',
        invariant: 'Direct psql writes bypassing Rust fail with SQLSTATE 23xxx or 22xxx.',
        codeHint: 'ALTER TABLE b3zl.bead ADD CONSTRAINT bead_window_excl ...;',
        activeNodes: [0],
      },
      {
        id: 's2',
        heading: 'Fail-closed RLS and append-only facts (A2, A3)',
        narration: 'Runtime roles run NOSUPERUSER NOBYPASSRLS. Every governed table uses FORCE ROW LEVEL SECURITY and NOT NULL columns.',
        invariant: 'Fact ledgers raise SQLSTATE P0007 on UPDATE, DELETE, or TRUNCATE.',
        codeHint: 'ENABLE ALWAYS TRIGGER ... RAISE EXCEPTION USING ERRCODE = \'P0007\';',
        activeNodes: [0],
      },
      {
        id: 's3',
        heading: 'Pure decision split and causal reads (A4, A6)',
        narration: 'Decision crates carry zero async or I/O crates. Gateways advance reads monotonically using (timeline_id, lsn).',
        invariant: 'Aborted commits leave zero runtime.outbox rows.',
        codeHint: 'WAIT FOR LSN \'0/1A2B3C\' WITH (TIMEOUT \'5s\', NO_THROW);',
        activeNodes: [1, 2],
      },
      {
        id: 's4',
        heading: 'One-way ownership across 19 crates (A7, A8)',
        narration: 'Leaf surface crates depend only on foundation with zero PostgreSQL drivers. Headless crates stay in Cargo default-members.',
        invariant: 'A8 CI builds and tests with only Rust, cargo-deny, and PG 19.',
        codeHint: 'cargo test --locked  # excludes desktop-slint GUI crate',
        activeNodes: [3, 4],
      },
      {
        id: 's5',
        heading: 'Five-gate mechanical Rejection Gate',
        narration: 'Any new crate, C extension, or daemon must pass Derivation, Falsifiable Necessity, Binary Minimality, Falsifier, and Containment.',
        invariant: 'Removing a Gate 5 seam leaves Tier 1 and Tier 2 green.',
        codeHint: 'Gate 3: zero non-Rust runtimes in core workspace or A8 image.',
        activeNodes: [4],
      },
    ],
    narration: hook(1, '01-axiom-core-and-rejection-gate', 'Core Arc'),
  },
  {
    number: 2,
    slug: '02-gather-decide-commit-and-causal-routing',
    tier: 'Core Arc',
    title: 'Gather-Decide-Commit and Causal (TLI, LSN) Routing',
    summary: 'How mutations split read gathering, pure Rust decisions, atomic commits, and standby WAIT FOR LSN read-your-writes.',
    durationEst: '~2 min',
    diagramSlug: '11-gather-decide-commit-causal',
    diagramTitle: 'Gather-Decide-Commit Sequence',
    docHref: `${BASE}/docs/05-architecture/0504-gather-decide-commit-abi-and-outbox-rls/`,
    docLabel: '0504 Gather-Decide-Commit ABI',
    visualNodes: [
      { label: 'Bearer Auth', sublabel: 'OAuth 2.1 JWKS' },
      { label: 'Gather', sublabel: 'DecisionSlice' },
      { label: 'Decide', sublabel: 'Pure Rust' },
      { label: 'Commit Tx', sublabel: 'idempotency + lock' },
      { label: 'Standby Read', sublabel: 'WAIT FOR LSN' },
    ],
    steps: [
      {
        id: 's1',
        heading: 'Verify caller and session context',
        narration: 'The gateway validates the OAuth 2.1 JWT and binds app.tenant_id, app.instance_id, and app.principal_id inside the transaction.',
        invariant: 'set_config(..., true) clears context automatically on commit or rollback.',
        activeNodes: [0],
      },
      {
        id: 's2',
        heading: 'Gather snapshot outside write locks',
        narration: 'Strata reads the DecisionSlice from PostgreSQL 19 without holding row locks during domain computation.',
        invariant: 'Read queries cannot mutate state or emit outbox events.',
        activeNodes: [1],
      },
      {
        id: 's3',
        heading: 'Run deterministic pure Decide',
        narration: 'The decision crate evaluates business invariants over typed inputs and produces facts plus precondition proofs.',
        invariant: 'Rejected commands return P0001 with zero database round trips for rollback.',
        activeNodes: [2],
      },
      {
        id: 's4',
        heading: 'Commit with idempotency and FOR UPDATE lock',
        narration: 'Commit checks runtime.command_idempotency SHA-256, locks aggregate heads in ascending order, appends facts, and writes runtime.outbox.',
        invariant: 'Mismatched idempotency hash raises P0010. Stale ledger_seq raises P0009.',
        activeNodes: [3],
      },
      {
        id: 's5',
        heading: 'Route follow-up reads with (TLI, LSN)',
        narration: 'The receipt returns (timeline_id, lsn). Standbys run WAIT FOR LSN with bounded timeout and NO_THROW before serving reads.',
        invariant: 'Timeline mismatch (client_tli != server_tli) fails closed to primary.',
        activeNodes: [4],
      },
    ],
    narration: hook(2, '02-gather-decide-commit-and-causal-routing', 'Core Arc'),
  },
  {
    number: 3,
    slug: '03-null-impossible-types-and-forma-3vl',
    tier: 'Core Arc',
    title: 'Null-Impossible Types and Forma 3VL Linting',
    summary: 'How FormaIR compiles TOML domain models into NOT NULL PostgreSQL 19 DDL, Rust ADTs, and TypeCatalog JSON Schema $defs.',
    durationEst: '~2 min',
    diagramSlug: '09-null-impossible-type-mapping',
    diagramTitle: 'Null-Impossible Type & Wire Mapping',
    docHref: `${BASE}/docs/05-architecture/0526-pg19-custom-datatypes-architecture-design/`,
    docLabel: '0526 PG 19 Custom Datatypes',
    visualNodes: [
      { label: 'TOML Model', sublabel: 'forma/*' },
      { label: 'FormaIR', sublabel: 'FormaTypeRef' },
      { label: '3VL Linter', sublabel: 'SQL AST check' },
      { label: 'PG 19 DDL', sublabel: 'NOT NULL + CDT' },
      { label: 'Rust & Wire', sublabel: 'Option<T> / $defs' },
    ],
    steps: [
      {
        id: 's1',
        heading: 'Author declarative TOML models',
        narration: 'Model authors define entities, enums, domains, and invariants under forma/ without hand-writing boilerplate DDL.',
        invariant: 'Every domain attribute requires a concrete non-null type.',
        activeNodes: [0],
      },
      {
        id: 's2',
        heading: 'Resolve FormaTypeRef taxonomy',
        narration: 'Forma classifies every field as Builtin, Domain, or Enum and enforces explicit absence through optional 1:1 extension tables.',
        invariant: 'Zero nullable columns exist in domain schemas or migration_staging.',
        activeNodes: [1],
      },
      {
        id: 's3',
        heading: 'Lint SQL AST for three-valued logic traps',
        narration: 'The compiler rejects unsafe NOT IN subqueries, unguarded NULL comparisons, and missing validation constraints.',
        invariant: 'plpgsql_check v2.11+ verifies every LANGUAGE plpgsql routine.',
        activeNodes: [2],
      },
      {
        id: 's4',
        heading: 'Emit five-file FormaPackage DDL',
        narration: 'Forma emits 01_types.sql through 05 SQL packages including runtime.strict_command_receipt_v1 contract composites.',
        invariant: 'Tx 1 commits enums alone before Tx 2 binds new enum values.',
        activeNodes: [3],
      },
      {
        id: 's5',
        heading: 'Project identical shapes to Rust and JSON Schema',
        narration: 'Foundation projects Option<T>, Result<T, E>, OpenAPI 3.1, and TypeCatalog $defs from the same metadata source.',
        invariant: 'Catalog drift fails discover_surface() parity checks.',
        activeNodes: [4],
      },
    ],
    narration: hook(3, '03-null-impossible-types-and-forma-3vl', 'Core Arc'),
  },
  {
    number: 4,
    slug: '04-two-plane-reactivity-and-policy-epoch',
    tier: 'Core Arc',
    title: 'Two-Plane Reactivity and pgaaf_policy_epoch Eviction',
    summary: 'How Plane 1 pg_notify coalescing, Plane 3 transactional outbox, and policy-epoch eviction push live updates safely.',
    durationEst: '~2 min',
    diagramSlug: '12-two-plane-reactivity',
    diagramTitle: 'Event-Driven Two-Plane Reactivity',
    docHref: `${BASE}/docs/05-architecture/0532-m10-wave8-conflict-ux-sse-backfill-and-rex-live-panes-decisions/`,
    docLabel: '0532 Conflict UX & SSE Backfill',
    visualNodes: [
      { label: 'PG Commit', sublabel: 'pg_notify + outbox' },
      { label: 'Plane 1', sublabel: '50ms coalesce' },
      { label: 'Plane 3', sublabel: 'SKIP LOCKED worker' },
      { label: 'Epoch Gate', sublabel: 'pgaaf_policy_epoch' },
      { label: 'Live Clients', sublabel: 'SSE · MCP · Rex' },
    ],
    steps: [
      {
        id: 's1',
        heading: 'Emit signals only after commit',
        narration: 'PostgreSQL 19 delivers pg_notify payloads and exposes runtime.outbox rows exclusively when the commit succeeds.',
        invariant: 'Rolled-back transactions never leak phantom notifications.',
        activeNodes: [0],
      },
      {
        id: 's2',
        heading: 'Coalesce Plane 1 invalidation bursts',
        narration: 'CoalescedEventStream folds rapid invalidations inside a 50ms window and tracks SseBackfillCursor for reconnect catch-up.',
        invariant: 'Plane 2 client-side sync remains deferred under Rejection Gate 2.',
        activeNodes: [1],
      },
      {
        id: 's3',
        heading: 'Deliver durable effects on Plane 3',
        narration: 'pgaaf_outbox_worker claims rows with FOR UPDATE SKIP LOCKED while reading zero non-outbox user tables.',
        invariant: 'Outbox worker carries NOSUPERUSER NOBYPASSRLS.',
        activeNodes: [2],
      },
      {
        id: 's4',
        heading: 'Evict revoked streams immediately',
        narration: 'Bumping runtime.principal_bindings.policy_epoch triggers pgaaf_policy_epoch LISTEN and match_eviction_epoch().',
        invariant: 'Stale SSE and MCP streams close with SQLSTATE P0004.',
        activeNodes: [3],
      },
      {
        id: 's5',
        heading: 'Update Web, MCP, and Rex panes',
        narration: 'Clients reconnect via SseBackfillCursor or rediscover operations while Rex receives OSC 7501/7577 pane updates.',
        invariant: 'Unauthorized tenants never observe cross-tenant payloads.',
        activeNodes: [4],
      },
    ],
    narration: hook(4, '04-two-plane-reactivity-and-policy-epoch', 'Core Arc'),
  },
  {
    number: 5,
    slug: '05-one-contract-eight-surfaces',
    tier: 'Core Arc',
    title: 'One Contract, Eight Surfaces (discover_surface() 3.3)',
    summary: 'How one meta-circular catalog projects eight distinct user and agent interfaces with zero hand-duplicated DTOs.',
    durationEst: '~2 min',
    diagramSlug: '05-eight-surface-projection',
    diagramTitle: 'Eight-Surface Projection Fan-Out',
    docHref: `${BASE}/docs/05-architecture/0507-contract-metadata-discover-surface-and-error-catalog/`,
    docLabel: '0507 Contract Metadata & Discovery',
    visualNodes: [
      { label: 'pg_catalog', sublabel: 'Live schema' },
      { label: 'contract_metadata', sublabel: 'FORCE RLS' },
      { label: 'discover_surface()', sublabel: 'v3.3 + $defs' },
      { label: 'foundation', sublabel: 'Wire contracts' },
      { label: '8 Leaf Surfaces', sublabel: 'CLI..Rex..Slint' },
    ],
    steps: [
      {
        id: 's1',
        heading: 'Join pg_catalog with runtime.contract_metadata',
        narration: 'discover_surface() runs SECURITY INVOKER and combines real PostgreSQL catalog facts with operation annotations.',
        invariant: 'Unsupported client major versions fail with P0012.',
        activeNodes: [0, 1],
      },
      {
        id: 's2',
        heading: 'Filter visible operations via FORCE RLS',
        narration: 'Each principal receives only operations authorized for their active tenant, app instance, and policy epoch.',
        invariant: 'Hidden operations never leak into OpenAPI or MCP manifests.',
        activeNodes: [1, 2],
      },
      {
        id: 's3',
        heading: 'Emit version 3.3 manifest and TypeCatalog',
        narration: 'Discovery returns typed inputs, outputs, error mappings, budget weights, and reusable JSON Schema $defs.',
        invariant: 'Zero diff allowed between emitted manifest and live SQL catalog.',
        activeNodes: [2],
      },
      {
        id: 's4',
        heading: 'Isolate wire models inside foundation',
        narration: 'All eight surfaces import typed contracts solely from crates/foundation with zero SQL driver crates.',
        invariant: 'cargo metadata verifies zero driver edges in crates/surfaces/*.',
        activeNodes: [3],
      },
      {
        id: 's5',
        heading: 'Render CLI, HTTP, MCP, Web, TUI, Slint, A2UI, Rex',
        narration: 'Wave 1 covers CLI/HTTP/MCP. Wave 2 adds Web/TUI. Wave 3 adds A2UI, Rex live panes, and Desktop-Slint.',
        invariant: 'Desktop-Slint stays outside Cargo default-members (A8).',
        activeNodes: [4],
      },
    ],
    narration: hook(5, '05-one-contract-eight-surfaces', 'Core Arc'),
  },
  {
    number: 6,
    slug: '06-core-a8-vs-gate-5-seams',
    tier: 'Core Arc',
    title: 'Core A8 vs. Gate 5 Optional Seams',
    summary: 'Separating the minimal Core PG 19 baseline from permissive sql/seams/* adapters and isolated GPL-2.0+ PostGIS.',
    durationEst: '~2 min',
    diagramSlug: '17-core-a8-vs-gate5-seams',
    diagramTitle: 'Core A8 vs. Gate 5 Seams',
    docHref: `${BASE}/docs/05-architecture/0559-s2-optional-adapter-seams-decisions/`,
    docLabel: '0559 Optional Adapter Seams',
    visualNodes: [
      { label: 'Core PG 19', sublabel: '6 extensions' },
      { label: 'A8 Container', sublabel: 'Rust + cargo-deny' },
      { label: 'sql/seams/*', sublabel: 'Permissive opt-in' },
      { label: 'PostGIS Seam', sublabel: 'GPL-2.0+ isolated' },
      { label: 'Portal CI', sublabel: 'Zero Rust coupling' },
    ],
    steps: [
      {
        id: 's1',
        heading: 'Lock the Core PG 19 extension set',
        narration: 'Core includes btree_gist, pg_stat_statements, pg_trgm, pgstattuple, amcheck, and plpgsql_check.',
        invariant: 'similarity_op is marked LEAKPROOF so FORCE RLS pushes down GiST indexes.',
        activeNodes: [0],
      },
      {
        id: 's2',
        heading: 'Keep headless A8 CI minimal',
        narration: 'The A8 CI image contains only Rust, cargo-deny, and PG 19.0 without GUI, Node, or Bun toolchains.',
        invariant: 'verify-a8-isolation.mjs blocks portal/ references in Cargo.toml and local-ci.sh.',
        activeNodes: [1],
      },
      {
        id: 's3',
        heading: 'Contain permissive optional seams',
        narration: 'pgcrypto, ltree, pgaudit, pgvector, and pg_partman mount under sql/seams/ behind explicit Gate 5 adapters.',
        invariant: 'Removing any seam leaves Tier 1 and Tier 2 conformance green.',
        activeNodes: [2],
      },
      {
        id: 's4',
        heading: 'Isolate GPL-2.0+ PostGIS',
        narration: 'PostGIS runs in its own docker-compose.postgis.yml lane so copyleft artifacts never taint the core binary image.',
        invariant: 'Core license checks run via deny.toml on every CI push.',
        activeNodes: [3],
      },
      {
        id: 's5',
        heading: 'Run docs portal in a separate CI lane',
        narration: '.github/workflows/portal.yml handles Astro, Bun, and Pages independently of the Rust CI lanes.',
        invariant: 'Code changes and portal checks share one repo with zero toolchain leakage.',
        activeNodes: [4],
      },
    ],
    narration: hook(6, '06-core-a8-vs-gate-5-seams', 'Core Arc'),
  },
  {
    number: 7,
    slug: '07-atelier-self-upgrade-and-sidecars',
    tier: 'Deep-Dive',
    title: 'Atelier Self-Upgrade and Expand/Contract Migrations',
    summary: 'Two-transaction enum upgrades, 1:1 NOT NULL migration_staging sidecars, and zero-downtime cutovers.',
    durationEst: '~2 min',
    diagramSlug: '14-sidecar-two-tx-upgrade',
    diagramTitle: 'Four-Phase Sidecar & Two-Tx Upgrade',
    docHref: `${BASE}/docs/05-architecture/0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions/`,
    docLabel: '0529 Atelier Self-Upgrade',
    visualNodes: [
      { label: 'Tx 1: Enums', sublabel: '01_types.sql' },
      { label: 'Tx 2: DDL', sublabel: 'schema_type_epoch' },
      { label: 'Expand Sidecar', sublabel: 'migration_staging' },
      { label: 'Backfill', sublabel: 'Dual-write' },
      { label: 'Cutover & Contract', sublabel: 'REPACK' },
    ],
    steps: [
      {
        id: 's1',
        heading: 'Commit enum additions in Tx 1',
        narration: 'PostgreSQL forbids using newly added enum values in the same transaction, so 01_types.sql commits alone first.',
        invariant: 'Compatibility reports diff old and new FormaIR before DDL runs.',
        activeNodes: [0],
      },
      {
        id: 's2',
        heading: 'Apply facets and bump schema_type_epoch',
        narration: 'Tx 2 installs tables, functions, and contract facets, then increments runtime.schema_type_epoch.',
        invariant: 'Clients detect stale contract versions and refresh discovery.',
        activeNodes: [1],
      },
      {
        id: 's3',
        heading: 'Expand via 1:1 NOT NULL sidecar table',
        narration: 'When a new column lacks a static default, Forma creates a 1:1 primary-keyed table in migration_staging.',
        invariant: 'Zero nullable staging columns and zero CI allowlists.',
        activeNodes: [2],
      },
      {
        id: 's4',
        heading: 'Backfill with dual-write parity',
        narration: 'Atelier updates both the primary row and sidecar row while backfilling historical keys in bounded batches.',
        invariant: 'LEFT JOIN reads of unbackfilled rows are forbidden.',
        activeNodes: [3],
      },
      {
        id: 's5',
        heading: 'Cutover, drop staging, and reclaim space',
        narration: 'Once 100% of rows converge, Forma swaps or promotes the vertical extension and schedules REPACK (CONCURRENTLY).',
        invariant: 'All residual tables keep ENABLE and FORCE RLS.',
        activeNodes: [4],
      },
    ],
    narration: hook(7, '07-atelier-self-upgrade-and-sidecars', 'Deep-Dive'),
  },
  {
    number: 8,
    slug: '08-b3zl-temporal-dag-and-period-constraints',
    tier: 'Deep-Dive',
    title: 'B3ZL Temporal DAG and Dual PERIOD Constraints',
    summary: 'Acyclic graph integrity, advisory-locked cycle detection, and SQL temporal WITHOUT OVERLAPS windows in PG 19.',
    durationEst: '~2 min',
    diagramSlug: '08-dag-temporal-topology',
    diagramTitle: 'DAG & Temporal Topology',
    docHref: `${BASE}/docs/05-architecture/0547-wave6-b3zl-domain-and-atelier-ast-projections-decisions/`,
    docLabel: '0547 B3ZL Domain & AST Projections',
    visualNodes: [
      { label: 'b3zl.bead', sublabel: 'Aggregate head' },
      { label: 'warp_window', sublabel: 'WITHOUT OVERLAPS' },
      { label: 'lattice_link', sublabel: 'Acyclic DAG' },
      { label: 'Advisory Lock', sublabel: 'Cycle guard' },
      { label: 'Search Index', sublabel: 'pg_trgm + vector' },
    ],
    steps: [
      {
        id: 's1',
        heading: 'Model work items in b3zl.bead',
        narration: 'Each bead tracks identity, ownership, and monotonic ledger_seq backed by append-only b3zl.bead_fact rows.',
        invariant: 'Direct updates to b3zl.bead_fact raise P0007.',
        activeNodes: [0],
      },
      {
        id: 's2',
        heading: 'Enforce temporal windows in SQL',
        narration: 'b3zl.warp_window uses PG 19 WITHOUT OVERLAPS and FOREIGN KEY ... PERIOD to prevent overlapping schedules.',
        invariant: 'Invalid range boundaries fail directly with SQLSTATE 22xxx or 23xxx.',
        activeNodes: [1],
      },
      {
        id: 's3',
        heading: 'Connect dependencies via lattice_link',
        narration: 'b3zl.lattice_link encodes strict DAG edges separately from b3zl.warp_link temporal associations.',
        invariant: 'Self-loops and duplicate active edges fail unique constraints.',
        activeNodes: [2],
      },
      {
        id: 's4',
        heading: 'Serialize cycle checks with advisory locks',
        narration: 'An advisory lock serializes recursive CTE cycle detection per tenant graph before inserting new lattice links.',
        invariant: 'Concurrent edge inserts cannot form a hidden cycle.',
        activeNodes: [3],
      },
      {
        id: 's5',
        heading: 'Combine trigram and optional vector search',
        narration: 'Core uses LEAKPROOF pg_trgm GiST search. Optional Gate 5 pgvector seam adds tenant-scoped semantic recall.',
        invariant: 'FORCE RLS applies identically to both search indexes.',
        activeNodes: [4],
      },
    ],
    narration: hook(8, '08-b3zl-temporal-dag-and-period-constraints', 'Deep-Dive'),
  },
  {
    number: 9,
    slug: '09-pitr-drills-and-repack-concurrently',
    tier: 'Deep-Dive',
    title: 'Automated PITR Drills and REPACK (CONCURRENTLY)',
    summary: 'Proving recovery objectives continuously with WAL archives, timeline promotion drills, and non-blocking bloat reclamation.',
    durationEst: '~2 min',
    diagramSlug: '04-deployment-network-topology',
    diagramTitle: 'Deployment & Network Topology',
    docHref: `${BASE}/docs/05-architecture/0531-m9-1-pitr-repack-and-tenant-offboarding-decisions/`,
    docLabel: '0531 PITR, REPACK & Offboarding',
    visualNodes: [
      { label: 'PG 19 Primary', sublabel: 'synchronous_commit' },
      { label: 'WAL Archive', sublabel: 'Base backup' },
      { label: 'PITR Sandbox', sublabel: 'docker-compose.pitr' },
      { label: 'Timeline T+1', sublabel: 'Client resync' },
      { label: 'REPACK', sublabel: 'CONCURRENTLY' },
    ],
    steps: [
      {
        id: 's1',
        heading: 'Capture durable commits on primary',
        narration: 'Primary runs synchronous_commit = on so every returned (timeline_id, lsn) token represents durable WAL.',
        invariant: 'Readiness checks separate primary writes from standby replay lag.',
        activeNodes: [0],
      },
      {
        id: 's2',
        heading: 'Archive base backups and WAL segments',
        narration: 'Scheduled archives record recovery targets before automated drills restore an isolated database.',
        invariant: 'Backup credentials stay isolated from gateway runtime roles.',
        activeNodes: [1],
      },
      {
        id: 's3',
        heading: 'Run reproducible PITR drill lane',
        narration: 'local-ci.sh --lane pitr boots docker-compose.pitr.yml, replays WAL to a target LSN, and verifies schema integrity.',
        invariant: 'amcheck validates B-tree indexes after recovery.',
        activeNodes: [2],
      },
      {
        id: 's4',
        heading: 'Verify failover timeline promotion',
        narration: 'Chaos drills promote a standby from timeline T to T+1 and confirm gateways fail closed on stale client_tli.',
        invariant: 'Zero stale pre-promotion reads pass through the gateway.',
        activeNodes: [3],
      },
      {
        id: 's5',
        heading: 'Reclaim table bloat without write stalls',
        narration: 'dba-ops runs PG 19 REPACK (CONCURRENTLY) and checks pgstattuple metrics inside operator maintenance windows.',
        invariant: 'Direct operator tasks require sslmode=verify-full and mTLS.',
        activeNodes: [4],
      },
    ],
    narration: hook(9, '09-pitr-drills-and-repack-concurrently', 'Deep-Dive'),
  },
  {
    number: 10,
    slug: '10-crypto-shredding-and-separated-ci',
    tier: 'Deep-Dive',
    title: 'Crypto-Shredding Offboarding and Separated CI Lanes',
    summary: 'How KekRing key destruction produces auditable P0016 tenant offboarding alongside isolated Rust and Portal CI pipelines.',
    durationEst: '~2 min',
    diagramSlug: '19-cicd-local-dev-loop',
    diagramTitle: 'CI/CD & Local Dev-Loop Flowchart',
    docHref: `${BASE}/docs/05-architecture/0562-dx2-signed-releases-oci-images-and-sboms-decisions/`,
    docLabel: '0562 Signed Releases & SBOMs',
    visualNodes: [
      { label: 'KekRing', sublabel: 'runtime.tenant_keys' },
      { label: 'Offboard Receipt', sublabel: 'SQLSTATE P0016' },
      { label: '7 Local Lanes', sublabel: 'local-ci.sh' },
      { label: 'Signed Release', sublabel: 'SBOM + cosign' },
      { label: 'Portal Lane', sublabel: 'Pages deploy' },
    ],
    steps: [
      {
        id: 's1',
        heading: 'Protect tenant secrets with KekRing',
        narration: 'runtime.tenant_keys stores wrapped per-tenant key material isolated behind FORCE RLS policies.',
        invariant: 'No single gateway restart loses key-wrapping auditability.',
        activeNodes: [0],
      },
      {
        id: 's2',
        heading: 'Shred tenant keys and record receipt',
        narration: 'Tenant offboarding destroys the tenant key and appends an immutable runtime.tenant_offboarding_receipt row.',
        invariant: 'Subsequent requests for the tenant return HTTP 410 and SQLSTATE P0016.',
        activeNodes: [1],
      },
      {
        id: 's3',
        heading: 'Gate merges across 7 local CI lanes',
        narration: 'scripts/local-ci.sh runs static, archify, gui-slint, pg19, seams, chaos, and pitr lanes cleanly.',
        invariant: 'Files stay under 1,500 lines and function complexity stays at or below 25.',
        activeNodes: [2],
      },
      {
        id: 's4',
        heading: 'Sign distroless OCI images and SBOMs',
        narration: 'release.yml emits CycloneDX SBOMs, SLSA v1 provenance, and cosign signatures for released binaries.',
        invariant: 'Operators verify signatures before deploying to production.',
        activeNodes: [3],
      },
      {
        id: 's5',
        heading: 'Ship documentation via Portal CI Lane',
        narration: '.github/workflows/portal.yml builds Astro 7, validates links and A8 isolation, and deploys to GitHub Pages.',
        invariant: 'Rust CI remains 100% free of Bun, Node, and Astro.',
        activeNodes: [4],
      },
    ],
    narration: hook(10, '10-crypto-shredding-and-separated-ci', 'Deep-Dive'),
  },
];

export function getEpisodeBySlug(slug: string): ExplainerEpisode {
  const found = EXPLAINER_EPISODES.find((ep) => ep.slug === slug);
  if (!found) throw new Error(`Unknown explainer slug: ${slug}`);
  return found;
}
