// @ts-check
export const PORTAL_BASE = '/PGaAF';

/**
 * Four curated navigation lenses over single-source `docs/`.
 *
 * NOTE: `starlight-sidebar-topics` renders topic `link` verbatim on single-locale
 * sites (without auto-prepending `base: '/PGaAF'`), so every top-level topic `link`
 * starts with `/PGaAF/`. Starlight sidebar `items` (`slug:` and `link: '/docs/...'`)
 * auto-prepend `base: '/PGaAF'`.
 */
export const sidebarTopics = [
  {
    id: 'layered-architecture',
    label: 'Layered Architecture',
    icon: 'puzzle',
    link: `${PORTAL_BASE}/docs/05-architecture/0501-contents/`,
    items: [
      {
        label: 'Portal & Tree Overview',
        items: [
          { label: 'Portal Home', link: '/' },
          { label: 'Architecture Hub', link: '/architecture/' },
          { label: 'Docs Contents', slug: 'docs/01-contents' },
          { label: 'Docs Index', slug: 'docs/98-index' },
        ],
      },
      {
        label: 'Layer 1: Axiom Core & Runtime Kernel',
        collapsed: false,
        items: [
          { slug: 'docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag' },
          { slug: 'docs/05-architecture/0504-gather-decide-commit-abi-and-outbox-rls' },
          { slug: 'docs/05-architecture/0507-contract-metadata-discover-surface-and-error-catalog' },
          { slug: 'docs/05-architecture/0514-two-tier-pg19-harness-and-axiom-falsification-ci' },
          { slug: 'docs/05-architecture/0526-pg19-custom-datatypes-architecture-design' },
          { slug: 'docs/05-architecture/0538-alignment-and-reconciliation-decisions' },
          { slug: 'docs/05-architecture/0543-drift-reconciliation-decisions' },
        ],
      },
      {
        label: 'Layer 2: Forma Compiler & Domain Apps',
        collapsed: true,
        items: [
          { slug: 'docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations' },
          { slug: 'docs/05-architecture/0516-m2-forma-implementation-decisions' },
          { slug: 'docs/05-architecture/0522-wave4-atelier-b3zl-design-decisions' },
          { slug: 'docs/05-architecture/0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions' },
          { slug: 'docs/05-architecture/0547-wave6-b3zl-domain-and-atelier-ast-projections-decisions' },
        ],
      },
      {
        label: 'Layer 3: Eight Surfaces & Interactive Loops',
        collapsed: true,
        items: [
          { slug: 'docs/05-architecture/0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp' },
          { slug: 'docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui' },
          { slug: 'docs/05-architecture/0517-m3-wave1-implementation-decisions' },
          { slug: 'docs/05-architecture/0519-m5-wave3-implementation-decisions' },
          { slug: 'docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions' },
          { slug: 'docs/05-architecture/0532-m10-wave8-conflict-ux-sse-backfill-and-rex-live-panes-decisions' },
          { slug: 'docs/05-architecture/0541-m4-wave2-implementation-decisions' },
          { slug: 'docs/05-architecture/0544-post-m5-backlog-wave-decisions' },
          { slug: 'docs/05-architecture/0564-m11-multi-app-mcp-budgets-task-streaming-and-completions-decisions' },
        ],
      },
      {
        label: 'Layer 4: Operations, Seams & Distribution',
        collapsed: true,
        items: [
          { slug: 'docs/05-architecture/0531-m9-1-pitr-repack-and-tenant-offboarding-decisions' },
          { slug: 'docs/05-architecture/0537-s1-optional-adapter-seams-decisions' },
          { slug: 'docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions' },
          { slug: 'docs/05-architecture/0559-s2-optional-adapter-seams-decisions' },
          { slug: 'docs/05-architecture/0561-dx1-app-scaffolding-and-atelier-tutorials-decisions' },
          { slug: 'docs/05-architecture/0562-dx2-signed-releases-oci-images-and-sboms-decisions' },
        ],
      },
      {
        label: 'Layer 5: Portal, Governance & Audits',
        collapsed: true,
        items: [
          { slug: 'docs/05-architecture/0501-contents' },
          { slug: 'docs/05-architecture/0528-glossary-and-adr-reconciliation-decisions' },
          { slug: 'docs/05-architecture/0534-graphify-modularity-redesign-decisions' },
          { slug: 'docs/05-architecture/0546-archify-findings-resolution-design' },
          { slug: 'docs/05-architecture/0565-documentation-initiative-orchestrator-design' },
          { slug: 'docs/05-architecture/0567-portal-ui-and-editorial-design-decisions' },
          { slug: 'docs/05-architecture/0598-index' },
        ],
      },
      {
        label: 'Research & Audits',
        collapsed: true,
        items: [{ autogenerate: { directory: 'docs/03-research', collapsed: true } }],
      },
      {
        label: 'Agent Governance',
        collapsed: true,
        items: [{ autogenerate: { directory: 'docs/agents', collapsed: true } }],
      },
      {
        label: 'R&D Archive',
        collapsed: true,
        items: [{ autogenerate: { directory: 'docs/superpowers', collapsed: true } }],
      },
    ],
  },
  {
    id: 'admin-guides',
    label: 'Admin Guides',
    icon: 'setting',
    link: `${PORTAL_BASE}/docs/06-guides/0611-operator-admin-production-operations-and-security-runbook/`,
    items: [
      {
        label: 'Operator & Admin Playbooks',
        collapsed: false,
        items: [
          { slug: 'docs/06-guides/0611-operator-admin-production-operations-and-security-runbook' },
          { slug: 'docs/06-guides/0607-signed-releases-oci-and-sbom-verification' },
        ],
      },
      {
        label: 'Related Operations Specs',
        collapsed: false,
        items: [
          { label: 'Wave 7 Production Ops & Failover (0549)', link: '/docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions/' },
          { label: 'M9.1 PITR, REPACK & Offboarding (0531)', link: '/docs/05-architecture/0531-m9-1-pitr-repack-and-tenant-offboarding-decisions/' },
          { label: 'S1 Optional Adapter Seams (0537)', link: '/docs/05-architecture/0537-s1-optional-adapter-seams-decisions/' },
          { label: 'S2 Seams & Isolated PostGIS (0559)', link: '/docs/05-architecture/0559-s2-optional-adapter-seams-decisions/' },
          { label: 'DX2 Signed Releases & OCI (0562)', link: '/docs/05-architecture/0562-dx2-signed-releases-oci-images-and-sboms-decisions/' },
        ],
      },
      {
        label: 'Guides Navigation',
        collapsed: true,
        items: [
          { label: 'Architecture Hub', link: '/architecture/' },
          { label: 'Guides Contents', link: '/docs/06-guides/0601-contents/' },
          { label: 'Guides Index', link: '/docs/06-guides/0698-index/' },
        ],
      },
    ],
  },
  {
    id: 'developer-guides',
    label: 'Developer Guides',
    icon: 'laptop',
    link: `${PORTAL_BASE}/docs/06-guides/0613-developer-domain-modules-forma-types-and-local-ci/`,
    items: [
      {
        label: 'App Developer Playbooks',
        collapsed: false,
        items: [
          { slug: 'docs/06-guides/0613-developer-domain-modules-forma-types-and-local-ci' },
          { slug: 'docs/06-guides/0602-build-your-first-consumer-app-in-atelier' },
          { slug: 'docs/06-guides/0604-local-dev-bootstrap-and-cli-reference' },
          { slug: 'docs/06-guides/0608-mcp-budgets-task-streaming-and-shell-completions' },
        ],
      },
      {
        label: 'Related Compiler & ABI Specs',
        collapsed: false,
        items: [
          { label: 'Axiom Core & Workspace DAG (0502)', link: '/docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag/' },
          { label: 'Gather-Decide-Commit ABI (0504)', link: '/docs/05-architecture/0504-gather-decide-commit-abi-and-outbox-rls/' },
          { label: 'Forma IR & Sidecar Migrations (0508)', link: '/docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations/' },
          { label: 'PG 19 Custom Datatypes (0526)', link: '/docs/05-architecture/0526-pg19-custom-datatypes-architecture-design/' },
          { label: 'Atelier Self-Upgrade (0529)', link: '/docs/05-architecture/0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions/' },
        ],
      },
      {
        label: 'Guides Navigation',
        collapsed: true,
        items: [
          { label: 'Architecture Hub', link: '/architecture/' },
          { label: 'Guides Contents', link: '/docs/06-guides/0601-contents/' },
          { label: 'Guides Index', link: '/docs/06-guides/0698-index/' },
        ],
      },
    ],
  },
  {
    id: 'user-guides',
    label: 'User Guides',
    icon: 'open-book',
    link: `${PORTAL_BASE}/docs/06-guides/0614-end-user-surfaces-authentication-and-workflows-guide/`,
    items: [
      {
        label: 'End User Playbooks & Hub',
        collapsed: false,
        items: [
          { slug: 'docs/06-guides/0614-end-user-surfaces-authentication-and-workflows-guide' },
          { slug: 'docs/06-guides/0601-contents' },
          { slug: 'docs/06-guides/0698-index' },
        ],
      },
      {
        label: 'Workflow Companions',
        collapsed: false,
        items: [
          { label: 'Build Your First App in Atelier (0602)', link: '/docs/06-guides/0602-build-your-first-consumer-app-in-atelier/' },
          { label: 'MCP Budgets & Shell Completions (0608)', link: '/docs/06-guides/0608-mcp-budgets-task-streaming-and-shell-completions/' },
          { label: 'Architecture Hub', link: '/architecture/' },
        ],
      },
    ],
  },
];

export const sidebarTopicOptions = {
  topics: {
    'layered-architecture': [
      '/docs/01-contents',
      '/docs/98-index',
      '/docs/05-architecture/**',
      '/docs/03-research/**',
      '/docs/agents/**',
      '/docs/superpowers/**',
    ],
    'admin-guides': ['/docs/06-guides/0607-*', '/docs/06-guides/0611-*'],
    'developer-guides': [
      '/docs/06-guides/0602-*',
      '/docs/06-guides/0604-*',
      '/docs/06-guides/0608-*',
      '/docs/06-guides/0613-*',
    ],
    'user-guides': ['/docs/06-guides/0601-*', '/docs/06-guides/0614-*', '/docs/06-guides/0698-*'],
  },
};

export const LENS_CARDS = [
  {
    id: 'layered-architecture',
    title: 'Layered Architecture',
    audience: 'Architects',
    count: '5 layers · 34 specs',
    href: `${PORTAL_BASE}/docs/05-architecture/0501-contents/`,
    desc: 'Navigate Axiom Core, Forma, eight surfaces, operations, and governance specs in concentric layer order.',
  },
  {
    id: 'admin-guides',
    title: 'Admin Guides',
    audience: 'Operators & Admins',
    count: '2 runbooks · 5 specs',
    href: `${PORTAL_BASE}/docs/06-guides/0611-operator-admin-production-operations-and-security-runbook/`,
    desc: 'Run PostgreSQL 19 mTLS operations, telemetry, partition rollover, PITR drills, KEK rotation, and signed releases.',
  },
  {
    id: 'developer-guides',
    title: 'Developer Guides',
    audience: 'App Developers',
    count: '4 playbooks · 5 specs',
    href: `${PORTAL_BASE}/docs/06-guides/0613-developer-domain-modules-forma-types-and-local-ci/`,
    desc: 'Build null-impossible Forma models, pure Gather-Decide-Commit DomainModules, upgrades, and local CI checks.',
  },
  {
    id: 'user-guides',
    title: 'User Guides',
    audience: 'End Users',
    count: '1 guide · 2 companions',
    href: `${PORTAL_BASE}/docs/06-guides/0614-end-user-surfaces-authentication-and-workflows-guide/`,
    desc: 'Sign in with OAuth 2.1, switch across all eight surfaces, track causal reads, and recover from conflicts.',
  },
];

export const ARCHITECTURE_LAYERS = [
  {
    layer: 'Layer 1',
    title: 'Axiom Core & Runtime Kernel',
    summary: 'Falsifiable invariants (A1–A8), Gather-Decide-Commit ABI, runtime metadata, and PG 19 custom datatypes.',
    specs: [
      { code: '0502', title: 'Axiom Core (A1–A8), Rejection Gate & Workspace DAG', href: `${PORTAL_BASE}/docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag/` },
      { code: '0504', title: 'Gather-Decide-Commit ABI & Outbox RLS', href: `${PORTAL_BASE}/docs/05-architecture/0504-gather-decide-commit-abi-and-outbox-rls/` },
      { code: '0507', title: 'Contract Metadata, discover_surface() & Error Catalog', href: `${PORTAL_BASE}/docs/05-architecture/0507-contract-metadata-discover-surface-and-error-catalog/` },
      { code: '0526', title: 'PG 19 Custom Datatypes Architecture', href: `${PORTAL_BASE}/docs/05-architecture/0526-pg19-custom-datatypes-architecture-design/` },
    ],
  },
  {
    layer: 'Layer 2',
    title: 'Forma Compiler & Domain Apps',
    summary: 'Declarative TOML IR, 3VL static SQL linting, Atelier self-upgrades, and B3ZL temporal DAG domain models.',
    specs: [
      { code: '0508', title: 'Forma Input IR, Native PG 19 DDL & Sidecars', href: `${PORTAL_BASE}/docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations/` },
      { code: '0522', title: 'Wave 4 Atelier & B3ZL Design Decisions', href: `${PORTAL_BASE}/docs/05-architecture/0522-wave4-atelier-b3zl-design-decisions/` },
      { code: '0529', title: 'M8.1 Atelier Self-Upgrade & Compatibility Reports', href: `${PORTAL_BASE}/docs/05-architecture/0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions/` },
      { code: '0547', title: 'Wave 6 Deep B3ZL & Atelier AST Projections', href: `${PORTAL_BASE}/docs/05-architecture/0547-wave6-b3zl-domain-and-atelier-ast-projections-decisions/` },
    ],
  },
  {
    layer: 'Layer 3',
    title: 'Eight Surfaces & Interactive Loops',
    summary: 'CLI, HTTP/OpenAPI, MCP, Web hypermedia, Ratatui TUI, Desktop-Slint, A2UI, and Rex live terminal panes.',
    specs: [
      { code: '0511', title: 'Wave 1 CLI, HTTP/OpenAPI & Core MCP 2026-07-28', href: `${PORTAL_BASE}/docs/05-architecture/0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp/` },
      { code: '0513', title: 'Wave 2 Hypermedia Web UI & Ratatui TUI', href: `${PORTAL_BASE}/docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui/` },
      { code: '0532', title: 'M10 Conflict UX, SSE Backfill & Rex Live Panes', href: `${PORTAL_BASE}/docs/05-architecture/0532-m10-wave8-conflict-ux-sse-backfill-and-rex-live-panes-decisions/` },
      { code: '0564', title: 'M11 MCP Budgets, Task Streaming & Completions', href: `${PORTAL_BASE}/docs/05-architecture/0564-m11-multi-app-mcp-budgets-task-streaming-and-completions-decisions/` },
    ],
  },
  {
    layer: 'Layer 4',
    title: 'Operations, Seams & Distribution',
    summary: 'Production failover, PITR drills, online REPACK, crypto-shredding, Gate 5 optional seams, and signed OCI releases.',
    specs: [
      { code: '0531', title: 'M9.1 PITR, REPACK & Tenant Offboarding', href: `${PORTAL_BASE}/docs/05-architecture/0531-m9-1-pitr-repack-and-tenant-offboarding-decisions/` },
      { code: '0549', title: 'Wave 7 Production Ops, Failover & Telemetry', href: `${PORTAL_BASE}/docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions/` },
      { code: '0559', title: 'S2 Optional Seams & Isolated PostGIS', href: `${PORTAL_BASE}/docs/05-architecture/0559-s2-optional-adapter-seams-decisions/` },
      { code: '0562', title: 'DX2 Signed Releases, OCI Images & SBOMs', href: `${PORTAL_BASE}/docs/05-architecture/0562-dx2-signed-releases-oci-images-and-sboms-decisions/` },
    ],
  },
  {
    layer: 'Layer 5',
    title: 'Portal, Governance & Audits',
    summary: 'Documentation portal design, WCAG AAA token contract, glossary topology, and structural architecture audits.',
    specs: [
      { code: '0501', title: 'Architecture Contents', href: `${PORTAL_BASE}/docs/05-architecture/0501-contents/` },
      { code: '0528', title: 'Glossary & ADR Reconciliation', href: `${PORTAL_BASE}/docs/05-architecture/0528-glossary-and-adr-reconciliation-decisions/` },
      { code: '0565', title: 'Documentation Portal Architecture Decisions', href: `${PORTAL_BASE}/docs/05-architecture/0565-documentation-initiative-orchestrator-design/` },
      { code: '0567', title: 'Portal UI, Editorial, Narration & AAA Tokens', href: `${PORTAL_BASE}/docs/05-architecture/0567-portal-ui-and-editorial-design-decisions/` },
    ],
  },
];

export const ROLE_QUICK_STARTS = [
  {
    role: 'Operator & Admin',
    guides: [
      { code: '0611', title: 'Production Operations & Security Runbook', href: `${PORTAL_BASE}/docs/06-guides/0611-operator-admin-production-operations-and-security-runbook/` },
      { code: '0607', title: 'Signed Releases, OCI Images & SBOM Verification', href: `${PORTAL_BASE}/docs/06-guides/0607-signed-releases-oci-and-sbom-verification/` },
    ],
  },
  {
    role: 'App Developer',
    guides: [
      { code: '0613', title: 'Domain Modules, Forma Types & Local CI', href: `${PORTAL_BASE}/docs/06-guides/0613-developer-domain-modules-forma-types-and-local-ci/` },
      { code: '0602', title: 'Build Your First Consumer App in Atelier', href: `${PORTAL_BASE}/docs/06-guides/0602-build-your-first-consumer-app-in-atelier/` },
      { code: '0604', title: 'Local Dev Bootstrap & CLI Reference', href: `${PORTAL_BASE}/docs/06-guides/0604-local-dev-bootstrap-and-cli-reference/` },
      { code: '0608', title: 'MCP Budgets, Task Streaming & Shell Completions', href: `${PORTAL_BASE}/docs/06-guides/0608-mcp-budgets-task-streaming-and-shell-completions/` },
    ],
  },
  {
    role: 'End User',
    guides: [
      { code: '0614', title: 'Surfaces, Authentication & Daily Workflows', href: `${PORTAL_BASE}/docs/06-guides/0614-end-user-surfaces-authentication-and-workflows-guide/` },
    ],
  },
];
