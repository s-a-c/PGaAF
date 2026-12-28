import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const portalRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const docsSource = path.resolve(portalRoot, '..', 'docs');
const publicDocs = path.join(portalRoot, 'public', 'docs');

const ALLOWED_EXT = new Set(['.html', '.svg', '.png', '.jpg', '.jpeg', '.webp', '.gif']);

function copyStaticAssets(srcDir, dstDir) {
  let count = 0;
  for (const entry of fs.readdirSync(srcDir, { withFileTypes: true })) {
    if (entry.name === '.DS_Store' || entry.name === '.raw') continue;
    const srcPath = path.join(srcDir, entry.name);
    const dstPath = path.join(dstDir, entry.name);
    if (entry.isDirectory()) {
      count += copyStaticAssets(srcPath, dstPath);
    } else if (ALLOWED_EXT.has(path.extname(entry.name).toLowerCase())) {
      fs.mkdirSync(dstDir, { recursive: true });
      fs.copyFileSync(srcPath, dstPath);
      count += 1;
    }
  }
  return count;
}

fs.rmSync(publicDocs, { recursive: true, force: true });
fs.mkdirSync(publicDocs, { recursive: true });
const copied = copyStaticAssets(docsSource, publicDocs);
console.log(`sync-static-docs: copied ${copied} non-Markdown companion asset(s) to portal/public/docs/`);
