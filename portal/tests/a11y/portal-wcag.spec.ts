import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

const ALL_THEMES = [
  'catppuccin-mocha',
  'catppuccin-macchiato',
  'catppuccin-frappe',
  'catppuccin-latte',
  'archify-blueprint-dark',
  'archify-classic-dark',
  'archify-editorial-dark',
  'archify-notebook-dark',
  'archify-pastel-dark',
  'archify-playbook-dark',
  'archify-signal-flow-dark',
  'archify-sketch-dark',
  'archify-blueprint-light',
  'archify-classic-light',
  'archify-editorial-light',
  'archify-notebook-light',
  'archify-pastel-light',
  'archify-playbook-light',
  'archify-signal-flow-light',
  'archify-sketch-light',
  'hc-dark',
  'hc-light',
] as const;

const ROUTE_FAMILIES = [
  '/PGaAF/',
  '/PGaAF/docs/01-contents/',
  '/PGaAF/architecture/',
  '/PGaAF/diagrams/01-c4-context/',
  '/PGaAF/explainers/01-axiom-core-and-rejection-gate/',
  '/PGaAF/infographics/axiom-core/',
  '/PGaAF/archify/',
  '/PGaAF/graphify/',
  '/PGaAF/understand/',
] as const;

const AAA_ROUTES = [
  '/PGaAF/',
  '/PGaAF/docs/01-contents/',
  '/PGaAF/explainers/01-axiom-core-and-rejection-gate/',
  '/PGaAF/infographics/axiom-core/',
] as const;

function formatViolations(
  violations: Awaited<ReturnType<AxeBuilder['analyze']>>['violations'],
): string {
  return violations
    .map(
      (v) =>
        `[${v.impact ?? 'unknown'}] ${v.id}: ${v.help}\n` +
        v.nodes
          .slice(0, 5)
          .map((n) => `  - ${n.target.join(' ')} :: ${n.failureSummary ?? ''}`.replace(/\n/g, ' '))
          .join('\n'),
    )
    .join('\n');
}

async function waitForMermaid(page: Page) {
  await page.waitForFunction(() => {
    const blocks = Array.from(document.querySelectorAll('.pgaaf-mermaid-host'));
    return blocks.length === 0 || blocks.every((el) => el.getAttribute('data-mermaid-rendered') === 'true');
  }, { timeout: 15_000 }).catch(() => {
    // Pages without Mermaid or slow third-party diagrams are still audited directly.
  });
}

test('all 22 themes pass WCAG AA audit on portal home', async ({ page }) => {
  await page.goto('/PGaAF/', { waitUntil: 'networkidle' });

  for (const theme of ALL_THEMES) {
    await page.locator('[data-theme-select]').selectOption(theme);
    await expect(page.locator('html')).toHaveAttribute('data-portal-theme', theme);
    await page.waitForTimeout(80);

    const results = await new AxeBuilder({ page })
      .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
      .analyze();

    expect(
      results.violations,
      `WCAG AA violations for theme "${theme}":\n${formatViolations(results.violations)}`,
    ).toEqual([]);
  }
});

for (const hcTheme of ['hc-dark', 'hc-light'] as const) {
  test(`${hcTheme} passes WCAG AAA audit across representative routes`, async ({ page }) => {
    await page.addInitScript((theme) => {
      localStorage.setItem('pgaaf-portal-prefs-v1', JSON.stringify({ colorTheme: theme }));
    }, hcTheme);

    for (const route of AAA_ROUTES) {
      await page.goto(route, { waitUntil: 'networkidle' });
      await waitForMermaid(page);
      await expect(page.locator('html')).toHaveAttribute('data-portal-theme', hcTheme);

      const results = await new AxeBuilder({ page })
        .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag2aaa'])
        .analyze();

      expect(
        results.violations,
        `WCAG AAA violations on ${route} with ${hcTheme}:\n${formatViolations(results.violations)}`,
      ).toEqual([]);
    }
  });
}

for (const route of ROUTE_FAMILIES) {
  test(`route ${route} passes WCAG AA with zero 404s, page errors, and GlobalNavMenu`, async ({
    page,
  }) => {
    const failedResponses: string[] = [];
    const pageErrors: string[] = [];

    page.on('response', (res) => {
      if (res.status() >= 400) {
        failedResponses.push(`${res.status()} ${res.url()}`);
      }
    });
    page.on('pageerror', (err) => {
      pageErrors.push(err.message);
    });

    const resp = await page.goto(route, { waitUntil: 'networkidle' });
    expect(resp?.status(), `HTTP status for ${route}`).toBe(200);
    await waitForMermaid(page);

    await expect(page.locator('#pgaaf-global-nav')).toBeAttached();
    await expect(page.locator('[data-audio-shell]')).toBeAttached();

    const results = await new AxeBuilder({ page })
      .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
      .analyze();

    expect(
      results.violations,
      `WCAG AA violations on ${route}:\n${formatViolations(results.violations)}`,
    ).toEqual([]);
    expect(failedResponses, `Failed asset requests on ${route}`).toEqual([]);
    expect(pageErrors, `Uncaught page errors on ${route}`).toEqual([]);
  });
}

test('keyboard navigation, drawer focus restoration, and explainer shortcuts work', async ({
  page,
}) => {
  await page.goto('/PGaAF/', { waitUntil: 'networkidle' });

  // First Tab reaches skip link
  await page.keyboard.press('Tab');
  const skipLink = page.locator('.pgaaf-skip-link');
  await expect(skipLink).toBeFocused();
  await expect(skipLink).toHaveAttribute('href', '#main-content');
  await page.keyboard.press('Tab');

  // GlobalNavMenu opens via button and closes on Escape
  const navToggle = page.locator('[data-global-nav-toggle]').first();
  await navToggle.click();
  await expect(page.locator('[data-global-nav]')).toHaveAttribute('data-open', 'true');
  await page.keyboard.press('Escape');
  await expect(page.locator('[data-global-nav]')).toHaveAttribute('data-open', 'false');

  // Preferences drawer opens and Escape restores focus to trigger
  const prefsToggle = page.locator('[data-prefs-drawer-toggle]');
  await prefsToggle.click();
  await expect(page.locator('#pgaaf-prefs-drawer')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('#pgaaf-prefs-drawer')).toBeHidden();
  await expect(prefsToggle).toBeFocused();

  // Explainer keyboard stepping
  await page.goto('/PGaAF/explainers/01-axiom-core-and-rejection-gate/', {
    waitUntil: 'networkidle',
  });
  const player = page.locator('[data-explainer-player]');
  const counter = page.locator('[data-exp-counter]');
  await player.focus();
  await page.keyboard.press('ArrowRight');
  await expect(counter).toHaveText('Step 2 of 5');
  await page.keyboard.press('End');
  await expect(counter).toHaveText('Step 5 of 5');
  await page.keyboard.press('Home');
  await expect(counter).toHaveText('Step 1 of 5');
});

test('reduced-motion collapses transitions and blocks explainer auto-step', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/PGaAF/diagrams/01-c4-context/', { waitUntil: 'networkidle' });

  const html = page.locator('html');
  await expect(html).toHaveAttribute('data-reduced-motion', 'true');

  const durationMs = await page.evaluate(() => {
    const btn = document.querySelector('[data-motion-toggle]');
    if (!btn) return 999;
    const raw = getComputedStyle(btn).transitionDuration.split(',')[0].trim();
    return raw.endsWith('ms') ? parseFloat(raw) : parseFloat(raw) * 1000;
  });
  expect(durationMs).toBeLessThanOrEqual(1);

  await page.goto('/PGaAF/explainers/01-axiom-core-and-rejection-gate/', {
    waitUntil: 'networkidle',
  });
  const autoPlay = page.locator('[data-exp-play]');
  await autoPlay.click();
  await expect(autoPlay).toHaveAttribute('aria-pressed', 'false');
});

test('narration audio bundle wires cleanly and user preferences persist across pages', async ({
  page,
  request,
}) => {
  await page.goto('/PGaAF/explainers/01-axiom-core-and-rejection-gate/', {
    waitUntil: 'networkidle',
  });

  const shell = page.locator('[data-audio-shell]');
  await expect(shell).toHaveAttribute('data-muted', 'true');

  const mediaInfo = await page.evaluate(() => {
    const audio = document.querySelector<HTMLAudioElement>('[data-narration-audio]');
    const opus = document.querySelector<HTMLSourceElement>('[data-audio-src-opus]');
    const mp3 = document.querySelector<HTMLSourceElement>('[data-audio-src-mp3]');
    const track = document.querySelector<HTMLTrackElement>('[data-audio-track]');
    return {
      muted: audio?.muted ?? false,
      opusSrc: opus?.getAttribute('src') ?? '',
      mp3Src: mp3?.getAttribute('src') ?? '',
      trackSrc: track?.getAttribute('src') ?? '',
    };
  });

  expect(mediaInfo.muted).toBe(true);
  expect(mediaInfo.opusSrc).toContain('ep-01-01-axiom-core-and-rejection-gate.opus');
  expect(mediaInfo.mp3Src).toContain('ep-01-01-axiom-core-and-rejection-gate.mp3');
  expect(mediaInfo.trackSrc).toContain('ep-01-01-axiom-core-and-rejection-gate.vtt');

  const [opusRes, mp3Res, vttRes] = await Promise.all([
    request.get(mediaInfo.opusSrc),
    request.get(mediaInfo.mp3Src),
    request.get(mediaInfo.trackSrc),
  ]);
  expect(opusRes.status()).toBe(200);
  expect(mp3Res.status()).toBe(200);
  expect(vttRes.status()).toBe(200);
  expect(await vttRes.text()).toMatch(/^WEBVTT/);

  // Adjust speed, open transcript, change theme, and enable Click SFX only
  await page.locator('[data-audio-speed]').selectOption('1.25');
  const rate = await page.evaluate(() => {
    const audio = document.querySelector<HTMLAudioElement>('[data-narration-audio]');
    return audio?.playbackRate ?? 0;
  });
  expect(rate).toBe(1.25);

  await page.locator('[data-audio-transcript-toggle]').click();
  await expect(page.locator('#pgaaf-transcript-drawer')).toBeVisible();
  await expect(page.locator('.pgaaf-tx-cue').first()).toBeVisible();

  await page.locator('[data-theme-select]').selectOption('archify-blueprint-dark');
  await page.locator('.pgaaf-sfx-inline-btn[data-sfx-click-toggle]').click();

  // Navigate to a different route family and verify persistence
  await page.goto('/PGaAF/diagrams/01-c4-context/', { waitUntil: 'networkidle' });
  await expect(page.locator('html')).toHaveAttribute('data-portal-theme', 'archify-blueprint-dark');
  await expect(page.locator('html')).toHaveAttribute('data-sound-theme', 'blueprint');
  await expect(page.locator('html')).toHaveAttribute('data-sfx-click', 'true');
  await expect(page.locator('html')).toHaveAttribute('data-sfx-hover', 'false');
  await expect(page.locator('[data-audio-speed]')).toHaveValue('1.25');
  await expect(page.locator('#pgaaf-transcript-drawer')).toBeVisible();
  await expect(page.locator('[data-audio-shell]')).toHaveAttribute('data-muted', 'true');
});
