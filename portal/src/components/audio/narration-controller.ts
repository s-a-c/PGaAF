/**
 * PGaAF v3 Documentation Portal — HTML5 Narration & WebVTT Controller
 *
 * Connects pre-rendered Opus/MP3 + WebVTT narration bundles to the persistent
 * muted-by-default bottom audio bar shell and unified user-preferences store.
 */

import { playSoundCue, resolveSoundTheme } from '../../lib/audio-cues';
import { getPreferences, savePreferences, subscribePreferences } from '../../lib/user-preferences';

export interface FallbackStep {
  heading: string;
  narration: string;
}

export interface NarrationClipPayload {
  episodeId: string;
  stem: string;
  title: string;
  audioOpus: string;
  audioMp3: string;
  captionsVtt: string;
  fallbackSteps?: FallbackStep[];
}

export interface VttCue {
  startSec: number;
  endSec: number;
  text: string;
}

function parseVttTime(raw: string): number | null {
  const m = raw.trim().match(/^(?:(\d{2}):)?(\d{2}):(\d{2})[.,](\d{3})$/);
  if (!m) return null;
  const hh = Number(m[1] ?? '0');
  const mm = Number(m[2]);
  const ss = Number(m[3]);
  const ms = Number(m[4]);
  return hh * 3600 + mm * 60 + ss + ms / 1000;
}

export function parseWebVtt(raw: string): VttCue[] {
  const cleaned = raw.replace(/^\uFEFF/, '').replace(/\r\n/g, '\n').replace(/\r/g, '\n');
  const blocks = cleaned.split(/\n{2,}/);
  const cues: VttCue[] = [];

  for (const block of blocks) {
    const trimmed = block.trim();
    if (!trimmed || trimmed.startsWith('WEBVTT') || trimmed.startsWith('NOTE')) continue;
    const lines = trimmed.split('\n');
    const timingIdx = lines.findIndex((l) => l.includes('-->'));
    if (timingIdx === -1) continue;
    const [rawStart, rawEnd] = lines[timingIdx].split('-->');
    if (!rawStart || !rawEnd) continue;
    const startSec = parseVttTime(rawStart);
    const endSec = parseVttTime(rawEnd.trim().split(/\s+/)[0]);
    if (startSec === null || endSec === null) continue;
    const text = lines
      .slice(timingIdx + 1)
      .join(' ')
      .replace(/\s+/g, ' ')
      .trim();
    if (!text) continue;
    cues.push({ startSec, endSec, text });
  }
  return cues;
}

function formatClock(sec: number): string {
  if (!Number.isFinite(sec) || sec < 0) return '0:00';
  const whole = Math.floor(sec);
  const mm = Math.floor(whole / 60);
  const ss = whole % 60;
  return `${mm}:${String(ss).padStart(2, '0')}`;
}

export function initNarrationController(): void {
  if (typeof window === 'undefined' || typeof document === 'undefined') return;

  const shell = document.querySelector<HTMLElement>('[data-audio-shell]');
  if (!shell || shell.dataset.narrationBound === '1') return;

  const audio = shell.querySelector<HTMLAudioElement>('[data-narration-audio]');
  const srcOpus = shell.querySelector<HTMLSourceElement>('[data-audio-src-opus]');
  const srcMp3 = shell.querySelector<HTMLSourceElement>('[data-audio-src-mp3]');
  const trackEl = shell.querySelector<HTMLTrackElement>('[data-audio-track]');
  const playBtn = shell.querySelector<HTMLButtonElement>('[data-audio-play]');
  const scrub = shell.querySelector<HTMLInputElement>('[data-audio-scrub]');
  const titleEl = shell.querySelector<HTMLElement>('[data-audio-title]');
  const timeEl = shell.querySelector<HTMLElement>('[data-audio-time]');
  const captionBar = shell.querySelector<HTMLElement>('[data-audio-caption-bar]');
  const captionText = shell.querySelector<HTMLElement>('[data-audio-caption-text]');
  const transcriptBody = shell.querySelector<HTMLElement>('[data-audio-transcript-body]');
  const episodePicker = shell.querySelector<HTMLSelectElement>('[data-audio-episode-picker]');
  const catalogScript = shell.querySelector<HTMLScriptElement>('[data-narration-catalog]');

  if (!audio || !srcOpus || !srcMp3 || !trackEl) return;
  shell.dataset.narrationBound = '1';

  let catalog: NarrationClipPayload[] = [];
  if (catalogScript?.textContent) {
    try {
      catalog = JSON.parse(catalogScript.textContent) as NarrationClipPayload[];
    } catch {
      catalog = [];
    }
  }

  let activeClip: NarrationClipPayload | null = null;
  let cues: VttCue[] = [];
  let activeCueIdx = -1;
  let fetchSeq = 0;

  function applyMediaPrefs() {
    const prefs = getPreferences();
    audio!.muted = prefs.narrationMuted;
    audio!.playbackRate = prefs.narrationSpeed;

    // Keep native track hidden so our theme-synced WCAG caption bar renders consistently.
    const tracks = audio!.textTracks;
    for (let i = 0; i < tracks.length; i += 1) {
      tracks[i].mode = prefs.narrationCaptions ? 'hidden' : 'disabled';
    }
    if (!prefs.narrationCaptions && captionBar) {
      captionBar.hidden = true;
    } else if (activeCueIdx >= 0 && cues[activeCueIdx]) {
      renderActiveCaption(cues[activeCueIdx].text);
    }
  }

  function renderActiveCaption(text: string) {
    if (!captionBar || !captionText) return;
    const prefs = getPreferences();
    if (!prefs.narrationCaptions || !text || (audio!.paused && audio!.currentTime === 0)) {
      captionBar.hidden = true;
      return;
    }
    captionText.textContent = text;
    captionBar.hidden = false;
  }

  function updatePlayUi() {
    if (!playBtn) return;
    const playing = !audio!.paused && !audio!.ended;
    playBtn.setAttribute('aria-pressed', String(playing));
    playBtn.setAttribute('aria-label', playing ? 'Pause narration' : 'Play narration');
    playBtn.textContent = playing ? 'Pause' : 'Play';
  }

  function updateTimeUi() {
    const dur = Number.isFinite(audio!.duration) ? audio!.duration : 0;
    const cur = Number.isFinite(audio!.currentTime) ? audio!.currentTime : 0;
    if (timeEl) {
      timeEl.textContent = `${formatClock(cur)} / ${formatClock(dur)}`;
    }
    if (scrub && dur > 0) {
      scrub.value = String(Math.min(100, Math.max(0, (cur / dur) * 100)));
    }
  }

  function setActiveCue(nextIdx: number) {
    if (nextIdx === activeCueIdx) return;
    activeCueIdx = nextIdx;
    if (transcriptBody) {
      const buttons = transcriptBody.querySelectorAll<HTMLButtonElement>('.pgaaf-tx-cue');
      buttons.forEach((btn, idx) => {
        if (idx === activeCueIdx) {
          btn.setAttribute('aria-current', 'true');
        } else {
          btn.removeAttribute('aria-current');
        }
      });
    }
    if (activeCueIdx >= 0 && cues[activeCueIdx]) {
      renderActiveCaption(cues[activeCueIdx].text);
    } else if (captionBar) {
      captionBar.hidden = true;
    }
  }

  function syncCueFromClock() {
    if (cues.length === 0) return;
    const t = audio!.currentTime;
    let found = -1;
    for (let i = 0; i < cues.length; i += 1) {
      if (t >= cues[i].startSec && t <= cues[i].endSec + 0.08) {
        found = i;
        break;
      }
    }
    setActiveCue(found);
  }

  function renderTranscriptCues(nextCues: VttCue[], fallbackSteps?: FallbackStep[]) {
    if (!transcriptBody) return;
    transcriptBody.textContent = '';

    if (nextCues.length > 0) {
      const frag = document.createDocumentFragment();
      nextCues.forEach((cue, idx) => {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'pgaaf-tx-cue';
        btn.dataset.cueStart = String(cue.startSec);
        btn.setAttribute('aria-label', `Jump to ${formatClock(cue.startSec)}: ${cue.text}`);

        const stamp = document.createElement('span');
        stamp.className = 'pgaaf-tx-time';
        stamp.textContent = formatClock(cue.startSec);

        const copy = document.createElement('span');
        copy.className = 'pgaaf-tx-text';
        copy.textContent = cue.text;

        if (idx === activeCueIdx) btn.setAttribute('aria-current', 'true');
        btn.append(stamp, copy);

        btn.addEventListener('click', () => {
          if (!activeClip) return;
          audio!.currentTime = cue.startSec;
          setActiveCue(idx);
          if (audio!.paused) {
            void audio!.play().catch(() => {});
          }
        });
        frag.appendChild(btn);
      });
      transcriptBody.appendChild(frag);
      return;
    }

    if (fallbackSteps && fallbackSteps.length > 0) {
      const list = document.createElement('ol');
      list.className = 'pgaaf-tx-fallback';
      fallbackSteps.forEach((step) => {
        const li = document.createElement('li');
        const strong = document.createElement('strong');
        strong.textContent = `${step.heading}: `;
        li.append(strong, document.createTextNode(step.narration));
        list.appendChild(li);
      });
      transcriptBody.appendChild(list);
      return;
    }

    const p = document.createElement('p');
    p.className = 'pgaaf-tx-empty';
    p.textContent = 'Select an episode above to load synced narration audio, WebVTT captions, and transcript.';
    transcriptBody.appendChild(p);
  }

  async function fetchTranscriptForClip(clip: NarrationClipPayload, seq: number) {
    try {
      const res = await fetch(clip.captionsVtt);
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const raw = await res.text();
      if (seq !== fetchSeq) return;
      cues = parseWebVtt(raw);
      activeCueIdx = -1;
      renderTranscriptCues(cues, clip.fallbackSteps);
    } catch {
      if (seq !== fetchSeq) return;
      cues = [];
      activeCueIdx = -1;
      renderTranscriptCues([], clip.fallbackSteps);
    }
  }

  function loadClip(clip: NarrationClipPayload, autoPlay = false) {
    const isSame = activeClip?.stem === clip.stem;
    activeClip = clip;

    if (!isSame) {
      fetchSeq += 1;
      const seq = fetchSeq;
      cues = [];
      activeCueIdx = -1;
      srcOpus!.src = clip.audioOpus;
      srcMp3!.src = clip.audioMp3;
      trackEl!.src = clip.captionsVtt;
      trackEl!.default = true;
      audio!.load();
      applyMediaPrefs();
      if (scrub) {
        scrub.disabled = false;
        scrub.value = '0';
      }
      if (playBtn) {
        playBtn.disabled = false;
      }
      if (titleEl) {
        titleEl.textContent = `${clip.episodeId.toUpperCase()} · ${clip.title}`;
      }
      if (timeEl) {
        timeEl.textContent = '0:00 / 0:00';
      }
      if (episodePicker && episodePicker.value !== clip.stem) {
        episodePicker.value = clip.stem;
      }
      if (captionBar) captionBar.hidden = true;
      void fetchTranscriptForClip(clip, seq);
    } else {
      applyMediaPrefs();
    }

    if (autoPlay) {
      // Explicit Listen action unmutes narration if the reader opted in via Listen.
      const prefs = getPreferences();
      if (prefs.narrationMuted) {
        savePreferences({ narrationMuted: false });
      }
      audio!.muted = false;
      void audio!.play().catch(() => {});
    }
  }

  playBtn?.addEventListener('click', () => {
    if (!activeClip) return;
    const prefs = getPreferences();
    if (audio!.paused || audio!.ended) {
      void audio!.play().catch(() => {});
      if (prefs.soundClickEnabled) {
        playSoundCue('toggleOn', {
          theme: resolveSoundTheme(prefs.colorTheme, prefs.soundTheme),
          volume: prefs.soundVolume,
          allowResume: true,
        });
      }
    } else {
      audio!.pause();
      if (prefs.soundClickEnabled) {
        playSoundCue('toggleOff', {
          theme: resolveSoundTheme(prefs.colorTheme, prefs.soundTheme),
          volume: prefs.soundVolume,
          allowResume: true,
        });
      }
    }
  });

  scrub?.addEventListener('input', () => {
    const dur = Number.isFinite(audio!.duration) ? audio!.duration : 0;
    if (dur <= 0) return;
    const pct = Math.max(0, Math.min(100, Number(scrub.value)));
    audio!.currentTime = (pct / 100) * dur;
    syncCueFromClock();
    updateTimeUi();
  });

  episodePicker?.addEventListener('change', () => {
    const stem = episodePicker.value;
    if (!stem) return;
    const found = catalog.find((item) => item.stem === stem);
    if (found) {
      loadClip(found, false);
    }
  });

  audio.addEventListener('play', updatePlayUi);
  audio.addEventListener('pause', updatePlayUi);
  audio.addEventListener('ended', () => {
    updatePlayUi();
    setActiveCue(-1);
  });
  audio.addEventListener('loadedmetadata', () => {
    applyMediaPrefs();
    updateTimeUi();
  });
  audio.addEventListener('timeupdate', () => {
    updateTimeUi();
    syncCueFromClock();
  });
  audio.addEventListener('ratechange', updateTimeUi);

  // Sync from HTML5 text track cuechange when available.
  const firstTrack = audio.textTracks[0];
  if (firstTrack) {
    firstTrack.addEventListener('cuechange', () => {
      const prefs = getPreferences();
      if (!prefs.narrationCaptions) {
        if (captionBar) captionBar.hidden = true;
        return;
      }
      const active = firstTrack.activeCues;
      if (active && active.length > 0) {
        const vttCue = active[0] as VTTCue;
        if (vttCue && typeof vttCue.text === 'string' && vttCue.text.trim()) {
          renderActiveCaption(vttCue.text.trim());
        }
      }
    });
  }

  subscribePreferences(() => applyMediaPrefs());
  applyMediaPrefs();
  updatePlayUi();

  window.addEventListener('pgaaf:narration-load', (ev: Event) => {
    const ce = ev as CustomEvent<{
      episodeId?: string;
      stem?: string;
      title?: string;
      audioOpus?: string;
      audioMp3?: string;
      captionsVtt?: string;
      fallbackSteps?: FallbackStep[];
      autoPlay?: boolean;
    }>;
    const d = ce.detail;
    if (!d) return;
    const matched = catalog.find((item) => item.stem === d.stem || item.episodeId === d.episodeId);
    if (matched) {
      loadClip(
        {
          ...matched,
          fallbackSteps: d.fallbackSteps ?? matched.fallbackSteps,
        },
        Boolean(d.autoPlay),
      );
      return;
    }
    if (d.audioOpus && d.audioMp3 && d.captionsVtt) {
      loadClip(
        {
          episodeId: d.episodeId ?? 'ep',
          stem: d.stem ?? d.episodeId ?? 'clip',
          title: d.title ?? 'Narration',
          audioOpus: d.audioOpus,
          audioMp3: d.audioMp3,
          captionsVtt: d.captionsVtt,
          fallbackSteps: d.fallbackSteps,
        },
        Boolean(d.autoPlay),
      );
    }
  });

  // Auto-load the current episode when viewing an Explainer Episode page (stays muted).
  const expPlayer = document.querySelector<HTMLElement>('[data-explainer-player]');
  if (expPlayer) {
    const epId = expPlayer.dataset.narrationEpisode ?? '';
    const opus = expPlayer.dataset.narrationOpus ?? '';
    const mp3 = expPlayer.dataset.narrationMp3 ?? '';
    const vtt = expPlayer.dataset.narrationVtt ?? '';
    const stepsEl = expPlayer.querySelector<HTMLScriptElement>('[data-exp-steps]');
    let fallbackSteps: FallbackStep[] = [];
    if (stepsEl?.textContent) {
      try {
        fallbackSteps = JSON.parse(stepsEl.textContent) as FallbackStep[];
      } catch {
        fallbackSteps = [];
      }
    }
    const matched = catalog.find((item) => item.episodeId === epId);
    if (matched) {
      loadClip({ ...matched, fallbackSteps }, false);
    } else if (opus && mp3 && vtt) {
      const heading = document.querySelector('h1')?.textContent?.trim() ?? epId;
      loadClip(
        {
          episodeId: epId,
          stem: epId,
          title: heading,
          audioOpus: opus,
          audioMp3: mp3,
          captionsVtt: vtt,
          fallbackSteps,
        },
        false,
      );
    }
  }
}
