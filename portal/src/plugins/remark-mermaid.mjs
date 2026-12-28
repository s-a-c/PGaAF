/**
 * Remark plugin that intercepts fenced ```mermaid blocks before Expressive Code.
 *
 * 1. Extracts `title:` for `<figcaption>` / `aria-label` and strips hardcoded
 *    YAML theme frontmatter so `MermaidHydrator.astro` applies live `--pgaaf-*`
 *    tokens across all 22 portal themes (including Light and HC AAA modes).
 * 2. Normalizes Mermaid v13 parser quirks (escapes `;` in `sequenceDiagram` text).
 * 3. Automatically orients `flowchart`/`graph` and `stateDiagram` blocks to
 *    minimise the number of shapes in a horizontal layer (`LR` when max nodes per
 *    rank > rank depth, `TB` otherwise).
 * 4. Keeps the unmodified original raw source inside `<details>Mermaid source</details>`.
 */

function escapeHtml(value) {
  return String(value ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function escapeScriptText(value) {
  return String(value ?? '').replace(/<\/script/gi, '<\\/script');
}

function parseMermaidBlock(rawValue) {
  const raw = String(rawValue ?? '').replace(/\r\n/g, '\n');
  const fmMatch = raw.match(/^---\n([\s\S]*?)\n---\n([\s\S]*)$/);
  const frontmatter = fmMatch ? fmMatch[1] : '';
  const body = (fmMatch ? fmMatch[2] : raw).trim();
  const titleMatch = frontmatter.match(/^title:\s*(.+)$/m);
  const title = titleMatch
    ? titleMatch[1].trim().replace(/^['"]|['"]$/g, '')
    : '';

  const normalized = normalizeMermaidBody(body);
  const { body: oriented, orientation } = optimizeMermaidOrientation(normalized);
  return { title, body: oriented, orientation, raw: raw.trim() };
}

/**
 * In `sequenceDiagram`, a literal `;` inside message or `Note` text acts as a
 * statement terminator in Mermaid v13 unless escaped as `#59;`.
 */
function normalizeMermaidBody(body) {
  if (!/^sequenceDiagram\b/m.test(body)) return body;
  return body
    .split('\n')
    .map((line) => {
      const colonIdx = line.indexOf(':');
      if (colonIdx === -1) return line;
      const head = line.slice(0, colonIdx + 1);
      if (!/(?:Note\s+(?:over|left of|right of)|->>|-->>|->|-->|<<->>|<<-->>|-x|--x|-\)|--\))/i.test(head)) {
        return line;
      }
      const tail = line.slice(colonIdx + 1).replace(/;(?!\s*$)/g, '#59;');
      return `${head}${tail}`;
    })
    .join('\n');
}

function computeBestDirection(nodes, edges) {
  if (nodes.size <= 1) return 'TB';
  const indeg = new Map([...nodes].map((n) => [n, 0]));
  const adj = new Map([...nodes].map((n) => [n, []]));
  for (const [u, v] of edges) {
    if (u === v || !adj.has(u) || !indeg.has(v)) continue;
    adj.get(u).push(v);
    indeg.set(v, indeg.get(v) + 1);
  }
  const rank = new Map([...nodes].map((n) => [n, 0]));
  const queue = [...nodes].filter((n) => indeg.get(n) === 0);
  const visited = new Set();
  while (queue.length > 0) {
    const u = queue.shift();
    if (visited.has(u)) continue;
    visited.add(u);
    for (const v of adj.get(u)) {
      if (rank.get(v) < rank.get(u) + 1) rank.set(v, rank.get(u) + 1);
      indeg.set(v, indeg.get(v) - 1);
      if (indeg.get(v) === 0) queue.push(v);
    }
  }
  const perRank = new Map();
  for (const [, r] of rank) perRank.set(r, (perRank.get(r) || 0) + 1);
  const numRanks = perRank.size || 1;
  const maxPerRank = Math.max(1, ...perRank.values());
  // TB/TD places up to `maxPerRank` shapes in one horizontal layer.
  // LR/RL places `numRanks` shapes in one horizontal layer.
  return maxPerRank > numRanks ? 'LR' : 'TB';
}

function optimizeFlowchart(body) {
  const lines = body.split('\n');
  const firstIdx = lines.findIndex((l) => l.trim() && !l.trim().startsWith('%%'));
  if (firstIdx === -1) return { body, orientation: 'default' };
  const headerMatch = lines[firstIdx].trim().match(/^(flowchart|graph)\s+(TB|TD|BT|LR|RL)\b(.*)$/);
  if (!headerMatch) return { body, orientation: 'default' };

  const nodes = new Set();
  const edges = [];
  const arrowRe = /<-->|<==>|<-+->|-\.\s*"[^"]*"\s*\.->|-\.[^-\n]*\.->|-->\|[^|]*\||--[^-\n>]*-->|==[^=\n>]*==>|-->|-.->|==>|---|~~~|--o|--x/;
  const cleanId = (tok) => {
    const t = tok.trim().replace(/^\|[^|]*\|\s*/, '');
    const m = t.match(/^([A-Za-z0-9_-]+)/);
    return m ? m[1] : null;
  };

  for (let i = firstIdx + 1; i < lines.length; i += 1) {
    const line = lines[i].trim();
    if (!line || line.startsWith('%%')) continue;
    if (/^(subgraph\b|end\b|direction\b|classDef\b|class\b|style\b|linkStyle\b|click\b)/.test(line)) continue;
    if (arrowRe.test(line)) {
      const parts = line.split(new RegExp(arrowRe.source, 'g'));
      for (let p = 0; p < parts.length - 1; p += 1) {
        const lefts = parts[p].split('&').map(cleanId).filter(Boolean);
        const rights = parts[p + 1].split('&').map(cleanId).filter(Boolean);
        for (const u of lefts) {
          nodes.add(u);
          for (const v of rights) {
            nodes.add(v);
            if (u !== v) edges.push([u, v]);
          }
        }
      }
      continue;
    }
    const nm = line.match(/^([A-Za-z0-9_-]+)\s*[\[\(\{]/);
    if (nm) nodes.add(nm[1]);
  }

  const bestDir = computeBestDirection(nodes, edges);
  lines[firstIdx] = `${headerMatch[1]} ${bestDir}${headerMatch[3]}`;
  return { body: lines.join('\n'), orientation: bestDir };
}

function optimizeStateDiagram(body) {
  const lines = body.split('\n');
  const firstIdx = lines.findIndex((l) => l.trim() && !l.trim().startsWith('%%'));
  if (firstIdx === -1) return { body, orientation: 'default' };
  if (!/^stateDiagram(-v2)?\b/.test(lines[firstIdx].trim())) return { body, orientation: 'default' };

  const nodes = new Set();
  const edges = [];
  for (let i = firstIdx + 1; i < lines.length; i += 1) {
    const line = lines[i].trim();
    if (!line || line.startsWith('%%')) continue;
    const em = line.match(/^(\[\*\]|[A-Za-z0-9_-]+)\s*-->\s*(\[\*\]|[A-Za-z0-9_-]+)/);
    if (!em) continue;
    const u = em[1] === '[*]' ? '__start__' : em[1];
    const v = em[2] === '[*]' ? '__end__' : em[2];
    nodes.add(u);
    nodes.add(v);
    if (u !== v) edges.push([u, v]);
  }

  const bestDir = computeBestDirection(nodes, edges);
  const filtered = lines.filter((l, i) => i === firstIdx || !/^\s*direction\s+(LR|RL|TB|TD|BT)\s*$/.test(l));
  if (bestDir === 'LR') {
    filtered.splice(firstIdx + 1, 0, '    direction LR');
  }
  return { body: filtered.join('\n'), orientation: bestDir };
}

function optimizeMermaidOrientation(body) {
  if (/^(flowchart|graph)\s+(TB|TD|BT|LR|RL)\b/m.test(body)) {
    return optimizeFlowchart(body);
  }
  if (/^stateDiagram(-v2)?\b/m.test(body)) {
    return optimizeStateDiagram(body);
  }
  return { body, orientation: 'default' };
}

function walk(node, visit) {
  visit(node);
  for (const child of node.children ?? []) {
    walk(child, visit);
  }
}

export default function remarkMermaid() {
  return function transform(tree) {
    let index = 0;

    walk(tree, (node) => {
      if (!node || !Array.isArray(node.children)) return;

      for (let i = 0; i < node.children.length; i += 1) {
        const child = node.children[i];
        if (
          child &&
          child.type === 'code' &&
          typeof child.lang === 'string' &&
          child.lang.trim().toLowerCase() === 'mermaid'
        ) {
          index += 1;
          const { title, body, orientation, raw } = parseMermaidBlock(child.value);
          const diagramId = `pgaaf-mermaid-${index}`;
          const label = title || `Mermaid diagram ${index}`;
          const escapedLabel = escapeHtml(label);
          const escapedTitle = title ? escapeHtml(title) : 'Diagram';
          const escapedRaw = escapeHtml(raw);
          const safeBody = escapeScriptText(body);

          const html = [
            `<figure class="pgaaf-mermaid-figure not-content" data-pgaaf-mermaid data-mermaid-id="${diagramId}" data-mermaid-orientation="${orientation}" role="figure" aria-label="${escapedLabel}">`,
            `<figcaption class="pgaaf-mermaid-head">`,
            `<span class="pgaaf-mermaid-title">${escapedTitle}</span>`,
            `<span class="pgaaf-mermaid-status" data-mermaid-status aria-live="polite">Mermaid · theme-synced</span>`,
            `</figcaption>`,
            `<div class="pgaaf-mermaid-stage" data-mermaid-stage>`,
            `<pre class="pgaaf-mermaid-fallback"><code>${escapedRaw}</code></pre>`,
            `</div>`,
            `<script type="text/plain" data-mermaid-src>${safeBody}</script>`,
            `<details class="pgaaf-mermaid-source-details">`,
            `<summary>Mermaid source</summary>`,
            `<pre class="pgaaf-mermaid-source-pre"><code>${escapedRaw}</code></pre>`,
            `</details>`,
            `</figure>`,
          ].join('');

          node.children[i] = {
            type: 'html',
            value: html,
          };
        }
      }
    });
  };
}
