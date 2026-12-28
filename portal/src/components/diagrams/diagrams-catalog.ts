import fs from 'node:fs';
import path from 'node:path';

export type DiagramCategory = 'Architecture' | 'Data & Types' | 'Reactivity' | 'Security & Ops';
export type NodeTone = 'accent' | 'secondary' | 'success' | 'warning' | 'danger' | 'neutral';

export interface DiagramGroup {
  id: string;
  label: string;
  x: number;
  y: number;
  w: number;
  h: number;
  tone?: NodeTone;
}

export interface DiagramNode {
  id: string;
  label: string;
  sublabel: string;
  role: string;
  x: number;
  y: number;
  w: number;
  h: number;
  tone: NodeTone;
  detail: string;
}

export interface DiagramEdge {
  id: string;
  from: string;
  to: string;
  label?: string;
  dashed?: boolean;
  tone?: NodeTone;
}

export interface DiagramStep {
  id: string;
  title: string;
  caption: string;
  focusNodes: string[];
  focusEdges: string[];
}

export interface DiagramSpec {
  number: number;
  slug: string;
  category: DiagramCategory;
  title: string;
  summary: string;
  width?: number;
  height?: number;
  anchors: string[];
  relatedDocs: { label: string; href: string }[];
  groups: DiagramGroup[];
  nodes: DiagramNode[];
  edges: DiagramEdge[];
  steps: DiagramStep[];
}

function resolveDiagramsDir(): string {
  return path.resolve(process.cwd(), '..', '.archify', 'diagrams');
}

export function getAllDiagrams(): DiagramSpec[] {
  const dir = resolveDiagramsDir();
  if (!fs.existsSync(dir)) return [];

  const specs: DiagramSpec[] = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const jsonPath = path.join(dir, entry.name, 'diagram.json');
    if (!fs.existsSync(jsonPath)) continue;
    const parsed = JSON.parse(fs.readFileSync(jsonPath, 'utf8')) as DiagramSpec;
    specs.push(parsed);
  }
  return specs.sort((a, b) => a.number - b.number);
}

export function getDiagramBySlug(slug: string): DiagramSpec {
  const jsonPath = path.join(resolveDiagramsDir(), slug, 'diagram.json');
  return JSON.parse(fs.readFileSync(jsonPath, 'utf8')) as DiagramSpec;
}
