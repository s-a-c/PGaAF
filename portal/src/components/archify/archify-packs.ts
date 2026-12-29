import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

function resolvePacksRoot(): string {
  const candidates = [
    path.resolve(process.cwd(), '..', '.archify', 'packs'),
    path.resolve(__dirname, '..', '..', '..', '..', '.archify', 'packs'),
  ];
  for (const c of candidates) {
    if (fs.existsSync(c)) return c;
  }
  return candidates[0];
}

const PACKS_ROOT = resolvePacksRoot();
const BASE = '/PGaAF';

export interface ArchifyPackSummary {
  slug: string;
  title: string;
  category: 'Architecture' | 'Story' | 'ERD' | 'Code Analysis' | 'Explainers';
  description: string;
  date: string;
  metrics: string[];
  publicSvgPaths: string[];
  relatedLinks: Array<{ label: string; href: string }>;
}

export interface ArchitectureDiagramItem {
  id: string;
  shortLabel: string;
  title: string;
  svgUrl: string;
  qualityProfile: string;
  components: Array<{ id: string; type: string; label: string; sublabel: string; sources: string[] }>;
  boundaries: Array<{ kind: string; label: string; wraps: string[] }>;
  connections: Array<{ id: string; from: string; to: string; label: string }>;
  views: Array<{ id: string; label: string; focus: string[] }>;
}

export interface StoryPoint {
  anchor: string;
  via?: string;
  title: string;
  text: string;
  caption: string;
}

export interface StoryScene {
  title: string;
  points: StoryPoint[];
}

export interface StoryPackData {
  title: string;
  intro: string;
  outro: string;
  scenes: StoryScene[];
  flatPoints: Array<StoryPoint & { sceneTitle: string; sceneIndex: number; pointIndex: number }>;
  svgUrls: {
    dark: string;
    light: string;
    stillDark: string;
    stillLight: string;
  };
}

export interface ErdEntity {
  id: string;
  label: string;
  schema: string;
  tag: string;
  attributes: Array<{ name: string; type: string; key?: string }>;
  sources: string[];
}

export interface ErdRelationship {
  id: string;
  from: string;
  to: string;
  label: string;
  fromCardinality: string;
  toCardinality: string;
}

export interface ErdPackData {
  title: string;
  svgUrl: string;
  schemas: string[];
  entities: ErdEntity[];
  relationships: ErdRelationship[];
}

export interface CodeFinding {
  id: string;
  code: string;
  dimension: string;
  severity: string;
  message: string;
  file: string;
  fnName: string;
  line: number;
  status: string;
}

export interface CodeModule {
  id: string;
  label: string;
  files: number;
  loc: number;
  fanIn: number;
  fanOut: number;
  instability: number;
}

export interface CodeAnalysisPackData {
  verdict: string;
  counts: Record<string, number>;
  findings: CodeFinding[];
  groups: Array<{ code: string; severity: string; count: number }>;
  modules: CodeModule[];
  moduleEdgeCount: number;
}

export type ExplainerBlock =
  | { kind: 'h1' | 'h2' | 'h3'; text: string }
  | { kind: 'p'; text: string }
  | { kind: 'ul'; items: string[] }
  | { kind: 'table'; headers: string[]; rows: string[][] }
  | { kind: 'directive'; label: string; text: string };

export interface ExplainerPackData {
  slug: string;
  title: string;
  answerScope: string;
  blocks: ExplainerBlock[];
  sourceCount: number;
}

function readJson<T>(relPath: string): T {
  const full = path.join(PACKS_ROOT, relPath);
  return JSON.parse(fs.readFileSync(full, 'utf8')) as T;
}

function readText(relPath: string): string {
  return fs.readFileSync(path.join(PACKS_ROOT, relPath), 'utf8');
}

function stripArchifySourceRef(text: string): string {
  return text.replace(/\[\]\(source:[^)]+\)/g, '').trim();
}

export function getArchifyPacks(): ArchifyPackSummary[] {
  return [
    {
      slug: 'architecture-pgaaf',
      title: 'PGaAF v3 Architecture Pack',
      category: 'Architecture',
      description:
        'Five curated Dec 24 architecture diagrams covering system overview, 19-crate workspace DAG, causal routing, kernel ERD, and outbox lifecycle.',
      date: '2026-12-24',
      metrics: ['5 diagrams', 'JSON + SVG', 'Showcase profile'],
      publicSvgPaths: [
        `${BASE}/archify/architecture-pgaaf/svg/pgaaf-overview.svg`,
        `${BASE}/archify/architecture-pgaaf/svg/pgaaf-workspace-dag.svg`,
        `${BASE}/archify/architecture-pgaaf/svg/pgaaf-causal-routing.svg`,
        `${BASE}/archify/architecture-pgaaf/svg/pgaaf-kernel-erd.svg`,
        `${BASE}/archify/architecture-pgaaf/svg/pgaaf-outbox-lifecycle.svg`,
      ],
      relatedLinks: [
        { label: '20 Accessible Diagram Pairs', href: `${BASE}/diagrams/` },
        { label: 'Axiom Core Spec (0502)', href: `${BASE}/docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag/` },
      ],
    },
    {
      slug: 'story-pgaaf-architecture',
      title: 'Architecture Story Walkthrough',
      category: 'Story',
      description:
        'Theme-synced animated and static .still.svg walkthrough tracing a request across four scenes and eleven verified architectural points.',
      date: '2026-12-24',
      metrics: ['4 scenes', '11 points', 'Dark/Light + Still'],
      publicSvgPaths: [
        `${BASE}/archify/story-pgaaf-architecture/pgaaf-overview-story-dark.svg`,
        `${BASE}/archify/story-pgaaf-architecture/pgaaf-overview-story-light.svg`,
        `${BASE}/archify/story-pgaaf-architecture/pgaaf-overview-story-still-dark.svg`,
        `${BASE}/archify/story-pgaaf-architecture/pgaaf-overview-story-still-light.svg`,
      ],
      relatedLinks: [
        { label: '10 Explainer Episodes', href: `${BASE}/explainers/` },
        { label: 'Diagram #11 (G-D-C)', href: `${BASE}/diagrams/11-gather-decide-commit-causal/` },
      ],
    },
    {
      slug: 'erd-pgaaf-schemas',
      title: 'PostgreSQL 19 Full Schema ERD',
      category: 'ERD',
      description:
        'Entity-relationship pack spanning all 7 PostgreSQL 19 schemas, 37 tables, and 23 cross-table relationships with SVG output.',
      date: '2026-12-24',
      metrics: ['7 schemas', '37 tables', '23 relationships'],
      publicSvgPaths: [`${BASE}/archify/erd-pgaaf-schemas/svg/pgaaf-schemas.svg`],
      relatedLinks: [
        { label: 'Diagram #6 (Atelier ERD)', href: `${BASE}/diagrams/06-erd-atelier-metamodel/` },
        { label: 'Diagram #7 (B3ZL ERD)', href: `${BASE}/diagrams/07-erd-b3zl-work-ledger/` },
      ],
    },
    {
      slug: 'code-analysis-pgaaf',
      title: 'Rust Static Code Analysis',
      category: 'Code Analysis',
      description:
        'Signals-only rust-syn static analysis snapshot covering 24 compiled module targets, 48 dependency edges, and 76 reviewed diagnostics.',
      date: '2026-12-24',
      metrics: ['0 errors', '24 modules', '76 signals'],
      publicSvgPaths: [],
      relatedLinks: [
        { label: 'Graphify Explorer', href: `${BASE}/graphify/` },
        { label: 'Understand-Anything', href: `${BASE}/understand/` },
      ],
    },
    {
      slug: 'explainer-pgaaf',
      title: 'System Architecture Explainer',
      category: 'Explainers',
      description:
        'Editorial Archify explainer document summarizing pure A4 decisions, zero-driver surfaces, causal routing, and production hardening.',
      date: '2026-12-24',
      metrics: ['11 sources', 'Editorial', 'Markdown spec'],
      publicSvgPaths: [],
      relatedLinks: [
        { label: 'Architecture Lenses', href: `${BASE}/architecture/` },
        { label: 'Episode #1 (Axioms)', href: `${BASE}/explainers/01-axiom-core-and-rejection-gate/` },
      ],
    },
    {
      slug: 'explainer-pgaaf-db-schemas',
      title: 'Database Schemas Explainer',
      category: 'Explainers',
      description:
        'Deep-dive Archify explainer detailing runtime, LedgerDesk, Atelier, and B3ZL PostgreSQL 19 schemas with embedded core ERD metadata.',
      date: '2026-12-24',
      metrics: ['Core ERD JSON', 'PG 19 schemas', 'Markdown spec'],
      publicSvgPaths: [],
      relatedLinks: [
        { label: 'Infographic: Trust & RLS', href: `${BASE}/infographics/session-trust-rls/` },
        { label: 'Full Schema ERD Pack', href: `${BASE}/archify/erd-pgaaf-schemas/` },
      ],
    },
  ];
}

export function loadArchitecturePack(): ArchitectureDiagramItem[] {
  const entries = [
    { id: 'pgaaf-overview', shortLabel: 'Overview' },
    { id: 'pgaaf-workspace-dag', shortLabel: 'Workspace DAG' },
    { id: 'pgaaf-causal-routing', shortLabel: 'Causal Routing' },
    { id: 'pgaaf-kernel-erd', shortLabel: 'Kernel ERD' },
    { id: 'pgaaf-outbox-lifecycle', shortLabel: 'Outbox Lifecycle' },
  ];

  return entries.map(({ id, shortLabel }) => {
    const raw = readJson<Record<string, any>>(`architecture-pgaaf/${id}.json`);
    const components = (raw.components || raw.nodes || []).map((c: any) => ({
      id: String(c.id || ''),
      type: String(c.type || 'component'),
      label: String(c.label || c.id || ''),
      sublabel: String(c.sublabel || ''),
      sources: Array.isArray(c.sources)
        ? c.sources.map((s: any) => (s.line ? `${s.path}:${s.line}` : String(s.path || '')))
        : [],
    }));
    const boundaries = (raw.boundaries || []).map((b: any) => ({
      kind: String(b.kind || 'group'),
      label: String(b.label || ''),
      wraps: Array.isArray(b.wraps) ? b.wraps.map(String) : [],
    }));
    const connections = (raw.connections || raw.edges || []).map((e: any) => ({
      id: String(e.id || `${e.from}-${e.to}`),
      from: String(e.from || e.source || ''),
      to: String(e.to || e.target || ''),
      label: String(e.label || ''),
    }));
    const views = (raw.meta?.views || []).map((v: any) => ({
      id: String(v.id || ''),
      label: String(v.label || ''),
      focus: Array.isArray(v.focus) ? v.focus.map(String) : [],
    }));

    return {
      id,
      shortLabel,
      title: String(raw.meta?.title || shortLabel),
      svgUrl: `${BASE}/archify/architecture-pgaaf/svg/${id}.svg`,
      qualityProfile: String(raw.meta?.quality_profile || 'standard'),
      components,
      boundaries,
      connections,
      views,
    };
  });
}

export function loadStoryPack(): StoryPackData {
  const brief = readJson<{ title: string; intro: string; outro: string; scenes: StoryScene[] }>(
    'story-pgaaf-architecture/brief.json',
  );
  const flatPoints: StoryPackData['flatPoints'] = [];
  brief.scenes.forEach((scene, sceneIndex) => {
    (scene.points || []).forEach((pt, pointIndex) => {
      flatPoints.push({
        ...pt,
        sceneTitle: scene.title,
        sceneIndex,
        pointIndex,
      });
    });
  });

  return {
    title: brief.title,
    intro: brief.intro,
    outro: brief.outro,
    scenes: brief.scenes,
    flatPoints,
    svgUrls: {
      dark: `${BASE}/archify/story-pgaaf-architecture/pgaaf-overview-story-dark.svg`,
      light: `${BASE}/archify/story-pgaaf-architecture/pgaaf-overview-story-light.svg`,
      stillDark: `${BASE}/archify/story-pgaaf-architecture/pgaaf-overview-story-still-dark.svg`,
      stillLight: `${BASE}/archify/story-pgaaf-architecture/pgaaf-overview-story-still-light.svg`,
    },
  };
}

export function loadErdPack(): ErdPackData {
  const raw = readJson<Record<string, any>>('erd-pgaaf-schemas/candidate.json');
  const entities: ErdEntity[] = (raw.entities || []).map((e: any) => {
    const label = String(e.label || e.id || '');
    const schema = label.includes('.') ? label.split('.')[0] : String(e.tag || 'public');
    return {
      id: String(e.id || ''),
      label,
      schema,
      tag: String(e.tag || schema),
      attributes: Array.isArray(e.attributes)
        ? e.attributes.map((a: any) => ({
            name: String(a.name || ''),
            type: String(a.type || ''),
            key: a.key ? String(a.key) : undefined,
          }))
        : [],
      sources: Array.isArray(e.sources)
        ? e.sources.map((s: any) => (s.line ? `${s.path}:${s.line}` : String(s.path || '')))
        : [],
    };
  });

  const schemas = Array.from(new Set(entities.map((e) => e.schema))).sort();
  const relationships: ErdRelationship[] = (raw.relationships || []).map((r: any) => ({
    id: String(r.id || `${r.from}-${r.to}`),
    from: String(r.from || ''),
    to: String(r.to || ''),
    label: String(r.label || ''),
    fromCardinality: String(r.fromCardinality || ''),
    toCardinality: String(r.toCardinality || ''),
  }));

  return {
    title: String(raw.meta?.title || 'PostgreSQL 19 Full Schema ERD'),
    svgUrl: `${BASE}/archify/erd-pgaaf-schemas/svg/pgaaf-schemas.svg`,
    schemas,
    entities,
    relationships,
  };
}

export function loadCodeAnalysisPack(): CodeAnalysisPackData {
  const overview = readJson<Record<string, any>>('code-analysis-pgaaf/analysis/overview.json');
  const findingsDoc = readJson<Record<string, any>>('code-analysis-pgaaf/analysis/findings.json');
  const reviewDoc = readJson<Record<string, any>>('code-analysis-pgaaf/analysis/review.json');
  const moduleGraph = readJson<Record<string, any>>('code-analysis-pgaaf/analysis/module-graph.json');

  const reviewFindings = reviewDoc.findings || {};
  const findings: CodeFinding[] = (findingsDoc.diagnostics || []).map((d: any) => ({
    id: String(d.id || ''),
    code: String(d.code || 'signal'),
    dimension: String(d.dimension || 'general'),
    severity: String(d.severity || 'info'),
    message: String(d.message || ''),
    file: String(d.subject?.file || ''),
    fnName: String(d.subject?.function || ''),
    line: Number(d.subject?.line || 0),
    status: String(reviewFindings[d.id]?.status || 'open'),
  }));

  const groups = (overview.groups || []).map((g: any) => ({
    code: String(g.code || ''),
    severity: String(g.severity || 'info'),
    count: Number(g.count || 0),
  }));

  const modules: CodeModule[] = (moduleGraph.modules || []).map((m: any) => ({
    id: String(m.id || ''),
    label: String(m.label || m.id || ''),
    files: Number(m.files || 0),
    loc: Number(m.loc || 0),
    fanIn: Number(m.fanIn || 0),
    fanOut: Number(m.fanOut || 0),
    instability: Number(m.instability ?? 0),
  }));

  return {
    verdict: String(overview.verdict || 'signals-only'),
    counts: overview.counts || {},
    findings,
    groups,
    modules,
    moduleEdgeCount: Array.isArray(moduleGraph.edges) ? moduleGraph.edges.length : 0,
  };
}

export function loadExplainerPack(slug: 'explainer-pgaaf' | 'explainer-pgaaf-db-schemas'): ExplainerPackData {
  const md = readText(`${slug}/candidate.archify.md`);
  const lines = md.split(/\r?\n/);
  const blocks: ExplainerBlock[] = [];
  let title: string = slug;
  let answerScope = '';
  let sourceCount = 0;

  let i = 0;
  while (i < lines.length) {
    const line = lines[i].trim();
    if (!line) {
      i += 1;
      continue;
    }

    if (line.startsWith('@source ')) {
      sourceCount += 1;
      i += 1;
      continue;
    }
    if (line.startsWith('@answer ')) {
      const m = line.match(/scope="([^"]+)"/);
      answerScope = m ? m[1] : line.slice(8).trim();
      i += 1;
      continue;
    }
    if (line.startsWith('@meta ')) {
      i += 1;
      continue;
    }
    if (line.startsWith('@')) {
      const m = line.match(/^@([a-z-]+)\s+(.*)$/);
      blocks.push({
        kind: 'directive',
        label: m ? m[1] : 'diagram',
        text: m ? m[2].replace(/id=[^\s]+/g, '').replace(/title=/g, '').replace(/"/g, '').trim() : line,
      });
      i += 1;
      continue;
    }

    if (line.startsWith('# ')) {
      const clean = line.slice(2).replace(/\s*\{#[^}]+\}\s*$/, '').trim();
      title = clean;
      blocks.push({ kind: 'h1', text: clean });
      i += 1;
      continue;
    }
    if (line.startsWith('## ')) {
      blocks.push({ kind: 'h2', text: line.slice(3).replace(/\s*\{#[^}]+\}\s*$/, '').trim() });
      i += 1;
      continue;
    }
    if (line.startsWith('### ')) {
      blocks.push({ kind: 'h3', text: line.slice(4).replace(/\s*\{#[^}]+\}\s*$/, '').trim() });
      i += 1;
      continue;
    }

    if (line.startsWith('- ')) {
      const items: string[] = [];
      while (i < lines.length && lines[i].trim().startsWith('- ')) {
        items.push(stripArchifySourceRef(lines[i].trim().slice(2)));
        i += 1;
      }
      blocks.push({ kind: 'ul', items });
      continue;
    }

    if (line.startsWith('|')) {
      const tableLines: string[] = [];
      while (i < lines.length && lines[i].trim().startsWith('|')) {
        tableLines.push(lines[i].trim());
        i += 1;
      }
      const parsedRows = tableLines
        .filter((r) => !/^\|[\s:|-]+\|$/.test(r))
        .map((r) =>
          r
            .replace(/^\|/, '')
            .replace(/\|$/, '')
            .split('|')
            .map((cell) => stripArchifySourceRef(cell.trim())),
        );
      if (parsedRows.length > 0) {
        const hasHeader = tableLines.length > 1 && /^\|[\s:|-]+\|$/.test(tableLines[1]);
        blocks.push({
          kind: 'table',
          headers: hasHeader ? parsedRows[0] : parsedRows[0].map((_, idx) => `Col ${idx + 1}`),
          rows: hasHeader ? parsedRows.slice(1) : parsedRows,
        });
      }
      continue;
    }

    blocks.push({ kind: 'p', text: stripArchifySourceRef(line) });
    i += 1;
  }

  return { slug, title, answerScope, blocks, sourceCount };
}
