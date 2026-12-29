import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { buildGraphifyChunks } from './build-graphify-chunks.mjs';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const PORTAL_ROOT = path.resolve(__dirname, '..');
const REPO_ROOT = path.resolve(PORTAL_ROOT, '..');

const ARCHIFY_ALLOWED_EXT = new Set(['.svg', '.json', '.md', '.html']);

function safeGitHead() {
  try {
    return execFileSync('git', ['rev-parse', 'HEAD'], {
      cwd: REPO_ROOT,
      encoding: 'utf8',
    }).trim();
  } catch {
    return 'unknown';
  }
}

function countLines(filePath) {
  try {
    const content = fs.readFileSync(filePath, 'utf8');
    return content.split(/\r?\n/).length;
  } catch {
    return 0;
  }
}

function walkFiles(dirPath, predicate) {
  const results = [];
  if (!fs.existsSync(dirPath)) return results;
  for (const entry of fs.readdirSync(dirPath, { withFileTypes: true })) {
    const full = path.join(dirPath, entry.name);
    if (entry.isSymbolicLink()) {
      throw new Error(`Forbidden symlink detected inside ${dirPath}: ${full}`);
    }
    if (entry.isDirectory()) {
      results.push(...walkFiles(full, predicate));
    } else if (!predicate || predicate(full)) {
      results.push(full);
    }
  }
  return results.sort();
}

function mirrorArchifyPacks() {
  const packsRoot = path.join(REPO_ROOT, '.archify', 'packs');
  const publicArchify = path.join(PORTAL_ROOT, 'public', 'archify');

  if (!fs.existsSync(packsRoot)) {
    throw new Error(`Missing curated Archify packs directory: ${packsRoot}`);
  }

  fs.rmSync(publicArchify, { recursive: true, force: true });
  fs.mkdirSync(publicArchify, { recursive: true });

  const packDirs = fs
    .readdirSync(packsRoot, { withFileTypes: true })
    .filter((entry) => {
      if (entry.isSymbolicLink()) {
        throw new Error(`Forbidden symlink inside .archify/packs/: ${entry.name}`);
      }
      return entry.isDirectory() && !entry.name.startsWith('.');
    })
    .map((entry) => entry.name)
    .sort();

  const packEntries = [];
  let totalFiles = 0;
  let totalBytes = 0;

  for (const packName of packDirs) {
    const srcPackDir = path.join(packsRoot, packName);
    const dstPackDir = path.join(publicArchify, packName);
    const files = walkFiles(srcPackDir, (f) =>
      ARCHIFY_ALLOWED_EXT.has(path.extname(f).toLowerCase()),
    );

    let packBytes = 0;
    const svgs = [];
    const relFiles = [];

    for (const srcFile of files) {
      const rel = path.relative(srcPackDir, srcFile).split(path.sep).join('/');
      const dstFile = path.join(dstPackDir, rel);
      fs.mkdirSync(path.dirname(dstFile), { recursive: true });
      fs.copyFileSync(srcFile, dstFile);
      const stat = fs.statSync(srcFile);
      packBytes += stat.size;
      totalBytes += stat.size;
      totalFiles += 1;
      relFiles.push(rel);
      if (rel.toLowerCase().endsWith('.svg')) {
        svgs.push(`/PGaAF/archify/${packName}/${rel}`);
      }
    }

    packEntries.push({
      slug: packName,
      fileCount: relFiles.length,
      bytes: packBytes,
      svgs,
      files: relFiles,
    });
  }

  const manifest = {
    schemaVersion: 1,
    generatedAt: new Date().toISOString(),
    packCount: packEntries.length,
    totalFiles,
    totalBytes,
    packs: packEntries,
  };

  const manifestText = `${JSON.stringify(manifest, null, 2)}\n`;
  fs.writeFileSync(path.join(packsRoot, 'packs-manifest.json'), manifestText, 'utf8');
  fs.writeFileSync(path.join(publicArchify, 'packs-manifest.json'), manifestText, 'utf8');

  console.log(
    `refresh-graphs [archify]: mirrored ${packEntries.length} pack(s), ${totalFiles} file(s), ${(totalBytes / 1024).toFixed(1)}KB`,
  );
  return manifest;
}

function parseWorkspaceMembers(cargoTomlText) {
  const membersMatch = cargoTomlText.match(/members\s*=\s*\[([\s\S]*?)\]/);
  if (!membersMatch) return [];
  return Array.from(membersMatch[1].matchAll(/"([^"]+)"/g), (m) => m[1]);
}

function parseCargoNameAndDeps(cargoTomlText) {
  const nameMatch = cargoTomlText.match(/^name\s*=\s*"([^"]+)"/m);
  const name = nameMatch ? nameMatch[1] : '';
  const deps = new Set();

  let inDeps = false;
  for (const rawLine of cargoTomlText.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) continue;
    if (line.startsWith('[')) {
      inDeps =
        /^\[dependencies\]$/.test(line) ||
        /^\[dev-dependencies\]$/.test(line) ||
        /^\[build-dependencies\]$/.test(line) ||
        /^\[target\..+\.(?:dev-)?dependencies\]$/.test(line);
      continue;
    }
    if (!inDeps) continue;
    const m = line.match(/^([a-zA-Z0-9_-]+)\s*=\s*(.+)$/);
    if (!m) continue;
    const depKey = m[1];
    const rhs = m[2];
    const pkgMatch = rhs.match(/package\s*=\s*"([^"]+)"/);
    deps.add(pkgMatch ? pkgMatch[1] : depKey);
  }
  return { name, deps: Array.from(deps) };
}

function complexityFromLoc(loc) {
  if (loc >= 2500) return 'complex';
  if (loc >= 600) return 'moderate';
  return 'simple';
}

function extractCrateRole(crateRel, crateName) {
  if (crateRel === 'crates/core-axioms') {
    return {
      layer: 'layer:axiom-core',
      summary:
        'Dependency-free Axiom Core defining A1–A8 invariants, CausalToken (timeline_id, lsn), and error taxonomy types.',
      tags: ['rust', 'axiom-core', 'zero-deps'],
    };
  }
  if (crateRel.startsWith('crates/decisions/')) {
    const domain = path.basename(crateRel);
    return {
      layer: 'layer:domain-decisions',
      summary: `Pure Axiom A4 zero-I/O decision crate for the ${domain} domain enforcing Gather-Decide-Commit purity.`,
      tags: ['rust', 'decision', 'axiom-a4', domain],
    };
  }
  if (crateRel === 'crates/forma') {
    return {
      layer: 'layer:forma-and-strata',
      summary:
        'Forma model compiler translating TOML schemas to FormaIR, 3VL-checked SQL DDL packages, Rust ADTs, and OpenAPI/MCP contracts.',
      tags: ['rust', 'forma', 'compiler', '3vl'],
    };
  }
  if (crateRel === 'crates/strata') {
    return {
      layer: 'layer:forma-and-strata',
      summary:
        'PostgreSQL 19 runtime driver crate providing BoundedManager pooling, CausalReadRouter (WAIT FOR LSN), quotas, and KekRing AEAD crypto.',
      tags: ['rust', 'strata', 'postgresql-19', 'crypto'],
    };
  }
  if (crateRel === 'crates/foundation') {
    return {
      layer: 'layer:surfaces-and-foundation',
      summary:
        'Driver-free surface foundation providing ProblemDetails, P0009 ConflictContext envelopes, and shared discovery types.',
      tags: ['rust', 'foundation', 'zero-driver', 'contracts'],
    };
  }
  if (crateRel.startsWith('crates/surfaces/')) {
    const surface = path.basename(crateRel);
    return {
      layer: 'layer:surfaces-and-foundation',
      summary: `Zero-driver ${surface} leaf surface crate projecting runtime.discover_surface() 3.3 contracts without linking a PG driver.`,
      tags: ['rust', 'surface', 'zero-driver', surface],
    };
  }
  if (crateRel.startsWith('crates/bin/')) {
    const bin = path.basename(crateRel);
    const descs = {
      gateway:
        'Axum gateway binary serving HTTP, MCP, Web, SSE backfill, policy-epoch eviction, and the dual-use outbox worker.',
      cli: 'Operator and developer CLI binary hosting Forma/runtime commands, TUI launch, and Rex live pane integration.',
      'dba-ops':
        'Direct mTLS operator binary for migrations, PITR drills, REPACK (CONCURRENTLY), KEK rotation, and tenant offboarding.',
    };
    return {
      layer: 'layer:binaries-and-conformance',
      summary: descs[bin] || `Executable binary crate ${crateName}.`,
      tags: ['rust', 'binary', bin],
    };
  }
  return {
    layer: 'layer:binaries-and-conformance',
    summary:
      'Conformance test suite asserting Axiom A1–A8 workspace DAG purity, zero-driver surface isolation, and contract parity.',
    tags: ['rust', 'conformance', 'tests'],
  };
}

function summarizeSqlFile(filePath, relPath) {
  const text = fs.readFileSync(filePath, 'utf8');
  const tables = Array.from(
    text.matchAll(/CREATE\s+TABLE(?:\s+IF\s+NOT\s+EXISTS)?\s+([a-zA-Z0-9_."]+)/gi),
    (m) => m[1],
  );
  const fns = Array.from(
    text.matchAll(/CREATE\s+(?:OR\s+REPLACE\s+)?FUNCTION\s+([a-zA-Z0-9_."]+)/gi),
    (m) => m[1],
  );
  const uniqueTables = [...new Set(tables)];
  const uniqueFns = [...new Set(fns)];
  const loc = countLines(filePath);
  const base = path.basename(relPath);
  const summary = uniqueTables.length
    ? `${base} defines ${uniqueTables.length} table(s) and ${uniqueFns.length} function(s) (${loc} lines).`
    : `${base} defines ${uniqueFns.length} function(s) and policy/role setup (${loc} lines).`;
  return { loc, summary, tables: uniqueTables.length, functions: uniqueFns.length };
}

function countGraphifyByPrefix(graphPath) {
  const counts = new Map();
  if (!fs.existsSync(graphPath)) return counts;
  const g = JSON.parse(fs.readFileSync(graphPath, 'utf8'));
  for (const n of g.nodes || []) {
    const sf = n.source_file || '';
    const parts = sf.split('/');
    if (parts[0] === 'crates' && parts.length >= 3) {
      const key =
        parts[1] === 'surfaces' || parts[1] === 'decisions' || parts[1] === 'bin'
          ? `crates/${parts[1]}/${parts[2]}`
          : `crates/${parts[1]}`;
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
  }
  return counts;
}

function synthesizeUnderstandGraph() {
  const gitCommitHash = safeGitHead();
  const rootCargoPath = path.join(REPO_ROOT, 'Cargo.toml');
  const rootCargoText = fs.readFileSync(rootCargoPath, 'utf8');
  const members = parseWorkspaceMembers(rootCargoText);
  const graphifyCounts = countGraphifyByPrefix(path.join(REPO_ROOT, 'graphify-out', 'graph.json'));

  const nodes = [];
  const nodeIds = new Set();
  const edges = [];
  const edgeKeys = new Set();
  const layerBuckets = new Map();

  const layerDefs = [
    {
      id: 'layer:axiom-core',
      name: 'Axiom Core (A1–A8)',
      description: 'Dependency-free core invariants, CausalToken types, and contract primitives.',
    },
    {
      id: 'layer:kernel-sql',
      name: 'PostgreSQL 19 Kernel SQL',
      description: 'Least-privilege roles, runtime schema, FORCE RLS, and app schemas (LedgerDesk, Atelier, B3ZL).',
    },
    {
      id: 'layer:domain-decisions',
      name: 'Pure Decision Crates (A4)',
      description: 'Zero-I/O pure business logic crates for LedgerDesk, Atelier, and B3ZL.',
    },
    {
      id: 'layer:forma-and-strata',
      name: 'Forma Compiler & Strata Driver',
      description: 'TOML-to-SQL/ADT compiler, 3VL linting, BoundedManager pooling, causal routing, and KekRing AEAD.',
    },
    {
      id: 'layer:surfaces-and-foundation',
      name: 'Foundation & 8 Zero-Driver Surfaces',
      description: 'Shared ProblemDetails/ConflictContext envelopes and all 8 driver-free leaf surface crates.',
    },
    {
      id: 'layer:binaries-and-conformance',
      name: 'Binaries & Conformance',
      description: 'Executable gateway, CLI, mTLS dba-ops binaries, and static DAG conformance suite.',
    },
    {
      id: 'layer:optional-gate5-seams',
      name: 'Gate 5 Optional Adapter Seams',
      description: 'Isolated opt-in PostgreSQL extensions (contrib, pgaudit, pgvector, pg_partman, PostGIS).',
    },
    {
      id: 'layer:governance-ci-and-portal',
      name: 'Governance, CI Lanes & Portal',
      description: 'Architecture specs, Archify boundary config, separated A8/Portal CI workflows, and Astro 7 portal.',
    },
  ];

  for (const l of layerDefs) layerBuckets.set(l.id, []);

  function addNode(node, layerId) {
    if (nodeIds.has(node.id)) return;
    nodeIds.add(node.id);
    nodes.push(node);
    if (layerBuckets.has(layerId)) {
      layerBuckets.get(layerId).push(node.id);
    }
  }

  function addEdge(source, target, type, description, weight = 0.6, direction = 'forward') {
    if (!nodeIds.has(source) || !nodeIds.has(target) || source === target) return;
    const key = `${source}|${target}|${type}`;
    if (edgeKeys.has(key)) return;
    edgeKeys.add(key);
    const normWeight = Math.min(1, Math.max(0.1, weight > 1 ? weight / 3 : weight));
    edges.push({
      source,
      target,
      type,
      direction,
      description,
      weight: Number(normWeight.toFixed(2)),
    });
  }

  // 1. All 19 Rust workspace crates
  const crateNameToId = new Map();
  const crateDepsPending = [];

  for (const rel of members) {
    const cargoPath = path.join(REPO_ROOT, rel, 'Cargo.toml');
    if (!fs.existsSync(cargoPath)) continue;
    const cargoText = fs.readFileSync(cargoPath, 'utf8');
    const { name, deps } = parseCargoNameAndDeps(cargoText);
    const rsFiles = walkFiles(path.join(REPO_ROOT, rel), (f) => f.endsWith('.rs'));
    const loc = rsFiles.reduce((acc, f) => acc + countLines(f), 0);
    const role = extractCrateRole(rel, name);
    const symbolCount = graphifyCounts.get(rel) ?? 0;
    const id = `file:${rel}/Cargo.toml`;

    addNode(
      {
        id,
        type: 'file',
        name,
        filePath: `${rel}/Cargo.toml`,
        lineRange: [1, countLines(cargoPath)],
        summary: `${role.summary} (${rsFiles.length} Rust file(s), ${loc} LOC${symbolCount ? `, ${symbolCount} Graphify symbols` : ''}).`,
        tags: role.tags,
        complexity: complexityFromLoc(loc),
      },
      role.layer,
    );

    crateNameToId.set(name, id);
    crateDepsPending.push({ id, name, rel, deps });
  }

  for (const entry of crateDepsPending) {
    for (const depName of entry.deps) {
      const targetId = crateNameToId.get(depName);
      if (targetId) {
        addEdge(entry.id, targetId, 'depends_on', `${entry.name} depends on ${depName}`, 2);
      }
    }
  }

  // 2. Kernel SQL modules
  const kernelSqlDir = path.join(REPO_ROOT, 'sql', 'kernel');
  const kernelSqlFiles = fs
    .readdirSync(kernelSqlDir)
    .filter((f) => f.endsWith('.sql'))
    .sort();
  for (const file of kernelSqlFiles) {
    const full = path.join(kernelSqlDir, file);
    const rel = `sql/kernel/${file}`;
    const info = summarizeSqlFile(full, rel);
    addNode(
      {
        id: `schema:${rel}`,
        type: 'schema',
        name: file,
        filePath: rel,
        lineRange: [1, info.loc],
        summary: info.summary,
        tags: ['sql', 'postgresql-19', 'kernel', 'force-rls'],
        complexity: complexityFromLoc(info.loc),
      },
      'layer:kernel-sql',
    );
  }

  // 3. Gate 5 Optional Seam SQL modules
  const seamsSqlDir = path.join(REPO_ROOT, 'sql', 'seams');
  const seamFiles = fs
    .readdirSync(seamsSqlDir)
    .filter((f) => f.endsWith('.sql'))
    .sort();
  for (const file of seamFiles) {
    const full = path.join(seamsSqlDir, file);
    const rel = `sql/seams/${file}`;
    const info = summarizeSqlFile(full, rel);
    const isPostgis = file.includes('postgis');
    addNode(
      {
        id: `resource:${rel}`,
        type: 'resource',
        name: file,
        filePath: rel,
        lineRange: [1, info.loc],
        summary: `${info.summary} Optional Gate 5 adapter seam${isPostgis ? ' (isolated GPL-2.0+ boundary).' : '.'}`,
        tags: ['sql', 'gate-5-seam', 'optional', isPostgis ? 'gpl-isolated' : 'permissive'],
        complexity: complexityFromLoc(info.loc),
      },
      'layer:optional-gate5-seams',
    );
  }

  // 4. Forma domain packages
  for (const pkg of ['atelier', 'b3zl', 'ledgerdesk']) {
    const rel = `forma/${pkg}/forma.toml`;
    const full = path.join(REPO_ROOT, rel);
    if (!fs.existsSync(full)) continue;
    const modelsDir = path.join(REPO_ROOT, 'forma', pkg, 'models');
    const modelFiles = fs.existsSync(modelsDir)
      ? fs.readdirSync(modelsDir).filter((f) => f.endsWith('.toml'))
      : [];
    addNode(
      {
        id: `config:${rel}`,
        type: 'config',
        name: `forma/${pkg}`,
        filePath: rel,
        lineRange: [1, countLines(full)],
        summary: `Forma declarative model package for ${pkg} (${modelFiles.length} model file(s)) compiled into SQL DDL and Rust ADTs.`,
        tags: ['forma', 'toml', 'schema-source', pkg],
        complexity: modelFiles.length >= 4 ? 'complex' : 'moderate',
      },
      'layer:forma-and-strata',
    );
  }

  // 5. Governance, CI, and Portal nodes
  const extraNodes = [
    {
      id: 'config:archify.config.json',
      type: 'config',
      name: 'archify.config.json',
      filePath: 'archify.config.json',
      summary: 'Archify layer-boundary contract enforcing zero-driver surfaces, pure A4 decisions, and Axiom Core isolation.',
      tags: ['archify', 'boundaries', 'governance'],
      complexity: 'simple',
    },
    {
      id: 'document:GLOSSARY.md',
      type: 'document',
      name: 'GLOSSARY.md',
      filePath: 'GLOSSARY.md',
      summary: 'Canonical PGaAF v3 domain glossary governing platform and portal terminology.',
      tags: ['docs', 'glossary', 'v3-canonical'],
      complexity: 'moderate',
    },
    {
      id: 'document:docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md',
      type: 'document',
      name: '0502 Axiom Core & DAG',
      filePath: 'docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md',
      summary: 'Core architecture spec locking Axioms A1–A8, the 5-Gate Rejection Gate, and the 19-crate workspace DAG.',
      tags: ['docs', 'spec', 'axioms'],
      complexity: 'complex',
    },
    {
      id: 'document:docs/05-architecture/0565-documentation-initiative-orchestrator-design.md',
      type: 'document',
      name: '0565 Portal Architecture',
      filePath: 'docs/05-architecture/0565-documentation-initiative-orchestrator-design.md',
      summary: 'Documentation portal design locking Astro 7 + Starlight + Bun, 20 v3 diagrams, Dual-Mode graph viewers, and CI isolation.',
      tags: ['docs', 'spec', 'portal', 'i-3'],
      complexity: 'complex',
    },
    {
      id: 'document:docs/05-architecture/0567-portal-ui-and-editorial-design-decisions.md',
      type: 'document',
      name: '0567 Portal UI & Tokens',
      filePath: 'docs/05-architecture/0567-portal-ui-and-editorial-design-decisions.md',
      summary: 'Stage 2 design record locking 10 explainers, 3 infographic sheets, HC AAA tokens, and .archify/ tracking.',
      tags: ['docs', 'spec', 'wcag-aaa', 'i-3'],
      complexity: 'moderate',
    },
    {
      id: 'pipeline:scripts/local-ci.sh',
      type: 'pipeline',
      name: 'scripts/local-ci.sh',
      filePath: 'scripts/local-ci.sh',
      summary: 'Local CI runner executing 7 isolated Rust and PG 19 lanes (static, archify, gui-slint, pg19, seams, chaos, pitr).',
      tags: ['ci', 'local-ci', 'axiom-a8'],
      complexity: 'moderate',
    },
    {
      id: 'pipeline:.github/workflows/ci.yml',
      type: 'pipeline',
      name: 'ci.yml (Rust + PG 19)',
      filePath: '.github/workflows/ci.yml',
      summary: 'Axiom A8 headless Rust and PostgreSQL 19 CI workflow strictly isolated from Bun, Node, and Astro.',
      tags: ['ci', 'github-actions', 'axiom-a8'],
      complexity: 'moderate',
    },
    {
      id: 'pipeline:.github/workflows/portal.yml',
      type: 'pipeline',
      name: 'portal.yml (Pages CI)',
      filePath: '.github/workflows/portal.yml',
      summary: 'Isolated Portal CI Lane running Bun type-check, Astro build, A8 isolation check, and GitHub Pages deploy.',
      tags: ['ci', 'github-pages', 'portal'],
      complexity: 'simple',
    },
    {
      id: 'config:portal/astro.config.mjs',
      type: 'config',
      name: 'portal/astro.config.mjs',
      filePath: 'portal/astro.config.mjs',
      summary: 'Astro 7 + Starlight 0.43 configuration mounting single-source docs/ at /PGaAF/ with 22-theme bootstrap and Mermaid plugins.',
      tags: ['portal', 'astro', 'starlight', 'themes'],
      complexity: 'moderate',
    },
  ];

  for (const item of extraNodes) {
    const full = path.join(REPO_ROOT, item.filePath);
    if (!fs.existsSync(full)) continue;
    addNode({ ...item, lineRange: [1, countLines(full)] }, 'layer:governance-ci-and-portal');
  }

  // Semantic architectural edges
  addEdge(
    'file:crates/forma/Cargo.toml',
    'config:forma/atelier/forma.toml',
    'transforms',
    'Compiles Atelier TOML models into FormaPackage SQL & Rust ADTs',
    2,
  );
  addEdge(
    'file:crates/forma/Cargo.toml',
    'config:forma/b3zl/forma.toml',
    'transforms',
    'Compiles B3ZL TOML models into FormaPackage SQL & Rust ADTs',
    2,
  );
  addEdge(
    'file:crates/forma/Cargo.toml',
    'config:forma/ledgerdesk/forma.toml',
    'transforms',
    'Compiles LedgerDesk TOML models into FormaPackage SQL & Rust ADTs',
    2,
  );

  addEdge(
    'config:forma/ledgerdesk/forma.toml',
    'schema:sql/kernel/03_ledgerdesk_reference.sql',
    'defines_schema',
    'Generates reference SQL schema for LedgerDesk',
    2,
  );
  addEdge(
    'config:forma/atelier/forma.toml',
    'schema:sql/kernel/04_atelier_app.sql',
    'defines_schema',
    'Generates Atelier metamodel and projection SQL schema',
    2,
  );
  addEdge(
    'config:forma/b3zl/forma.toml',
    'schema:sql/kernel/05_b3zl_app.sql',
    'defines_schema',
    'Generates B3ZL work ledger and temporal DAG SQL schema',
    2,
  );

  for (const sql of ['02_runtime_schema.sql', '03_ledgerdesk_reference.sql', '04_atelier_app.sql', '05_b3zl_app.sql']) {
    addEdge(
      `schema:sql/kernel/${sql}`,
      'schema:sql/kernel/01_roles_and_extensions.sql',
      'depends_on',
      `${sql} executes under least-privilege roles defined in 01_roles_and_extensions.sql`,
      1,
    );
  }

  addEdge(
    'file:crates/strata/Cargo.toml',
    'schema:sql/kernel/02_runtime_schema.sql',
    'reads_from',
    'Executes Gather-Decide-Commit SQL, LISTEN/NOTIFY, and SSE backfill against runtime schema',
    3,
  );
  addEdge(
    'file:crates/bin/gateway/Cargo.toml',
    'schema:sql/kernel/02_runtime_schema.sql',
    'writes_to',
    'Commits tenant commands, idempotency receipts, and outbox rows via pgaaf_gateway_role',
    3,
  );
  addEdge(
    'file:crates/bin/dba-ops/Cargo.toml',
    'schema:sql/kernel/02_runtime_schema.sql',
    'migrates',
    'Applies expand/contract migrations, PITR drills, REPACK, and key rotations via mTLS',
    2,
  );

  for (const file of seamFiles) {
    addEdge(
      `resource:sql/seams/${file}`,
      'schema:sql/kernel/02_runtime_schema.sql',
      'depends_on',
      `Optional Gate 5 seam ${file} extends the kernel contract without entering core A8`,
      1,
    );
  }
  addEdge(
    'resource:sql/seams/05_b3zl_vector_seam.sql',
    'schema:sql/kernel/05_b3zl_app.sql',
    'related',
    'Adds optional pgvector semantic search seam alongside b3zl.bead',
    1,
  );

  addEdge(
    'config:archify.config.json',
    'file:crates/conformance/Cargo.toml',
    'configures',
    'Aligns Archify layer rules with static DAG conformance tests',
    2,
  );
  addEdge(
    'document:docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md',
    'file:crates/core-axioms/Cargo.toml',
    'documents',
    'Specifies Axioms A1–A8 and zero-dependency core-axioms contract',
    2,
  );
  addEdge(
    'document:docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md',
    'config:archify.config.json',
    'documents',
    'Defines workspace DAG constraints enforced by archify.config.json',
    2,
  );
  addEdge(
    'document:docs/05-architecture/0565-documentation-initiative-orchestrator-design.md',
    'config:portal/astro.config.mjs',
    'documents',
    'Locks unified portal routes, themes, dual-mode graph viewers, and /PGaAF/ base path',
    2,
  );
  addEdge(
    'document:docs/05-architecture/0567-portal-ui-and-editorial-design-decisions.md',
    'config:portal/astro.config.mjs',
    'documents',
    'Locks 10 explainers, 3 infographic sheets, HC AAA tokens, and .archify/ tracking',
    2,
  );
  addEdge(
    'document:GLOSSARY.md',
    'file:crates/core-axioms/Cargo.toml',
    'documents',
    'Defines canonical v3 domain vocabulary implemented across core-axioms',
    1,
  );
  addEdge(
    'pipeline:scripts/local-ci.sh',
    'file:crates/conformance/Cargo.toml',
    'validates',
    'Runs static and archify CI lanes against workspace conformance tests',
    2,
  );
  addEdge(
    'pipeline:.github/workflows/ci.yml',
    'pipeline:scripts/local-ci.sh',
    'triggers',
    'Executes isolated Axiom A8 Rust + PostgreSQL 19 verification lanes',
    2,
  );
  addEdge(
    'pipeline:.github/workflows/portal.yml',
    'config:portal/astro.config.mjs',
    'deploys',
    'Builds and deploys the isolated Astro 7 portal to GitHub Pages (/PGaAF/)',
    2,
  );
  addEdge(
    'pipeline:.github/workflows/portal.yml',
    'pipeline:.github/workflows/ci.yml',
    'validates',
    'Runs verify-a8-isolation.mjs to confirm ci.yml remains free of Bun/Node/Astro',
    1,
  );

  // Build final layers array (every file-level node assigned to exactly 1 layer).
  const layers = layerDefs.map((def) => ({
    id: def.id,
    name: def.name,
    description: def.description,
    nodeIds: layerBuckets.get(def.id) || [],
  }));

  // 8-step guided tour over verified PGaAF v3 architecture.
  const tour = [
    {
      order: 1,
      title: 'Axiom Core (A1–A8) & Vocabulary',
      description:
        'Start with dependency-free core-axioms and the 0502 spec to see the invariants, CausalToken (timeline_id, lsn), and canonical glossary that govern every crate.',
      nodeIds: [
        'file:crates/core-axioms/Cargo.toml',
        'document:docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md',
        'document:GLOSSARY.md',
      ],
      languageLesson:
        'Rust workspace DAG isolation keeps core-axioms dependency-free so domain rules stay portable across servers and tests.',
    },
    {
      order: 2,
      title: 'PostgreSQL 19 Kernel & FORCE RLS',
      description:
        'Inspect least-privilege PG 19 roles, the runtime kernel schema, and the three application schemas (LedgerDesk, Atelier, B3ZL).',
      nodeIds: [
        'schema:sql/kernel/01_roles_and_extensions.sql',
        'schema:sql/kernel/02_runtime_schema.sql',
        'schema:sql/kernel/04_atelier_app.sql',
        'schema:sql/kernel/05_b3zl_app.sql',
      ],
      languageLesson:
        'Security-definer seams and FORCE RLS isolate tenants inside PostgreSQL rather than relying on ad-hoc application WHERE clauses.',
    },
    {
      order: 3,
      title: 'Pure Axiom A4 Decision Crates',
      description:
        'Explore LedgerDesk, Atelier, and B3ZL decision crates: pure functions that validate invariants and compute state transitions with zero I/O.',
      nodeIds: [
        'file:crates/decisions/ledgerdesk/Cargo.toml',
        'file:crates/decisions/atelier/Cargo.toml',
        'file:crates/decisions/b3zl/Cargo.toml',
      ],
    },
    {
      order: 4,
      title: 'Forma Compiler & Strata PG Driver',
      description:
        'Trace TOML schema sources compiled by Forma into SQL DDL and Rust ADTs, then executed through Strata pooling, causal routing, and KekRing AEAD crypto.',
      nodeIds: [
        'file:crates/forma/Cargo.toml',
        'config:forma/atelier/forma.toml',
        'config:forma/b3zl/forma.toml',
        'file:crates/strata/Cargo.toml',
      ],
    },
    {
      order: 5,
      title: 'Foundation & Zero-Driver Leaf Surfaces',
      description:
        'Review pgaaf-foundation envelopes (ProblemDetails, P0009 ConflictContext) and the eight driver-free leaf surfaces projecting discover_surface() 3.3.',
      nodeIds: [
        'file:crates/foundation/Cargo.toml',
        'file:crates/surfaces/cli/Cargo.toml',
        'file:crates/surfaces/http/Cargo.toml',
        'file:crates/surfaces/mcp/Cargo.toml',
        'file:crates/surfaces/web/Cargo.toml',
        'file:crates/surfaces/tui/Cargo.toml',
        'file:crates/surfaces/a2ui/Cargo.toml',
        'file:crates/surfaces/rex/Cargo.toml',
        'file:crates/surfaces/desktop-slint/Cargo.toml',
      ],
    },
    {
      order: 6,
      title: 'Executable Binaries & Conformance',
      description:
        'See how gateway, cli, and mTLS dba-ops assemble Strata, decisions, and surfaces — verified by static DAG conformance tests.',
      nodeIds: [
        'file:crates/bin/gateway/Cargo.toml',
        'file:crates/bin/cli/Cargo.toml',
        'file:crates/bin/dba-ops/Cargo.toml',
        'file:crates/conformance/Cargo.toml',
      ],
    },
    {
      order: 7,
      title: 'Gate 5 Optional Adapter Seams',
      description:
        'Optional extensions (pgaudit, pgvector, pg_partman, contrib, and GPL-2.0+ isolated PostGIS) live cleanly under sql/seams/ outside core A8.',
      nodeIds: [
        'resource:sql/seams/02_pgaudit_seam.sql',
        'resource:sql/seams/03_pgvector_rls_seam.sql',
        'resource:sql/seams/04_pg_partman_a3_seam.sql',
        'resource:sql/seams/06_postgis_spatial_seam.sql',
      ],
    },
    {
      order: 8,
      title: 'Separated A8 CI & Documentation Portal',
      description:
        'Verify how local-ci.sh and ci.yml stay strictly Rust + PG 19 while portal.yml builds and publishes this unified Astro 7 portal to /PGaAF/.',
      nodeIds: [
        'pipeline:scripts/local-ci.sh',
        'pipeline:.github/workflows/ci.yml',
        'pipeline:.github/workflows/portal.yml',
        'config:portal/astro.config.mjs',
      ],
    },
  ].map((step) => ({
    ...step,
    nodeIds: step.nodeIds.filter((id) => nodeIds.has(id)),
  }));

  const analyzedAt = new Date().toISOString();
  const knowledgeGraph = {
    version: '1.0.0',
    kind: 'codebase',
    project: {
      name: 'PGaAF v3',
      languages: ['rust', 'sql', 'toml', 'typescript', 'astro', 'markdown'],
      frameworks: ['postgresql-19', 'axum', 'ratatui', 'slint', 'astro-7', 'starlight'],
      description:
        'Server-only PostgreSQL 19.0 and 19-crate Rust 2024 transactional platform with eight zero-driver surfaces, pure Axiom A4 decisions, and an isolated Astro 7 documentation portal.',
      analyzedAt,
      gitCommitHash,
    },
    nodes,
    edges,
    layers,
    tour,
  };

  const uaDir = path.join(REPO_ROOT, '.ua');
  const publicUnderstandDir = path.join(PORTAL_ROOT, 'public', 'understand');
  fs.mkdirSync(uaDir, { recursive: true });
  fs.mkdirSync(publicUnderstandDir, { recursive: true });

  const graphText = `${JSON.stringify(knowledgeGraph, null, 2)}\n`;
  fs.writeFileSync(path.join(uaDir, 'knowledge-graph.json'), graphText, 'utf8');
  fs.writeFileSync(path.join(publicUnderstandDir, 'knowledge-graph.json'), graphText, 'utf8');

  const meta = {
    lastAnalyzedAt: analyzedAt,
    gitCommitHash,
    version: '1.0.0',
    analyzedFiles: nodes.length,
    generator: 'portal/scripts/refresh-graphs.mjs',
  };
  const metaText = `${JSON.stringify(meta, null, 2)}\n`;
  fs.writeFileSync(path.join(uaDir, 'meta.json'), metaText, 'utf8');
  fs.writeFileSync(path.join(publicUnderstandDir, 'meta.json'), metaText, 'utf8');

  const configPath = path.join(uaDir, 'config.json');
  if (!fs.existsSync(configPath)) {
    fs.writeFileSync(
      configPath,
      `${JSON.stringify({ autoUpdate: false, outputLanguage: 'en' }, null, 2)}\n`,
      'utf8',
    );
  }

  console.log(
    `refresh-graphs [understand]: ${nodes.length} nodes, ${edges.length} edges, ${layers.length} layers, ${tour.length} tour steps (${(Buffer.byteLength(graphText) / 1024).toFixed(1)}KB)`,
  );

  return {
    nodes: nodes.length,
    edges: edges.length,
    layers: layers.length,
    tourSteps: tour.length,
    bytes: Buffer.byteLength(graphText),
    gitCommitHash,
  };
}

export function refreshAllGraphs() {
  const archify = mirrorArchifyPacks();
  const graphify = buildGraphifyChunks({ repoRoot: REPO_ROOT, portalRoot: PORTAL_ROOT });
  const understand = synthesizeUnderstandGraph();
  console.log('refresh-graphs: ALL GRAPHS REFRESHED');
  return { archify, graphify, understand };
}

if (process.argv[1] && path.resolve(process.argv[1]) === __filename) {
  refreshAllGraphs();
}
