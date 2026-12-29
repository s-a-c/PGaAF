import fs from 'node:fs';
import path from 'node:path';

export interface NavNode {
  label: string;
  href?: string;
  children?: NavNode[];
  badge?: string;
}

const BASE = '/PGaAF';

const SECTION_LABELS = new Map<string, string>([
  ['03-research', 'Research & Audits'],
  ['05-architecture', 'Architecture Specs'],
  ['06-guides', 'Role & Developer Guides'],
  ['agents', 'Agent Governance'],
  ['superpowers', 'R&D Archive'],
  ['plans', 'Plans'],
  ['specs', 'Specs'],
  ['research', 'Research'],
]);

function readTitle(filePath: string, fallback: string): string {
  try {
    const raw = fs.readFileSync(filePath, 'utf8');
    if (raw.startsWith('---')) {
      const end = raw.indexOf('\n---', 3);
      if (end !== -1) {
        const fm = raw.slice(3, end);
        const m = fm.match(/^title:\s*(.+)$/m);
        if (m) {
          return m[1].trim().replace(/^['"]|['"]$/g, '');
        }
      }
    }
  } catch {
    // Fallback to filename label when unreadable.
  }
  return fallback;
}

function fileHref(docsRoot: string, fullPath: string): string {
  const rel = path.relative(docsRoot, fullPath).split(path.sep).join('/');
  let slug = rel.replace(/\.md$/i, '').toLowerCase();
  if (slug === 'index') slug = '';
  else if (slug.endsWith('/index')) slug = slug.slice(0, -5);
  const tail = slug === '' || slug.endsWith('/') ? slug : `${slug}/`;
  return `${BASE}/docs/${tail}`;
}

function humanize(name: string): string {
  const base = name.replace(/\.md$/i, '');
  return SECTION_LABELS.get(base) ?? base.replace(/[-_]/g, ' ');
}

function buildDirNodes(docsRoot: string, currentDir: string): NavNode[] {
  let entries: fs.Dirent[];
  try {
    entries = fs.readdirSync(currentDir, { withFileTypes: true });
  } catch {
    return [];
  }

  const dirs: fs.Dirent[] = [];
  const files: fs.Dirent[] = [];

  for (const entry of entries) {
    if (entry.name.startsWith('.')) continue;
    if (entry.isDirectory()) dirs.push(entry);
    else if (entry.isFile() && entry.name.endsWith('.md')) files.push(entry);
  }

  dirs.sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }));
  files.sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }));

  const nodes: NavNode[] = [];

  for (const file of files) {
    const full = path.join(currentDir, file.name);
    nodes.push({
      label: readTitle(full, humanize(file.name)),
      href: fileHref(docsRoot, full),
    });
  }

  for (const dir of dirs) {
    const full = path.join(currentDir, dir.name);
    const children = buildDirNodes(docsRoot, full);
    if (children.length > 0) {
      nodes.push({
        label: humanize(dir.name),
        children,
      });
    }
  }

  return nodes;
}

export function buildGlobalNavTree(): NavNode[] {
  const portalRoot = process.cwd();
  const docsRoot = path.resolve(portalRoot, '..', 'docs');
  const docsChildren = buildDirNodes(docsRoot, docsRoot);

  return [
    {
      label: 'Portal Sections',
      children: [
        { label: 'Portal Home', href: `${BASE}/` },
        { label: 'Docs Hub', href: `${BASE}/docs/01-contents/`, badge: 'W1' },
        { label: 'Architecture Lenses', href: `${BASE}/architecture/`, badge: 'W2' },
        { label: '20 Animated Diagrams', href: `${BASE}/diagrams/`, badge: 'W3' },
        { label: 'Complete ERD & DB Schemas', href: `${BASE}/diagrams/erd-and-schemas/`, badge: 'ERD' },
        { label: 'Dataflow Diagrams', href: `${BASE}/diagrams/dataflows/`, badge: 'DFD' },
        { label: '10 Explainer Episodes', href: `${BASE}/explainers/`, badge: 'W3' },
        { label: '3 Infographic Sheets', href: `${BASE}/infographics/`, badge: 'W3' },
        { label: 'Archify Viewer', href: `${BASE}/archify/`, badge: 'W4' },
        { label: 'Graphify Explorer', href: `${BASE}/graphify/`, badge: 'W4' },
        { label: 'Understand-Anything', href: `${BASE}/understand/`, badge: 'W4' },
        { label: 'Understand Dashboard', href: `${BASE}/understand/dashboard/`, badge: 'UA' },
      ],
    },
    {
      label: 'Documentation Tree',
      children: docsChildren,
    },
  ];
}
