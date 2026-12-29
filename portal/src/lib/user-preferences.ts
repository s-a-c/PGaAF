/**
 * PGaAF v3 Documentation Portal — Unified User Preferences Store
 *
 * Persists color theme, motion, navigation placement, narration audio state,
 * sound theme, and separate hover/click SFX activation across every Astro and
 * Starlight page and syncs live across open browser tabs.
 */

import {
  getDefaultSoundTheme,
  isValidSoundThemePreference,
  playSoundCue,
  resolveSoundTheme,
  unlockAudioContext,
  type SoundThemeId,
  type SoundThemePreference,
} from './audio-cues';

export const PREFS_STORAGE_KEY = 'pgaaf-portal-prefs-v1';

// Legacy per-feature keys kept mirrored for backward compatibility.
export const LEGACY_KEYS = {
  theme: 'pgaaf-portal-theme',
  prevTheme: 'pgaaf-portal-prev-theme',
  motion: 'pgaaf-portal-reduced-motion',
  navSide: 'pgaaf-nav-side',
  navHover: 'pgaaf-nav-hover',
  navOpen: 'pgaaf-nav-open',
} as const;

export const ALLOWED_SPEEDS = [0.75, 1, 1.25, 1.5] as const;

export interface PortalPreferences {
  colorTheme: string;
  prevColorTheme: string;
  reducedMotion: boolean | null;
  navSide: 'left' | 'right';
  navHoverExpand: boolean;
  navPinnedOpen: boolean;
  narrationMuted: boolean;
  narrationCaptions: boolean;
  narrationSpeed: number;
  transcriptOpen: boolean;
  soundTheme: SoundThemePreference;
  soundHoverEnabled: boolean;
  soundClickEnabled: boolean;
  soundVolume: number;
  lastActiveSfxMask: {
    hover: boolean;
    click: boolean;
  };
}

export interface PrefsChangeDetail {
  prefs: PortalPreferences;
  prev: PortalPreferences;
  resolvedSoundTheme: SoundThemeId;
  defaultSoundTheme: SoundThemeId;
}

export function isLightTheme(theme: string): boolean {
  return theme.endsWith('-light') || theme === 'catppuccin-latte';
}

function prefersOsLight(): boolean {
  if (typeof window === 'undefined') return false;
  try {
    return window.matchMedia('(prefers-color-scheme: light)').matches;
  } catch {
    return false;
  }
}

export function prefersOsReducedMotion(): boolean {
  if (typeof window === 'undefined') return false;
  try {
    return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  } catch {
    return false;
  }
}

export function isEffectiveReducedMotion(prefs: PortalPreferences): boolean {
  return prefs.reducedMotion !== null ? prefs.reducedMotion : prefersOsReducedMotion();
}

export function getDefaultPreferences(): PortalPreferences {
  const defaultColor = prefersOsLight() ? 'catppuccin-latte' : 'catppuccin-mocha';
  return {
    colorTheme: defaultColor,
    prevColorTheme: 'catppuccin-mocha',
    reducedMotion: null,
    navSide: 'left',
    navHoverExpand: false,
    navPinnedOpen: false,
    narrationMuted: true,
    narrationCaptions: true,
    narrationSpeed: 1,
    transcriptOpen: false,
    soundTheme: 'auto',
    soundHoverEnabled: false,
    soundClickEnabled: false,
    soundVolume: 0.65,
    lastActiveSfxMask: { hover: false, click: true },
  };
}

function sanitizeSpeed(value: unknown): number {
  const num = Number(value);
  return (ALLOWED_SPEEDS as readonly number[]).includes(num) ? num : 1;
}

function clampVolume(value: unknown, fallback: number): number {
  const num = Number(value);
  if (!Number.isFinite(num)) return fallback;
  return Math.max(0, Math.min(1, Number(num.toFixed(2))));
}

function sanitizePreferences(raw: Partial<PortalPreferences>, base: PortalPreferences): PortalPreferences {
  const colorTheme =
    typeof raw.colorTheme === 'string' && raw.colorTheme.trim()
      ? raw.colorTheme.trim()
      : base.colorTheme;
  const prevColorTheme =
    typeof raw.prevColorTheme === 'string' && raw.prevColorTheme.trim()
      ? raw.prevColorTheme.trim()
      : base.prevColorTheme;
  const reducedMotion =
    typeof raw.reducedMotion === 'boolean' || raw.reducedMotion === null
      ? raw.reducedMotion
      : base.reducedMotion;
  const navSide = raw.navSide === 'right' ? 'right' : raw.navSide === 'left' ? 'left' : base.navSide;
  const soundTheme = isValidSoundThemePreference(raw.soundTheme)
    ? raw.soundTheme
    : base.soundTheme;
  const rawMask = raw.lastActiveSfxMask;
  const lastActiveSfxMask =
    rawMask && typeof rawMask.hover === 'boolean' && typeof rawMask.click === 'boolean'
      ? { hover: rawMask.hover, click: rawMask.click }
      : base.lastActiveSfxMask;

  return {
    colorTheme,
    prevColorTheme,
    reducedMotion,
    navSide,
    navHoverExpand:
      typeof raw.navHoverExpand === 'boolean' ? raw.navHoverExpand : base.navHoverExpand,
    navPinnedOpen:
      typeof raw.navPinnedOpen === 'boolean' ? raw.navPinnedOpen : base.navPinnedOpen,
    narrationMuted:
      typeof raw.narrationMuted === 'boolean' ? raw.narrationMuted : base.narrationMuted,
    narrationCaptions:
      typeof raw.narrationCaptions === 'boolean' ? raw.narrationCaptions : base.narrationCaptions,
    narrationSpeed:
      raw.narrationSpeed !== undefined ? sanitizeSpeed(raw.narrationSpeed) : base.narrationSpeed,
    transcriptOpen:
      typeof raw.transcriptOpen === 'boolean' ? raw.transcriptOpen : base.transcriptOpen,
    soundTheme,
    soundHoverEnabled:
      typeof raw.soundHoverEnabled === 'boolean' ? raw.soundHoverEnabled : base.soundHoverEnabled,
    soundClickEnabled:
      typeof raw.soundClickEnabled === 'boolean' ? raw.soundClickEnabled : base.soundClickEnabled,
    soundVolume:
      raw.soundVolume !== undefined ? clampVolume(raw.soundVolume, base.soundVolume) : base.soundVolume,
    lastActiveSfxMask:
      lastActiveSfxMask.hover || lastActiveSfxMask.click
        ? lastActiveSfxMask
        : { hover: false, click: true },
  };
}

export function loadPreferences(): PortalPreferences {
  const defaults = getDefaultPreferences();
  if (typeof window === 'undefined') return defaults;

  try {
    const serialized = window.localStorage.getItem(PREFS_STORAGE_KEY);
    if (serialized) {
      const parsed = JSON.parse(serialized) as Partial<PortalPreferences>;
      return sanitizePreferences(parsed, defaults);
    }

    // Legacy key migration fallback (first load after upgrading to unified prefs).
    const legacyPatch: Partial<PortalPreferences> = {};
    const legacyTheme = window.localStorage.getItem(LEGACY_KEYS.theme);
    const legacyPrev = window.localStorage.getItem(LEGACY_KEYS.prevTheme);
    const legacyMotion = window.localStorage.getItem(LEGACY_KEYS.motion);
    const legacySide = window.localStorage.getItem(LEGACY_KEYS.navSide);
    const legacyHover = window.localStorage.getItem(LEGACY_KEYS.navHover);
    const legacyOpen = window.localStorage.getItem(LEGACY_KEYS.navOpen);

    if (legacyTheme) legacyPatch.colorTheme = legacyTheme;
    if (legacyPrev) legacyPatch.prevColorTheme = legacyPrev;
    if (legacyMotion === 'true' || legacyMotion === 'false') {
      legacyPatch.reducedMotion = legacyMotion === 'true';
    }
    if (legacySide === 'right' || legacySide === 'left') legacyPatch.navSide = legacySide;
    if (legacyHover === 'true' || legacyHover === 'false') {
      legacyPatch.navHoverExpand = legacyHover === 'true';
    }
    if (legacyOpen === 'true' || legacyOpen === 'false') {
      legacyPatch.navPinnedOpen = legacyOpen === 'true';
    }

    return sanitizePreferences(legacyPatch, defaults);
  } catch {
    return defaults;
  }
}

export function applyPreferencesToDocument(prefs: PortalPreferences): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  root.dataset.portalTheme = prefs.colorTheme;
  root.dataset.theme = isLightTheme(prefs.colorTheme) ? 'light' : 'dark';

  if (isEffectiveReducedMotion(prefs)) {
    root.dataset.reducedMotion = 'true';
  } else {
    delete root.dataset.reducedMotion;
  }

  root.dataset.soundTheme = resolveSoundTheme(prefs.colorTheme, prefs.soundTheme);
  root.dataset.sfxHover = String(prefs.soundHoverEnabled);
  root.dataset.sfxClick = String(prefs.soundClickEnabled);
}

function mirrorLegacyKeys(prefs: PortalPreferences): void {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.setItem(LEGACY_KEYS.theme, prefs.colorTheme);
    window.localStorage.setItem(LEGACY_KEYS.prevTheme, prefs.prevColorTheme);
    if (prefs.reducedMotion === null) {
      window.localStorage.removeItem(LEGACY_KEYS.motion);
    } else {
      window.localStorage.setItem(LEGACY_KEYS.motion, String(prefs.reducedMotion));
    }
    window.localStorage.setItem(LEGACY_KEYS.navSide, prefs.navSide);
    window.localStorage.setItem(LEGACY_KEYS.navHover, String(prefs.navHoverExpand));
    window.localStorage.setItem(LEGACY_KEYS.navOpen, String(prefs.navPinnedOpen));
  } catch {
    // Ignore storage quota/privacy failures.
  }
}

function dispatchPrefEvents(prefs: PortalPreferences, prev: PortalPreferences): void {
  if (typeof window === 'undefined') return;
  const defaultSoundTheme = getDefaultSoundTheme(prefs.colorTheme);
  const resolvedSoundTheme = resolveSoundTheme(prefs.colorTheme, prefs.soundTheme);
  const detail: PrefsChangeDetail = {
    prefs,
    prev,
    resolvedSoundTheme,
    defaultSoundTheme,
  };
  window.dispatchEvent(new CustomEvent('pgaaf:prefs-change', { detail }));

  if (prefs.colorTheme !== prev.colorTheme) {
    window.dispatchEvent(
      new CustomEvent('pgaaf:theme-change', {
        detail: { theme: prefs.colorTheme, soundTheme: resolvedSoundTheme },
      }),
    );
  }
  if (isEffectiveReducedMotion(prefs) !== isEffectiveReducedMotion(prev)) {
    window.dispatchEvent(
      new CustomEvent('pgaaf:motion-change', {
        detail: { reduced: isEffectiveReducedMotion(prefs) },
      }),
    );
  }
}

let currentCache: PortalPreferences | null = null;

export function getPreferences(): PortalPreferences {
  if (!currentCache) {
    currentCache = loadPreferences();
  }
  return currentCache;
}

export function savePreferences(patch: Partial<PortalPreferences>): PortalPreferences {
  const prev = getPreferences();
  const nextBase: PortalPreferences = { ...prev };

  // Remember the last active SFX combination whenever hover or click is turned on.
  const nextHover =
    typeof patch.soundHoverEnabled === 'boolean' ? patch.soundHoverEnabled : prev.soundHoverEnabled;
  const nextClick =
    typeof patch.soundClickEnabled === 'boolean' ? patch.soundClickEnabled : prev.soundClickEnabled;
  if ((nextHover || nextClick) && !patch.lastActiveSfxMask) {
    nextBase.lastActiveSfxMask = { hover: nextHover, click: nextClick };
  }

  const next = sanitizePreferences({ ...nextBase, ...patch }, nextBase);
  currentCache = next;

  if (typeof window !== 'undefined') {
    try {
      window.localStorage.setItem(PREFS_STORAGE_KEY, JSON.stringify(next));
    } catch {
      // Ignore storage failures.
    }
    mirrorLegacyKeys(next);
  }

  applyPreferencesToDocument(next);
  dispatchPrefEvents(next, prev);
  return next;
}

export function resetPreferences(): PortalPreferences {
  const prev = getPreferences();
  if (typeof window !== 'undefined') {
    try {
      window.localStorage.removeItem(PREFS_STORAGE_KEY);
      for (const key of Object.values(LEGACY_KEYS)) {
        window.localStorage.removeItem(key);
      }
    } catch {
      // Ignore storage failures.
    }
  }
  const next = getDefaultPreferences();
  currentCache = next;
  applyPreferencesToDocument(next);
  dispatchPrefEvents(next, prev);
  return next;
}

export function subscribePreferences(
  listener: (detail: PrefsChangeDetail) => void,
): () => void {
  if (typeof window === 'undefined') return () => {};
  const handler = (ev: Event) => {
    const ce = ev as CustomEvent<PrefsChangeDetail>;
    if (ce.detail) listener(ce.detail);
  };
  window.addEventListener('pgaaf:prefs-change', handler);
  return () => window.removeEventListener('pgaaf:prefs-change', handler);
}

// ── Global Cross-Tab Sync + Delegated Hover/Click Sound Runtime ─────────────

const INTERACTIVE_SELECTOR =
  'a[href], button:not(:disabled), summary, [role="button"], [role="tab"], [role="option"], select, input[type="checkbox"], input[type="radio"], .pgaaf-card-button';

const CARD_HOVER_SELECTOR =
  '.pgaaf-card-button, .pgaaf-nav a, .pgaaf-sl-nav a, .pgaaf-tree-link';

export function initGlobalSoundEffects(): void {
  if (typeof window === 'undefined') return;
  const win = window as unknown as { __pgaafPrefsRuntimeBound?: boolean };
  const initial = loadPreferences();
  currentCache = initial;
  applyPreferencesToDocument(initial);

  if (win.__pgaafPrefsRuntimeBound) return;
  win.__pgaafPrefsRuntimeBound = true;

  // Cross-tab persistence sync.
  window.addEventListener('storage', (ev) => {
    if (
      ev.key !== null &&
      ev.key !== PREFS_STORAGE_KEY &&
      !Object.values(LEGACY_KEYS).includes(ev.key as (typeof LEGACY_KEYS)[keyof typeof LEGACY_KEYS])
    ) {
      return;
    }
    const prev = currentCache ?? getDefaultPreferences();
    const next = loadPreferences();
    currentCache = next;
    applyPreferencesToDocument(next);
    dispatchPrefEvents(next, prev);
  });

  // Unlock Web Audio silently on first gesture if any SFX mode is active.
  const maybeUnlock = () => {
    const p = getPreferences();
    if (p.soundHoverEnabled || p.soundClickEnabled) {
      unlockAudioContext();
    }
  };
  document.addEventListener('pointerdown', maybeUnlock, { passive: true, capture: true });
  document.addEventListener('keydown', maybeUnlock, { passive: true, capture: true });

  // Hover sound effects (gated to fine mouse pointer + soundHoverEnabled).
  let lastHoverTarget: Element | null = null;

  document.addEventListener(
    'pointerover',
    (ev) => {
      if (ev.pointerType !== 'mouse') return;
      const prefs = getPreferences();
      if (!prefs.soundHoverEnabled) {
        lastHoverTarget = null;
        return;
      }
      const el = (ev.target instanceof Element ? ev.target : null)?.closest(INTERACTIVE_SELECTOR);
      if (!el || el === lastHoverTarget) return;
      lastHoverTarget = el;
      const theme = resolveSoundTheme(prefs.colorTheme, prefs.soundTheme);
      const kind = el.matches(CARD_HOVER_SELECTOR) ? 'hoverCard' : 'hover';
      playSoundCue(kind, { theme, volume: prefs.soundVolume, allowResume: false });
    },
    { passive: true },
  );

  document.addEventListener(
    'pointerout',
    (ev) => {
      if (!lastHoverTarget) return;
      const related = ev.relatedTarget instanceof Node ? ev.relatedTarget : null;
      if (!related || !lastHoverTarget.contains(related)) {
        lastHoverTarget = null;
      }
    },
    { passive: true },
  );

  // Click sound effects (gated to soundClickEnabled; honors data-sfx-handled).
  document.addEventListener('click', (ev) => {
    const prefs = getPreferences();
    if (!prefs.soundClickEnabled) return;
    const target = (ev.target instanceof Element ? ev.target : null)?.closest(INTERACTIVE_SELECTOR);
    if (!target) return;
    if (target.hasAttribute('data-sfx-handled')) return;

    const theme = resolveSoundTheme(prefs.colorTheme, prefs.soundTheme);
    const pressed = target.getAttribute('aria-pressed');
    const expanded = target.getAttribute('aria-expanded');
    const kind =
      pressed !== null
        ? pressed === 'true'
          ? 'toggleOn'
          : 'toggleOff'
        : expanded !== null
          ? expanded === 'true'
            ? 'toggleOn'
            : 'toggleOff'
          : 'click';

    playSoundCue(kind, { theme, volume: prefs.soundVolume, allowResume: true });
  });

  // Keyboard activation feedback for non-native interactive roles.
  document.addEventListener('keydown', (ev) => {
    if (ev.key !== 'Enter' && ev.key !== ' ') return;
    const prefs = getPreferences();
    if (!prefs.soundClickEnabled) return;
    const el = ev.target instanceof Element ? ev.target : null;
    if (!el || el.hasAttribute('data-sfx-handled')) return;
    if (el.tagName === 'BUTTON' || el.tagName === 'A' || el.tagName === 'INPUT') return;
    if (el.matches('[role="button"], [role="tab"]')) {
      const theme = resolveSoundTheme(prefs.colorTheme, prefs.soundTheme);
      playSoundCue('click', { theme, volume: prefs.soundVolume, allowResume: true });
    }
  });
}
