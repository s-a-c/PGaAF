import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const errors = [];

const forbiddenPatterns = [
  { name: 'bun command', re: /\bbunx?\b/i },
  { name: 'astro', re: /\bastro\b/i },
  { name: 'starlight', re: /\bstarlight\b/i },
  { name: 'npm/pnpm command', re: /\b(?:npm|pnpm)\s+(?:install|run|build|exec|ci)\b/i },
  { name: 'portal/ reference', re: /\bportal\//i },
];

function checkFile(relPath, content) {
  for (const { name, re } of forbiddenPatterns) {
    if (re.test(content)) {
      errors.push(`${relPath}: contains forbidden ${name} reference (${re})`);
    }
  }
}

for (const rel of ['Cargo.toml', 'scripts/local-ci.sh', 'infra/pg19-harness/Dockerfile.pg19']) {
  const full = path.join(repoRoot, rel);
  if (!fs.existsSync(full)) {
    errors.push(`${rel}: missing required A8 boundary file`);
    continue;
  }
  checkFile(rel, fs.readFileSync(full, 'utf8'));
}

const ciPath = path.join(repoRoot, '.github/workflows/ci.yml');
if (!fs.existsSync(ciPath)) {
  errors.push('.github/workflows/ci.yml: missing');
} else {
  const ci = fs.readFileSync(ciPath, 'utf8');
  const jobStart = ci.indexOf('  a8-headless-ci:');
  if (jobStart === -1) {
    errors.push('.github/workflows/ci.yml: missing a8-headless-ci job');
  } else {
    const rest = ci.slice(jobStart + 1);
    const nextJobOffset = rest.search(/\n  [a-z][a-z0-9-]+:\n/);
    const jobBody = nextJobOffset === -1 ? rest : rest.slice(0, nextJobOffset);
    checkFile('.github/workflows/ci.yml (a8-headless-ci)', jobBody);
  }
}

const portalWfPath = path.join(repoRoot, '.github/workflows/portal.yml');
if (!fs.existsSync(portalWfPath)) {
  errors.push('.github/workflows/portal.yml: missing');
} else {
  const wf = fs.readFileSync(portalWfPath, 'utf8');
  for (const required of ['portal/**', 'docs/**', '.archify/**', 'graphify-out/**']) {
    if (!wf.includes(required)) {
      errors.push(`.github/workflows/portal.yml: missing path filter ${required}`);
    }
  }
  let inEnv = false;
  let envIndent = 0;
  for (const [idx, raw] of wf.split(/\r?\n/).entries()) {
    const trimmed = raw.trim();
    if (!trimmed || trimmed.startsWith('#')) continue;
    const indent = raw.length - raw.trimStart().length;
    if (/^env:\s*$/.test(trimmed) && indent === 4) {
      inEnv = true;
      envIndent = indent;
      continue;
    }
    if (inEnv) {
      if (indent <= envIndent) {
        inEnv = false;
      } else if (/\$\{\{\s*runner\./.test(raw)) {
        errors.push(`.github/workflows/portal.yml:${idx + 1}: runner.* is invalid in job env:`);
      }
    }
  }
}

if (errors.length > 0) {
  for (const err of errors) console.error(`ERROR: ${err}`);
  process.exit(1);
}

console.log('A8 ISOLATION VERIFIED');
