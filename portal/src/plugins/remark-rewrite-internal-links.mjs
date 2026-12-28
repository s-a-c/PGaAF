import path from 'node:path';

const BASE = '/PGaAF/docs/';
const GITHUB_BLOB_BASE = 'https://github.com/s-a-c/PGaAF/blob/main/';
const DOCS_MARKER = '/docs/';
const STATIC_EXT = /\.(?:html|svg|png|jpg|jpeg|webp|gif|json)$/i;

export default function rewriteInternalLinks() {
  return function transform(tree, file) {
    const sourcePath = file?.history?.[0];
    walk(tree, (node) => {
      if (node.type !== 'link' || typeof node.url !== 'string') return;
      const url = node.url;

      if (isLocalFilesystemPath(url)) {
        node.type = 'text';
        node.value = textContent(node);
        delete node.children;
        delete node.url;
        return;
      }

      if (/^(?:[a-z][a-z0-9+.-]*:|\/)/i.test(url)) return;
      if (url.startsWith('#')) {
        node.url = normalizeFragment(url);
        return;
      }
      if (!sourcePath) return;

      node.url = rewriteRelativeUrl(url, sourcePath);
    });
  };
}

function walk(node, visit) {
  visit(node);
  for (const child of node.children ?? []) walk(child, visit);
}

function textContent(node) {
  return (node.children ?? []).map((child) => child.value ?? textContent(child)).join('');
}

function isLocalFilesystemPath(url) {
  return url.startsWith('/Users/') || url.startsWith('/private/') || url.startsWith('file:///');
}

function findDocsRoot(sourcePath) {
  const normalized = sourcePath.split(path.sep).join('/');
  const contentMarker = '/src/content/docs/docs/';
  const ci = normalized.indexOf(contentMarker);
  if (ci !== -1) return normalized.slice(0, ci + contentMarker.length);
  const di = normalized.lastIndexOf(DOCS_MARKER);
  if (di !== -1) return normalized.slice(0, di + DOCS_MARKER.length);
  return null;
}

function normalizeFragment(fragment) {
  if (!fragment) return '';
  return fragment.replace(/-{3,}/g, '-');
}

function rewriteRelativeUrl(url, sourcePath) {
  const hashIdx = url.indexOf('#');
  const rawPath = hashIdx === -1 ? url : url.slice(0, hashIdx);
  const fragment = normalizeFragment(hashIdx === -1 ? '' : url.slice(hashIdx));
  if (!rawPath) return fragment || url;

  const docsRoot = findDocsRoot(sourcePath);
  if (!docsRoot) return url;

  const sourceDir = path.posix.dirname(sourcePath.split(path.sep).join('/'));
  const target = path.posix.normalize(path.posix.join(sourceDir, rawPath));
  const relToDocs = path.posix.relative(docsRoot, target);

  if (relToDocs.startsWith('..')) {
    const repoRel = path.posix.normalize(path.posix.join('docs', relToDocs));
    return `${GITHUB_BLOB_BASE}${repoRel}${fragment}`;
  }

  if (relToDocs.endsWith('.md')) {
    let slug = relToDocs.slice(0, -3).toLowerCase();
    if (slug === 'index') slug = '';
    else if (slug.endsWith('/index')) slug = slug.slice(0, -5);
    const trailing = slug === '' || slug.endsWith('/') ? slug : `${slug}/`;
    return `${BASE}${trailing}${fragment}`;
  }

  if (STATIC_EXT.test(relToDocs)) {
    return `${BASE}${relToDocs}${fragment}`;
  }

  return `${GITHUB_BLOB_BASE}docs/${relToDocs}${fragment}`;
}
