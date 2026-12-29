// @ts-check
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import { unified } from '@astrojs/markdown-remark';
import starlightImageZoom from 'starlight-image-zoom';
import starlightLinksValidator from 'starlight-links-validator';
import starlightSidebarTopics from 'starlight-sidebar-topics';
import removeSourceH1 from './src/plugins/remark-remove-source-h1.mjs';
import rewriteInternalLinks from './src/plugins/remark-rewrite-internal-links.mjs';
import remarkMermaid from './src/plugins/remark-mermaid.mjs';
import { sidebarTopics, sidebarTopicOptions } from './src/config/sidebar-lenses.mjs';

const themeBootstrapScript = `
(() => {
  const map = {
    'archify-blueprint-dark': 'blueprint',
    'archify-blueprint-light': 'blueprint',
    'archify-signal-flow-dark': 'signal',
    'archify-signal-flow-light': 'signal',
    'archify-classic-dark': 'mechanical',
    'archify-classic-light': 'mechanical',
    'archify-playbook-dark': 'mechanical',
    'archify-playbook-light': 'mechanical',
    'archify-editorial-dark': 'paper',
    'archify-editorial-light': 'paper',
    'archify-notebook-dark': 'paper',
    'archify-notebook-light': 'paper',
    'archify-sketch-dark': 'paper',
    'archify-sketch-light': 'paper',
    'hc-dark': 'clarity',
    'hc-light': 'clarity',
  };
  try {
    const raw = localStorage.getItem('pgaaf-portal-prefs-v1');
    const prefs = raw ? JSON.parse(raw) : null;
    const prefersLight = window.matchMedia('(prefers-color-scheme: light)').matches;
    const prefersReduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    const theme =
      (prefs && prefs.colorTheme) ||
      localStorage.getItem('pgaaf-portal-theme') ||
      (prefersLight ? 'catppuccin-latte' : 'catppuccin-mocha');
    const isLight = theme.endsWith('-light') || theme === 'catppuccin-latte';
    const root = document.documentElement;
    root.dataset.portalTheme = theme;
    root.dataset.theme = isLight ? 'light' : 'dark';
    const reduced =
      prefs && typeof prefs.reducedMotion === 'boolean'
        ? prefs.reducedMotion
        : localStorage.getItem('pgaaf-portal-reduced-motion') === 'true'
          ? true
          : localStorage.getItem('pgaaf-portal-reduced-motion') === 'false'
            ? false
            : prefersReduce;
    if (reduced) root.dataset.reducedMotion = 'true';
    else delete root.dataset.reducedMotion;
    const sfxTheme =
      prefs && prefs.soundTheme && prefs.soundTheme !== 'auto'
        ? prefs.soundTheme
        : map[theme] || 'velvet';
    root.dataset.soundTheme = sfxTheme;
    root.dataset.sfxHover = String(Boolean(prefs && prefs.soundHoverEnabled));
    root.dataset.sfxClick = String(Boolean(prefs && prefs.soundClickEnabled));
  } catch {
    document.documentElement.dataset.portalTheme = 'catppuccin-mocha';
    document.documentElement.dataset.theme = 'dark';
    document.documentElement.dataset.soundTheme = 'velvet';
    document.documentElement.dataset.sfxHover = 'false';
    document.documentElement.dataset.sfxClick = 'false';
  }
})();
`.trim();

export default defineConfig({
  site: 'https://s-a-c.github.io',
  base: '/PGaAF',
  markdown: {
    processor: unified({
      remarkPlugins: [removeSourceH1, rewriteInternalLinks, remarkMermaid],
    }),
  },
  integrations: [
    starlight({
      title: 'PGaAF v3',
      description: 'Server-only PostgreSQL 19 and 19-crate Rust 2024 platform documentation portal.',
      customCss: ['./src/styles/theme-tokens.css', './src/styles/starlight-bridge.css'],
      head: [
        {
          tag: 'script',
          content: themeBootstrapScript,
        },
      ],
      components: {
        Header: './src/components/chrome/StarlightHeader.astro',
        PageFrame: './src/components/chrome/StarlightPageFrame.astro',
        ThemeSelect: './src/components/chrome/ThemeSwitcher.astro',
      },
      plugins: [
        starlightSidebarTopics(sidebarTopics, sidebarTopicOptions),
        starlightImageZoom(),
        starlightLinksValidator({
          errorOnRelativeLinks: false,
          errorOnLocalLinks: false,
        }),
      ],
    }),
  ],
});
