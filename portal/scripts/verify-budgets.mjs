#!/usr/bin/env node
/**
 * PGaAF v3 Documentation Portal — Media, Chunk, and Hygiene Budget Verifier
 *
 * Checks:
 * - Narration audio bundle parity (.vtt <-> .opus + .mp3), valid WEBVTT headers,
 *   and total size <= 25 MiB (single .opus <= 2.5 MB, single .mp3 <= 3.5 MB).
 * - Graphify sharded assets (16+ shards, max shard raw <= 512 KB, gz <= 64 KB,
 *   search-index raw <= 1.5 MB, gz <= 256 KB).
 * - Archify packs (<= 10 MB) and Understand-Anything graph (<= 512 KB).
 * - Zero excised v2 vocabulary leakage in portal/narration/*.md.
 * - Optional built portal/dist/ total size <= 100 MB.
 */
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const PORTAL_ROOT = path.resolve(__dirname, '..');

const MB = 1024 * 1024;
const KB = 1024;

const BUDGETS = {
  audioTotalMax: 25 * MB,
  audioMinClips: 10,
  singleOpusMax: 2.5 * MB,
  singleMp3Max: 3.5 * MB,
  graphifyMinShards: 16,
  graphifyShardRawMax: 512 * KB,
  graphifyShardGzMax: 64 * KB,
  graphifySearchRawMax: 1.5 * MB,
  graphifySearchGzMax: 256 * KB,
  archifyTotalMax: 10 * MB,
  uaGraphMax: 512 * KB,
  distTotalMax: 100 * MB,
};

const V2_FORBIDDEN_RE = /\b(PGlite|Effect\s+v4|TanStack\s+DB|ElectricSQL|pgroll|Dioxus|Tauri|PgBouncer|pgrx)\b/i;

function dirSizeBytes(dir) {
  if (!fs.existsSync(dir)) return 0;
  let total = 0;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) total += dirSizeBytes(full);
    else if (entry.isFile()) total += fs.statSync(full).size;
  }
  return total;
}

function gzipBytes(filePath) {
  return zlib.gzipSync(fs.readFileSync(filePath)).length;
}

const errors = [];
const summary = [];

// 1. Narration audio bundles
const audioDir = path.join(PORTAL_ROOT, 'public', 'audio');
if (!fs.existsSync(audioDir)) {
  errors.push('Missing portal/public/audio/ directory');
} else {
  const files = fs.readdirSync(audioDir);
  const vtts = files.filter((f) => f.endsWith('.vtt')).sort();
  if (vtts.length < BUDGETS.audioMinClips) {
    errors.push(`Audio clip count ${vtts.length} < required ${BUDGETS.audioMinClips}`);
  }
  let maxOpus = 0;
  let maxMp3 = 0;
  for (const vtt of vtts) {
    const stem = vtt.slice(0, -4);
    const opusFile = `${stem}.opus`;
    const mp3File = `${stem}.mp3`;
    if (!files.includes(opusFile)) errors.push(`Missing Opus audio for ${stem}`);
    if (!files.includes(mp3File)) errors.push(`Missing MP3 audio for ${stem}`);

    if (files.includes(opusFile)) {
      const sz = fs.statSync(path.join(audioDir, opusFile)).size;
      if (sz <= 0) errors.push(`Empty Opus file: ${opusFile}`);
      if (sz > maxOpus) maxOpus = sz;
      if (sz > BUDGETS.singleOpusMax) {
        errors.push(`${opusFile} (${(sz / MB).toFixed(2)} MB) exceeds 2.50 MB cap`);
      }
    }
    if (files.includes(mp3File)) {
      const sz = fs.statSync(path.join(audioDir, mp3File)).size;
      if (sz <= 0) errors.push(`Empty MP3 file: ${mp3File}`);
      if (sz > maxMp3) maxMp3 = sz;
      if (sz > BUDGETS.singleMp3Max) {
        errors.push(`${mp3File} (${(sz / MB).toFixed(2)} MB) exceeds 3.50 MB cap`);
      }
    }

    const vttRaw = fs.readFileSync(path.join(audioDir, vtt), 'utf8');
    if (!vttRaw.startsWith('WEBVTT')) errors.push(`${vtt}: missing WEBVTT header`);
    if (!vttRaw.includes('-->')) errors.push(`${vtt}: missing cue timing arrow -->`);
    if (/\d{2}:\d{2}:\d{2},\d{3}/.test(vttRaw)) {
      errors.push(`${vtt}: contains SRT comma timestamp instead of WebVTT dot`);
    }
  }
  const audioTotal = dirSizeBytes(audioDir);
  if (audioTotal > BUDGETS.audioTotalMax) {
    errors.push(`portal/public/audio/ (${(audioTotal / MB).toFixed(2)} MB) exceeds 25.00 MB cap`);
  }
  summary.push(
    `audio: ${vtts.length} clips, total=${(audioTotal / MB).toFixed(2)}MB / 25.00MB, ` +
      `maxOpus=${(maxOpus / KB).toFixed(1)}KB, maxMp3=${(maxMp3 / KB).toFixed(1)}KB`,
  );
}

// 2. Graphify chunks
const graphifyDir = path.join(PORTAL_ROOT, 'public', 'graphify');
if (!fs.existsSync(graphifyDir)) {
  errors.push('Missing portal/public/graphify/ directory');
} else {
  const manifestPath = path.join(graphifyDir, 'manifest.json');
  const searchPath = path.join(graphifyDir, 'search-index.json');
  if (!fs.existsSync(manifestPath)) errors.push('Missing portal/public/graphify/manifest.json');
  if (!fs.existsSync(searchPath)) errors.push('Missing portal/public/graphify/search-index.json');

  const shards = fs.readdirSync(graphifyDir).filter((f) => /^shard-\d+\.json$/.test(f)).sort();
  if (shards.length < BUDGETS.graphifyMinShards) {
    errors.push(`Graphify shard count ${shards.length} < required ${BUDGETS.graphifyMinShards}`);
  }
  let maxShardRaw = 0;
  let maxShardGz = 0;
  for (const s of shards) {
    const full = path.join(graphifyDir, s);
    const raw = fs.statSync(full).size;
    const gz = gzipBytes(full);
    if (raw > maxShardRaw) maxShardRaw = raw;
    if (gz > maxShardGz) maxShardGz = gz;
    if (raw > BUDGETS.graphifyShardRawMax) {
      errors.push(`${s} raw ${(raw / KB).toFixed(1)}KB exceeds 512KB cap`);
    }
    if (gz > BUDGETS.graphifyShardGzMax) {
      errors.push(`${s} gzip ${(gz / KB).toFixed(1)}KB exceeds 64KB cap`);
    }
  }
  let searchRaw = 0;
  let searchGz = 0;
  if (fs.existsSync(searchPath)) {
    searchRaw = fs.statSync(searchPath).size;
    searchGz = gzipBytes(searchPath);
    if (searchRaw > BUDGETS.graphifySearchRawMax) {
      errors.push(`search-index.json raw ${(searchRaw / MB).toFixed(2)}MB exceeds 1.50MB cap`);
    }
    if (searchGz > BUDGETS.graphifySearchGzMax) {
      errors.push(`search-index.json gzip ${(searchGz / KB).toFixed(1)}KB exceeds 256KB cap`);
    }
  }
  summary.push(
    `graphify: ${shards.length} shards, maxShard=${(maxShardRaw / KB).toFixed(1)}KB raw / ${(maxShardGz / KB).toFixed(1)}KB gz, ` +
      `searchIndex=${(searchRaw / KB).toFixed(1)}KB raw / ${(searchGz / KB).toFixed(1)}KB gz`,
  );
}

// 3. Archify & Understand-Anything budgets
const archifyDir = path.join(PORTAL_ROOT, 'public', 'archify');
const archifyManifest = path.join(archifyDir, 'packs-manifest.json');
if (!fs.existsSync(archifyManifest)) {
  errors.push('Missing portal/public/archify/packs-manifest.json');
} else {
  const archifyBytes = dirSizeBytes(archifyDir);
  if (archifyBytes > BUDGETS.archifyTotalMax) {
    errors.push(`portal/public/archify/ (${(archifyBytes / MB).toFixed(2)}MB) exceeds 10.00MB cap`);
  }
  summary.push(`archify: ${(archifyBytes / MB).toFixed(2)}MB / 10.00MB`);
}

const uaGraphPath = path.join(PORTAL_ROOT, 'public', 'understand', 'knowledge-graph.json');
if (!fs.existsSync(uaGraphPath)) {
  errors.push('Missing portal/public/understand/knowledge-graph.json');
} else {
  const uaBytes = fs.statSync(uaGraphPath).size;
  if (uaBytes > BUDGETS.uaGraphMax) {
    errors.push(`knowledge-graph.json (${(uaBytes / KB).toFixed(1)}KB) exceeds 512KB cap`);
  }
  summary.push(`understand: ${(uaBytes / KB).toFixed(1)}KB / 512.0KB`);
}

// 4. Zero v2 vocabulary leakage in narration scripts
const narrationDir = path.join(PORTAL_ROOT, 'narration');
if (!fs.existsSync(narrationDir)) {
  errors.push('Missing portal/narration/ directory');
} else {
  const scripts = fs.readdirSync(narrationDir).filter((f) => f.endsWith('.md') || f.endsWith('.txt'));
  for (const script of scripts) {
    const content = fs.readFileSync(path.join(narrationDir, script), 'utf8');
    const hit = content.match(V2_FORBIDDEN_RE);
    if (hit) {
      errors.push(`portal/narration/${script}: forbidden v2 term "${hit[0]}"`);
    }
  }
  summary.push(`narration-v2-scan: ${scripts.length} scripts clean`);
}

// 5. Built dist/ size check when present
const distDir = path.join(PORTAL_ROOT, 'dist');
if (fs.existsSync(distDir)) {
  const distBytes = dirSizeBytes(distDir);
  if (distBytes > BUDGETS.distTotalMax) {
    errors.push(`portal/dist/ (${(distBytes / MB).toFixed(2)}MB) exceeds 100.00MB cap`);
  }
  summary.push(`dist: ${(distBytes / MB).toFixed(2)}MB / 100.00MB`);
}

for (const line of summary) {
  console.log(`  ${line}`);
}

if (errors.length > 0) {
  for (const err of errors) {
    console.error(`ERROR: ${err}`);
  }
  process.exit(1);
}

console.log('BUDGETS VERIFIED');
