import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const PORTAL_ROOT = path.resolve(__dirname, '..');
const REPO_ROOT = path.resolve(PORTAL_ROOT, '..');

export const SHARD_COUNT = 16;

function gzipSize(buf) {
  return zlib.gzipSync(buf).length;
}

export function buildGraphifyChunks(options = {}) {
  const repoRoot = options.repoRoot ?? REPO_ROOT;
  const portalRoot = options.portalRoot ?? PORTAL_ROOT;
  const shardCount = options.shardCount ?? SHARD_COUNT;

  const sourcePath = path.join(repoRoot, 'graphify-out', 'graph.json');
  const outDir = path.join(portalRoot, 'public', 'graphify');

  if (!fs.existsSync(sourcePath)) {
    throw new Error(`Missing source graph: ${sourcePath}`);
  }

  const rawBuf = fs.readFileSync(sourcePath);
  const graph = JSON.parse(rawBuf.toString('utf8'));
  const rawNodes = Array.isArray(graph.nodes) ? graph.nodes : [];
  const rawLinks = Array.isArray(graph.links)
    ? graph.links
    : Array.isArray(graph.edges)
      ? graph.edges
      : [];

  // Pre-compute degree per node for god-node ranking and inspector context.
  const degreeMap = new Map();
  for (const n of rawNodes) {
    degreeMap.set(n.id, 0);
  }
  for (const l of rawLinks) {
    degreeMap.set(l.source, (degreeMap.get(l.source) ?? 0) + 1);
    degreeMap.set(l.target, (degreeMap.get(l.target) ?? 0) + 1);
  }

  const fileTypes = {};
  const relations = {};
  const compactNodes = rawNodes.map((n) => {
    const fileType = n.file_type || n.type || 'code';
    fileTypes[fileType] = (fileTypes[fileType] ?? 0) + 1;
    const community = typeof n.community === 'number' ? n.community : -1;
    return {
      id: n.id,
      label: n.label || n.id,
      file_type: fileType,
      community,
      community_name: n.community_name || `Community ${community}`,
      source_file: n.source_file || '',
      source_location: n.source_location || '',
      callable: Boolean(n._callable),
      degree: degreeMap.get(n.id) ?? 0,
    };
  });

  const compactLinks = rawLinks.map((l) => {
    const relation = l.relation || l.type || 'related';
    relations[relation] = (relations[relation] ?? 0) + 1;
    return {
      s: l.source,
      t: l.target,
      r: relation,
      c: l.confidence || 'EXTRACTED',
    };
  });

  // Group nodes & incident edges by community.
  const byCommunity = new Map();
  const nodeToComm = new Map();
  for (const n of compactNodes) {
    nodeToComm.set(n.id, n.community);
    let bucket = byCommunity.get(n.community);
    if (!bucket) {
      bucket = {
        id: n.community,
        name: n.community_name,
        nodes: [],
        edges: [],
        typeCounts: {},
      };
      byCommunity.set(n.community, bucket);
    }
    bucket.nodes.push(n);
    bucket.typeCounts[n.file_type] = (bucket.typeCounts[n.file_type] ?? 0) + 1;
  }

  for (const l of compactLinks) {
    const sc = nodeToComm.get(l.s);
    const tc = nodeToComm.get(l.t);
    if (sc !== undefined && byCommunity.has(sc)) {
      byCommunity.get(sc).edges.push(l);
    }
    if (tc !== undefined && tc !== sc && byCommunity.has(tc)) {
      byCommunity.get(tc).edges.push(l);
    }
  }

  // Deterministic greedy bin-packing across SHARD_COUNT balanced shards.
  const sortedComms = Array.from(byCommunity.values()).sort((a, b) => {
    if (b.nodes.length !== a.nodes.length) return b.nodes.length - a.nodes.length;
    return a.id - b.id;
  });

  const shards = Array.from({ length: shardCount }, (_, idx) => ({
    shardId: idx,
    communities: [],
    nodes: [],
    edges: [],
    weight: 0,
  }));

  const commToShard = new Map();
  for (const comm of sortedComms) {
    let bestIdx = 0;
    for (let i = 1; i < shardCount; i++) {
      if (shards[i].weight < shards[bestIdx].weight) bestIdx = i;
    }
    const target = shards[bestIdx];
    const topFileType =
      Object.entries(comm.typeCounts).sort((a, b) => b[1] - a[1])[0]?.[0] ?? 'code';
    target.communities.push({
      id: comm.id,
      name: comm.name,
      nodeCount: comm.nodes.length,
      edgeCount: comm.edges.length,
      topFileType,
    });
    target.nodes.push(...comm.nodes);
    target.edges.push(...comm.edges);
    target.weight += comm.nodes.length + comm.edges.length * 0.25;
    commToShard.set(comm.id, bestIdx);
  }

  fs.rmSync(outDir, { recursive: true, force: true });
  fs.mkdirSync(outDir, { recursive: true });

  const shardSummaries = [];
  let shardsRawBytes = 0;
  let shardsGzipBytes = 0;
  let maxShardRawBytes = 0;
  let maxShardGzipBytes = 0;

  for (const shard of shards) {
    const file = `shard-${String(shard.shardId).padStart(2, '0')}.json`;
    const payload = {
      shardId: shard.shardId,
      communities: shard.communities,
      nodes: shard.nodes,
      edges: shard.edges,
    };
    const jsonBuf = Buffer.from(JSON.stringify(payload), 'utf8');
    fs.writeFileSync(path.join(outDir, file), jsonBuf);
    const gz = gzipSize(jsonBuf);
    shardsRawBytes += jsonBuf.length;
    shardsGzipBytes += gz;
    if (jsonBuf.length > maxShardRawBytes) maxShardRawBytes = jsonBuf.length;
    if (gz > maxShardGzipBytes) maxShardGzipBytes = gz;
    shardSummaries.push({
      shardId: shard.shardId,
      file,
      nodeCount: shard.nodes.length,
      edgeCount: shard.edges.length,
      communityCount: shard.communities.length,
      rawBytes: jsonBuf.length,
      gzipBytes: gz,
    });
  }

  // Lightweight search index: [id, label, source_file, file_type, community, shardId]
  const searchIndex = compactNodes.map((n) => [
    n.id,
    n.label,
    n.source_file,
    n.file_type,
    n.community,
    commToShard.get(n.community) ?? 0,
  ]);
  const searchBuf = Buffer.from(JSON.stringify(searchIndex), 'utf8');
  fs.writeFileSync(path.join(outDir, 'search-index.json'), searchBuf);
  const searchGz = gzipSize(searchBuf);

  const godNodes = [...compactNodes]
    .sort((a, b) => b.degree - a.degree || a.label.localeCompare(b.label))
    .slice(0, 15)
    .map((n) => ({
      id: n.id,
      label: n.label,
      file_type: n.file_type,
      source_file: n.source_file,
      community: n.community,
      community_name: n.community_name,
      shardId: commToShard.get(n.community) ?? 0,
      degree: n.degree,
    }));

  const communities = sortedComms.map((c) => {
    const topFileType =
      Object.entries(c.typeCounts).sort((a, b) => b[1] - a[1])[0]?.[0] ?? 'code';
    return {
      id: c.id,
      name: c.name,
      nodeCount: c.nodes.length,
      edgeCount: c.edges.length,
      shardId: commToShard.get(c.id) ?? 0,
      topFileType,
    };
  });

  const dashboardSrc = path.join(repoRoot, 'graphify-out', 'graph.html');
  const dashboardFile = fs.existsSync(dashboardSrc) ? 'dashboard.html' : null;
  if (dashboardFile) {
    fs.copyFileSync(dashboardSrc, path.join(outDir, dashboardFile));
  }

  const reportSrc = path.join(repoRoot, 'graphify-out', 'GRAPH_REPORT.md');
  const reportFile = fs.existsSync(reportSrc) ? 'GRAPH_REPORT.md' : null;
  if (reportFile) {
    fs.copyFileSync(reportSrc, path.join(outDir, reportFile));
  }

  const manifest = {
    schemaVersion: 1,
    generatedAt: new Date().toISOString(),
    builtAtCommit: graph.built_at_commit || 'unknown',
    sourceFile: 'graphify-out/graph.json',
    dashboardFile,
    reportFile,
    sourceBytes: rawBuf.length,
    sourceGzipBytes: gzipSize(rawBuf),
    shardCount,
    totals: {
      nodes: compactNodes.length,
      edges: compactLinks.length,
      communities: communities.length,
      shards: shardCount,
    },
    fileTypes,
    relations,
    godNodes,
    communities,
    shards: shardSummaries,
    searchIndex: {
      file: 'search-index.json',
      rawBytes: searchBuf.length,
      gzipBytes: searchGz,
    },
    totalsBytes: {
      shardsRawBytes,
      shardsGzipBytes,
      maxShardRawBytes,
      maxShardGzipBytes,
    },
  };

  const manifestBuf = Buffer.from(JSON.stringify(manifest, null, 2), 'utf8');
  fs.writeFileSync(path.join(outDir, 'manifest.json'), manifestBuf);

  const summary = {
    shardCount,
    nodes: compactNodes.length,
    edges: compactLinks.length,
    communities: communities.length,
    sourceBytes: rawBuf.length,
    sourceGzipBytes: manifest.sourceGzipBytes,
    manifestBytes: manifestBuf.length,
    manifestGzipBytes: gzipSize(manifestBuf),
    searchIndexRawBytes: searchBuf.length,
    searchIndexGzipBytes: searchGz,
    shardsRawBytes,
    shardsGzipBytes,
    maxShardRawBytes,
    maxShardGzipBytes,
  };

  console.log(
    `build-graphify-chunks: ${shardCount} shards, ${compactNodes.length} nodes, ${compactLinks.length} edges, ` +
      `maxShard=${(maxShardRawBytes / 1024).toFixed(1)}KB raw / ${(maxShardGzipBytes / 1024).toFixed(1)}KB gz, ` +
      `searchIndex=${(searchBuf.length / 1024).toFixed(1)}KB raw / ${(searchGz / 1024).toFixed(1)}KB gz`,
  );

  return summary;
}

if (process.argv[1] && path.resolve(process.argv[1]) === __filename) {
  buildGraphifyChunks();
}
