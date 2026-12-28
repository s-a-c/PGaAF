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
  try {
    const saved = localStorage.getItem('pgaaf-portal-theme');
    const prefersLight = window.matchMedia('(prefers-color-scheme: light)').matches;
    const theme = saved || (prefersLight ? 'catppuccin-latte' : 'catppuccin-mocha');
    const isLight = theme.endsWith('-light') || theme === 'catppuccin-latte';
    document.documentElement.dataset.portalTheme = theme;
    document.documentElement.dataset.theme = isLight ? 'light' : 'dark';
    const reduced = localStorage.getItem('pgaaf-portal-reduced-motion');
    if (reduced === 'true') {
      document.documentElement.dataset.reducedMotion = 'true';
    }
  } catch {
    document.documentElement.dataset.portalTheme = 'catppuccin-mocha';
    document.documentElement.dataset.theme = 'dark';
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
