/**
 * PGaAF v3 Documentation Portal — Themed Web Audio Sound Cue Engine
 *
 * Pure Web Audio API synthesis (zero external audio files, zero dependencies).
 * Six curated sound themes mapped to all 22 color themes in the Theme Token Matrix.
 * Supports independent activation for hover and click events plus explicit previews.
 */

export type SoundThemeId =
  | 'velvet'
  | 'blueprint'
  | 'signal'
  | 'mechanical'
  | 'paper'
  | 'clarity';

export type SoundThemePreference = 'auto' | SoundThemeId;

export type SoundCueKind =
  | 'hover'
  | 'hoverCard'
  | 'click'
  | 'toggleOn'
  | 'toggleOff'
  | 'themePreview';

export interface SoundThemeMeta {
  id: SoundThemeId;
  label: string;
  description: string;
}

export const SOUND_THEMES: readonly SoundThemeMeta[] = [
  {
    id: 'velvet',
    label: 'Velvet Chime',
    description: 'Warm sine and triangle harmonic plucks tuned for Catppuccin and Pastel palettes.',
  },
  {
    id: 'blueprint',
    label: 'Blueprint Telemetry',
    description: 'Crisp technical sonar pings and relay detents tuned for Blueprint drafting themes.',
  },
  {
    id: 'signal',
    label: 'Signal Pulse',
    description: 'Tight synth frequency sweeps and precision ticks tuned for Signal Flow.',
  },
  {
    id: 'mechanical',
    label: 'Tactile Mechanical',
    description: 'Damped keycap thocks and micro-detents tuned for Classic and Playbook.',
  },
  {
    id: 'paper',
    label: 'Editorial Paper & Ink',
    description: 'Soft filtered brush ticks and wood resonance tuned for Editorial, Notebook, and Sketch.',
  },
  {
    id: 'clarity',
    label: 'High-Contrast Clarity',
    description: 'Distinct pure-tone intervals tuned for WCAG AAA HC Dark and HC Light modes.',
  },
] as const;

export const COLOR_THEME_DEFAULT_SOUND: Readonly<Record<string, SoundThemeId>> = {
  // Catppuccin (4 flavors) -> Velvet Chime
  'catppuccin-mocha': 'velvet',
  'catppuccin-macchiato': 'velvet',
  'catppuccin-frappe': 'velvet',
  'catppuccin-latte': 'velvet',

  // Archify Pastel -> Velvet Chime
  'archify-pastel-dark': 'velvet',
  'archify-pastel-light': 'velvet',

  // Archify Blueprint -> Blueprint Telemetry
  'archify-blueprint-dark': 'blueprint',
  'archify-blueprint-light': 'blueprint',

  // Archify Signal Flow -> Signal Pulse
  'archify-signal-flow-dark': 'signal',
  'archify-signal-flow-light': 'signal',

  // Archify Classic & Playbook -> Tactile Mechanical
  'archify-classic-dark': 'mechanical',
  'archify-classic-light': 'mechanical',
  'archify-playbook-dark': 'mechanical',
  'archify-playbook-light': 'mechanical',

  // Archify Editorial, Notebook, & Sketch -> Editorial Paper & Ink
  'archify-editorial-dark': 'paper',
  'archify-editorial-light': 'paper',
  'archify-notebook-dark': 'paper',
  'archify-notebook-light': 'paper',
  'archify-sketch-dark': 'paper',
  'archify-sketch-light': 'paper',

  // High-Contrast AAA -> High-Contrast Clarity
  'hc-dark': 'clarity',
  'hc-light': 'clarity',
};

const VALID_SOUND_THEMES = new Set<string>(SOUND_THEMES.map((t) => t.id));

export function isValidSoundThemeId(value: unknown): value is SoundThemeId {
  return typeof value === 'string' && VALID_SOUND_THEMES.has(value);
}

export function isValidSoundThemePreference(value: unknown): value is SoundThemePreference {
  return value === 'auto' || isValidSoundThemeId(value);
}

export function getDefaultSoundTheme(colorTheme: string): SoundThemeId {
  return COLOR_THEME_DEFAULT_SOUND[colorTheme] ?? 'velvet';
}

export function resolveSoundTheme(
  colorTheme: string,
  pref: SoundThemePreference,
): SoundThemeId {
  if (pref !== 'auto' && isValidSoundThemeId(pref)) return pref;
  return getDefaultSoundTheme(colorTheme);
}

export function getSoundThemeMeta(id: SoundThemeId): SoundThemeMeta {
  return SOUND_THEMES.find((t) => t.id === id) ?? SOUND_THEMES[0];
}

// ── Singleton Web Audio Context & Synthesis Helpers ─────────────────────────

let sharedCtx: AudioContext | null = null;
let noiseBuffer: AudioBuffer | null = null;
let lastHoverAt = 0;
let lastClickAt = 0;

const HOVER_COOLDOWN_MS = 45;
const CLICK_COOLDOWN_MS = 35;

function getAudioContext(allowCreate: boolean): AudioContext | null {
  if (typeof window === 'undefined') return null;
  if (sharedCtx) return sharedCtx;
  if (!allowCreate) return null;
  const Ctor =
    window.AudioContext ||
    (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!Ctor) return null;
  try {
    sharedCtx = new Ctor();
  } catch {
    return null;
  }
  return sharedCtx;
}

export function unlockAudioContext(): void {
  const ctx = getAudioContext(true);
  if (ctx && ctx.state === 'suspended') {
    void ctx.resume().catch(() => {});
  }
}

function getNoiseBuffer(ctx: AudioContext): AudioBuffer {
  if (noiseBuffer && noiseBuffer.sampleRate === ctx.sampleRate) {
    return noiseBuffer;
  }
  const length = Math.max(1, Math.floor(ctx.sampleRate * 0.08));
  const buf = ctx.createBuffer(1, length, ctx.sampleRate);
  const ch = buf.getChannelData(0);
  for (let i = 0; i < length; i += 1) {
    ch[i] = Math.random() * 2 - 1;
  }
  noiseBuffer = buf;
  return buf;
}

function scheduleTone(
  ctx: AudioContext,
  startOffset: number,
  duration: number,
  freqStart: number,
  freqEnd: number,
  type: OscillatorType,
  gainPeak: number,
  filterFreq?: number,
): void {
  const t0 = ctx.currentTime + startOffset;
  const t1 = t0 + duration;
  const osc = ctx.createOscillator();
  const gain = ctx.createGain();
  osc.type = type;
  osc.frequency.setValueAtTime(Math.max(40, freqStart), t0);
  if (freqEnd !== freqStart) {
    osc.frequency.exponentialRampToValueAtTime(Math.max(40, freqEnd), t1);
  }

  gain.gain.setValueAtTime(0.0001, t0);
  gain.gain.linearRampToValueAtTime(Math.max(0.0002, gainPeak), t0 + Math.min(0.006, duration * 0.28));
  gain.gain.exponentialRampToValueAtTime(0.0001, t1);

  if (filterFreq) {
    const filter = ctx.createBiquadFilter();
    filter.type = 'lowpass';
    filter.frequency.setValueAtTime(filterFreq, t0);
    osc.connect(filter);
    filter.connect(gain);
  } else {
    osc.connect(gain);
  }
  gain.connect(ctx.destination);
  osc.start(t0);
  osc.stop(t1 + 0.01);
}

function scheduleFilteredNoise(
  ctx: AudioContext,
  startOffset: number,
  duration: number,
  centerFreq: number,
  q: number,
  gainPeak: number,
  filterType: BiquadFilterType = 'bandpass',
): void {
  const t0 = ctx.currentTime + startOffset;
  const t1 = t0 + duration;
  const src = ctx.createBufferSource();
  src.buffer = getNoiseBuffer(ctx);

  const filter = ctx.createBiquadFilter();
  filter.type = filterType;
  filter.frequency.setValueAtTime(centerFreq, t0);
  filter.Q.setValueAtTime(q, t0);

  const gain = ctx.createGain();
  gain.gain.setValueAtTime(0.0001, t0);
  gain.gain.linearRampToValueAtTime(Math.max(0.0002, gainPeak), t0 + Math.min(0.003, duration * 0.25));
  gain.gain.exponentialRampToValueAtTime(0.0001, t1);

  src.connect(filter);
  filter.connect(gain);
  gain.connect(ctx.destination);
  src.start(t0);
  src.stop(t1 + 0.008);
}

function synthesizeThemeCue(
  ctx: AudioContext,
  theme: SoundThemeId,
  kind: SoundCueKind,
  base: number,
): void {
  switch (theme) {
    case 'velvet': {
      // Warm harmonic sine/triangle chimes
      if (kind === 'hover') {
        scheduleTone(ctx, 0, 0.055, 520, 560, 'sine', base * 0.34);
      } else if (kind === 'hoverCard') {
        scheduleTone(ctx, 0, 0.08, 440, 494, 'sine', base * 0.36);
        scheduleTone(ctx, 0.025, 0.09, 659, 659, 'triangle', base * 0.16, 1800);
      } else if (kind === 'click') {
        scheduleTone(ctx, 0, 0.09, 392, 523, 'triangle', base * 0.65, 2200);
        scheduleTone(ctx, 0, 0.07, 784, 784, 'sine', base * 0.22);
      } else if (kind === 'toggleOn') {
        scheduleTone(ctx, 0, 0.08, 440, 554, 'sine', base * 0.58);
        scheduleTone(ctx, 0.045, 0.11, 659, 659, 'sine', base * 0.48);
      } else if (kind === 'toggleOff') {
        scheduleTone(ctx, 0, 0.08, 523, 392, 'sine', base * 0.5);
        scheduleTone(ctx, 0.04, 0.09, 330, 294, 'sine', base * 0.34);
      } else {
        scheduleTone(ctx, 0, 0.11, 392, 392, 'sine', base * 0.5);
        scheduleTone(ctx, 0.055, 0.13, 494, 494, 'sine', base * 0.48);
        scheduleTone(ctx, 0.11, 0.18, 587, 587, 'triangle', base * 0.42, 2400);
      }
      break;
    }

    case 'blueprint': {
      // Crisp telemetry sonar pings & relay detents
      if (kind === 'hover') {
        scheduleTone(ctx, 0, 0.032, 980, 1080, 'sine', base * 0.24);
      } else if (kind === 'hoverCard') {
        scheduleTone(ctx, 0, 0.045, 880, 1175, 'sine', base * 0.3);
        scheduleTone(ctx, 0.025, 0.035, 1760, 1760, 'sine', base * 0.1);
      } else if (kind === 'click') {
        scheduleTone(ctx, 0, 0.045, 660, 440, 'triangle', base * 0.55, 2600);
        scheduleTone(ctx, 0.015, 0.06, 1320, 1320, 'sine', base * 0.28);
      } else if (kind === 'toggleOn') {
        scheduleTone(ctx, 0, 0.04, 740, 740, 'sine', base * 0.52);
        scheduleTone(ctx, 0.04, 0.075, 1110, 1110, 'sine', base * 0.5);
      } else if (kind === 'toggleOff') {
        scheduleTone(ctx, 0, 0.04, 988, 988, 'sine', base * 0.45);
        scheduleTone(ctx, 0.038, 0.07, 587, 587, 'sine', base * 0.42);
      } else {
        scheduleTone(ctx, 0, 0.055, 660, 660, 'sine', base * 0.5);
        scheduleTone(ctx, 0.06, 0.06, 990, 990, 'sine', base * 0.46);
        scheduleTone(ctx, 0.12, 0.11, 1320, 1320, 'sine', base * 0.38);
      }
      break;
    }

    case 'signal': {
      // Tight precision synth frequency sweeps
      if (kind === 'hover') {
        scheduleTone(ctx, 0, 0.035, 720, 960, 'sawtooth', base * 0.16, 2200);
      } else if (kind === 'hoverCard') {
        scheduleTone(ctx, 0, 0.055, 600, 1020, 'square', base * 0.14, 1900);
      } else if (kind === 'click') {
        scheduleTone(ctx, 0, 0.05, 880, 320, 'sawtooth', base * 0.36, 2400);
        scheduleTone(ctx, 0, 0.06, 1760, 880, 'sine', base * 0.22);
      } else if (kind === 'toggleOn') {
        scheduleTone(ctx, 0, 0.07, 420, 1120, 'triangle', base * 0.52, 2800);
      } else if (kind === 'toggleOff') {
        scheduleTone(ctx, 0, 0.07, 980, 360, 'triangle', base * 0.48, 2200);
      } else {
        scheduleTone(ctx, 0, 0.06, 480, 960, 'sawtooth', base * 0.24, 2400);
        scheduleTone(ctx, 0.065, 0.1, 960, 1440, 'triangle', base * 0.42, 3200);
      }
      break;
    }

    case 'mechanical': {
      // Damped keycap thocks and micro-detents
      if (kind === 'hover') {
        scheduleFilteredNoise(ctx, 0, 0.018, 2600, 3.2, base * 0.34);
      } else if (kind === 'hoverCard') {
        scheduleFilteredNoise(ctx, 0, 0.024, 2200, 2.8, base * 0.4);
        scheduleTone(ctx, 0, 0.028, 240, 180, 'triangle', base * 0.22, 900);
      } else if (kind === 'click') {
        scheduleFilteredNoise(ctx, 0, 0.026, 2100, 2.4, base * 0.85);
        scheduleTone(ctx, 0, 0.045, 220, 105, 'triangle', base * 0.82, 850);
      } else if (kind === 'toggleOn') {
        scheduleFilteredNoise(ctx, 0, 0.022, 2500, 2.8, base * 0.75);
        scheduleTone(ctx, 0, 0.04, 280, 340, 'triangle', base * 0.65, 1100);
        scheduleTone(ctx, 0.032, 0.038, 420, 320, 'sine', base * 0.35);
      } else if (kind === 'toggleOff') {
        scheduleFilteredNoise(ctx, 0, 0.022, 1650, 2.5, base * 0.7);
        scheduleTone(ctx, 0, 0.045, 240, 130, 'triangle', base * 0.65, 780);
      } else {
        scheduleFilteredNoise(ctx, 0, 0.022, 2300, 2.6, base * 0.7);
        scheduleTone(ctx, 0, 0.04, 210, 115, 'triangle', base * 0.65, 850);
        scheduleFilteredNoise(ctx, 0.075, 0.025, 2800, 2.9, base * 0.75);
        scheduleTone(ctx, 0.075, 0.048, 310, 190, 'triangle', base * 0.7, 1100);
      }
      break;
    }

    case 'paper': {
      // Soft brush ticks & muted wooden resonance
      if (kind === 'hover') {
        scheduleFilteredNoise(ctx, 0, 0.028, 1700, 1.4, base * 0.28, 'bandpass');
      } else if (kind === 'hoverCard') {
        scheduleFilteredNoise(ctx, 0, 0.042, 1450, 1.2, base * 0.36, 'bandpass');
        scheduleTone(ctx, 0, 0.05, 310, 280, 'sine', base * 0.16, 800);
      } else if (kind === 'click') {
        scheduleFilteredNoise(ctx, 0, 0.032, 1250, 1.6, base * 0.56, 'bandpass');
        scheduleTone(ctx, 0, 0.065, 340, 210, 'sine', base * 0.52, 950);
      } else if (kind === 'toggleOn') {
        scheduleFilteredNoise(ctx, 0, 0.03, 1850, 1.4, base * 0.44);
        scheduleTone(ctx, 0, 0.075, 330, 440, 'triangle', base * 0.42, 1050);
      } else if (kind === 'toggleOff') {
        scheduleFilteredNoise(ctx, 0, 0.03, 1100, 1.4, base * 0.42);
        scheduleTone(ctx, 0, 0.075, 390, 260, 'triangle', base * 0.38, 880);
      } else {
        scheduleFilteredNoise(ctx, 0, 0.045, 1600, 1.2, base * 0.45);
        scheduleTone(ctx, 0.01, 0.09, 320, 380, 'sine', base * 0.42, 1000);
        scheduleTone(ctx, 0.075, 0.11, 440, 415, 'triangle', base * 0.36, 1100);
      }
      break;
    }

    case 'clarity': {
      // Distinct, unambiguous pure-tone intervals for WCAG AAA clarity
      if (kind === 'hover') {
        scheduleTone(ctx, 0, 0.04, 660, 660, 'sine', base * 0.44);
      } else if (kind === 'hoverCard') {
        scheduleTone(ctx, 0, 0.05, 880, 880, 'sine', base * 0.48);
      } else if (kind === 'click') {
        scheduleTone(ctx, 0, 0.07, 523, 523, 'sine', base * 0.72);
        scheduleTone(ctx, 0.035, 0.075, 784, 784, 'sine', base * 0.56);
      } else if (kind === 'toggleOn') {
        scheduleTone(ctx, 0, 0.065, 523, 523, 'sine', base * 0.68);
        scheduleTone(ctx, 0.05, 0.09, 1046, 1046, 'sine', base * 0.62);
      } else if (kind === 'toggleOff') {
        scheduleTone(ctx, 0, 0.065, 880, 880, 'sine', base * 0.62);
        scheduleTone(ctx, 0.05, 0.09, 440, 440, 'sine', base * 0.58);
      } else {
        scheduleTone(ctx, 0, 0.075, 523, 523, 'sine', base * 0.65);
        scheduleTone(ctx, 0.07, 0.075, 784, 784, 'sine', base * 0.65);
        scheduleTone(ctx, 0.14, 0.12, 1046, 1046, 'sine', base * 0.6);
      }
      break;
    }
  }
}

export interface PlaySoundOptions {
  theme: SoundThemeId;
  volume?: number;
  allowResume?: boolean;
}

export function playSoundCue(kind: SoundCueKind, options: PlaySoundOptions): boolean {
  if (typeof window === 'undefined') return false;
  const volume = Math.max(0, Math.min(1, options.volume ?? 0.65));
  if (volume <= 0.001) return false;

  const isHover = kind === 'hover' || kind === 'hoverCard';
  const now = performance.now();
  if (isHover) {
    if (now - lastHoverAt < HOVER_COOLDOWN_MS) return false;
    lastHoverAt = now;
  } else {
    if (now - lastClickAt < CLICK_COOLDOWN_MS) return false;
    lastClickAt = now;
  }

  const allowResume = options.allowResume ?? !isHover;
  const ctx = getAudioContext(allowResume);
  if (!ctx) return false;

  if (ctx.state === 'suspended') {
    if (!allowResume) return false;
    void ctx
      .resume()
      .then(() => {
        synthesizeThemeCue(ctx, options.theme, kind, volume * 0.11);
      })
      .catch(() => {});
    return true;
  }

  try {
    synthesizeThemeCue(ctx, options.theme, kind, volume * 0.11);
    return true;
  } catch {
    return false;
  }
}
