#!/usr/bin/env node
/**
 * Generate STE100 Narration Bundles (32 kbps mono Opus + 48 kbps mono MP3 fallback
 * + synced WebVTT captions + manifest.json) using uvx edge-tts and ffmpeg.
 *
 * Locked voice (S-1136): en-US-AndrewNeural at +0%.
 * Scratch workspace: portal/.tmp-narration/ (always cleaned up in finally).
 */
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const PORTAL_ROOT = path.resolve(__dirname, '..');
const NARRATION_DIR = path.join(PORTAL_ROOT, 'narration');
const AUDIO_DIR = path.join(PORTAL_ROOT, 'public', 'audio');
const TMP_DIR = path.join(PORTAL_ROOT, '.tmp-narration');

const VOICE = 'en-US-AndrewNeural';
const RATE = '+0%';
const BUDGET_BYTES = 25 * 1024 * 1024;
const BASE_URL = '/PGaAF/audio';

function parseArgs(argv) {
  let force = false;
  let episode = null;
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--force') {
      force = true;
    } else if (arg === '--episode' && i + 1 < argv.length) {
      episode = argv[i + 1];
      i += 1;
    } else if (arg.startsWith('--episode=')) {
      episode = arg.slice('--episode='.length);
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  return { force, episode };
}

function cleanSpoken(text) {
  return text
    .replace(/`([^`]+)`/g, '$1')
    .replace(/\*\*([^*]+)\*\*/g, '$1')
    .replace(/\*([^*]+)\*/g, '$1')
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/\s+/g, ' ')
    .trim();
}

function parseScriptMarkdown(raw) {
  const lines = raw.split(/\r?\n/);
  let title = '';
  const sections = [];
  let current = null;

  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    if (trimmed.startsWith('# ')) {
      title = cleanSpoken(trimmed.slice(2));
      continue;
    }
    if (trimmed.startsWith('## ')) {
      if (current) sections.push(current);
      current = { heading: cleanSpoken(trimmed.slice(3)), body: [] };
      continue;
    }
    if (current) {
      current.body.push(cleanSpoken(trimmed));
    } else {
      current = { heading: 'Overview', body: [cleanSpoken(trimmed)] };
    }
  }
  if (current) sections.push(current);

  const normalizedSections = sections.map((s) => ({
    heading: s.heading,
    text: s.body.join(' '),
  }));

  const spokenParts = [];
  if (title) spokenParts.push(`${title}.`);
  for (const sec of normalizedSections) {
    if (sec.heading && sec.heading !== 'Overview') {
      spokenParts.push(`${sec.heading}.`);
    }
    if (sec.text) spokenParts.push(sec.text);
  }
  const spokenText = spokenParts.join('\n\n');
  const wordCount = spokenText.split(/\s+/).filter(Boolean).length;

  return { title, sections: normalizedSections, spokenText, wordCount };
}

function parseTimestampMs(ts) {
  const m = ts.trim().match(/^(\d{2}):(\d{2}):(\d{2})[,.](\d{3})$/);
  if (!m) return null;
  const [, hh, mm, ss, ms] = m;
  return (
    Number(hh) * 3_600_000 +
    Number(mm) * 60_000 +
    Number(ss) * 1_000 +
    Number(ms)
  );
}

function formatVttTimestamp(ms) {
  const clamped = Math.max(0, Math.round(ms));
  const hh = Math.floor(clamped / 3_600_000);
  const mm = Math.floor((clamped % 3_600_000) / 60_000);
  const ss = Math.floor((clamped % 60_000) / 1_000);
  const rem = clamped % 1_000;
  return (
    String(hh).padStart(2, '0') +
    ':' +
    String(mm).padStart(2, '0') +
    ':' +
    String(ss).padStart(2, '0') +
    '.' +
    String(rem).padStart(3, '0')
  );
}

function convertSrtToVtt(srtRaw) {
  const blocks = srtRaw
    .replace(/\r\n/g, '\n')
    .replace(/\r/g, '\n')
    .trim()
    .split(/\n{2,}/);

  const cues = [];
  let prevEndMs = 0;

  for (const block of blocks) {
    const lines = block.split('\n').map((l) => l.trimEnd());
    const timingIdx = lines.findIndex((l) => l.includes('-->'));
    if (timingIdx === -1) continue;
    const timing = lines[timingIdx];
    const [rawStart, rawEnd] = timing.split('-->');
    if (!rawStart || !rawEnd) continue;
    let startMs = parseTimestampMs(rawStart);
    let endMs = parseTimestampMs(rawEnd.trim().split(/\s+/)[0]);
    if (startMs === null || endMs === null) continue;

    // Enforce monotonic non-overlapping WebVTT cues.
    if (startMs < prevEndMs) startMs = prevEndMs;
    if (endMs <= startMs) endMs = startMs + 50;
    prevEndMs = endMs;

    const text = lines
      .slice(timingIdx + 1)
      .join('\n')
      .trim();
    if (!text) continue;
    cues.push({ startMs, endMs, text });
  }

  const body = cues
    .map((cue, idx) => `${idx + 1}\n${formatVttTimestamp(cue.startMs)} --> ${formatVttTimestamp(cue.endMs)}\n${cue.text}`)
    .join('\n\n');

  return `WEBVTT\n\n${body}\n`;
}

function runCmd(cmd, args, label) {
  const res = spawnSync(cmd, args, { encoding: 'utf8' });
  if (res.status !== 0) {
    throw new Error(
      `${label} failed (exit ${res.status}):\n${res.stdout || ''}\n${res.stderr || ''}`.trim(),
    );
  }
  return res;
}

function probeDurationSec(filePath) {
  const res = spawnSync(
    'ffprobe',
    [
      '-v',
      'error',
      '-show_entries',
      'format=duration',
      '-of',
      'default=noprint_wrappers=1:nokey=1',
      filePath,
    ],
    { encoding: 'utf8' },
  );
  if (res.status !== 0) return 0;
  const parsed = Number((res.stdout || '').trim());
  return Number.isFinite(parsed) ? Number(parsed.toFixed(2)) : 0;
}

function isFresh(scriptMtimeMs, outPaths, vttPath) {
  const filesOk = outPaths.every((p) => {
    if (!fs.existsSync(p)) return false;
    const stat = fs.statSync(p);
    return stat.size > 0 && stat.mtimeMs >= scriptMtimeMs;
  });
  if (!filesOk) return false;
  const vttRaw = fs.readFileSync(vttPath, 'utf8');
  return vttRaw.startsWith('WEBVTT') && vttRaw.includes('-->');
}

function sleepSync(ms) {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}

function synthesizeEpisode(scriptPath, stem, force) {
  const opusPath = path.join(AUDIO_DIR, `${stem}.opus`);
  const mp3Path = path.join(AUDIO_DIR, `${stem}.mp3`);
  const vttPath = path.join(AUDIO_DIR, `${stem}.vtt`);

  const scriptRaw = fs.readFileSync(scriptPath, 'utf8');
  const scriptStat = fs.statSync(scriptPath);
  const parsed = parseScriptMarkdown(scriptRaw);
  const epMatch = stem.match(/^(ep-\d+)/);
  const episodeId = epMatch ? epMatch[1] : stem;

  const fresh = !force && isFresh(scriptStat.mtimeMs, [opusPath, mp3Path, vttPath], vttPath);
  if (!fresh) {
    const tmpTxt = path.join(TMP_DIR, `${stem}.txt`);
    const tmpMp3 = path.join(TMP_DIR, `${stem}.raw.mp3`);
    const tmpSrt = path.join(TMP_DIR, `${stem}.raw.srt`);

    fs.writeFileSync(tmpTxt, parsed.spokenText, 'utf8');

    // Retry with backoff on transient Microsoft TTS resets/rate limits.
    let lastErr = null;
    for (let attempt = 1; attempt <= 5; attempt += 1) {
      try {
        runCmd(
          'uvx',
          [
            'edge-tts',
            '--voice',
            VOICE,
            '--rate',
            RATE,
            '--file',
            tmpTxt,
            '--write-media',
            tmpMp3,
            '--write-subtitles',
            tmpSrt,
            '--no-progress',
          ],
          `edge-tts ${stem} (attempt ${attempt})`,
        );
        const srtCheck = fs.existsSync(tmpSrt) ? fs.readFileSync(tmpSrt, 'utf8') : '';
        if (!srtCheck.includes('-->')) {
          throw new Error(`edge-tts ${stem} returned empty subtitles`);
        }
        lastErr = null;
        break;
      } catch (err) {
        lastErr = err;
        if (attempt < 5) {
          sleepSync(attempt * 3000);
        }
      }
    }
    if (lastErr) throw lastErr;

    const srtRaw = fs.readFileSync(tmpSrt, 'utf8');
    const vttContent = convertSrtToVtt(srtRaw);
    if (!vttContent.includes('-->')) {
      throw new Error(`convertSrtToVtt produced zero cues for ${stem}`);
    }
    fs.writeFileSync(vttPath, vttContent, 'utf8');

    runCmd(
      'ffmpeg',
      [
        '-y',
        '-v',
        'error',
        '-i',
        tmpMp3,
        '-c:a',
        'libopus',
        '-b:a',
        '32k',
        '-ac',
        '1',
        '-vbr',
        'on',
        '-application',
        'voip',
        opusPath,
      ],
      `ffmpeg opus ${stem}`,
    );

    runCmd(
      'ffmpeg',
      [
        '-y',
        '-v',
        'error',
        '-i',
        tmpMp3,
        '-c:a',
        'libmp3lame',
        '-b:a',
        '48k',
        '-ac',
        '1',
        mp3Path,
      ],
      `ffmpeg mp3 ${stem}`,
    );
  }

  const opusBytes = fs.statSync(opusPath).size;
  const mp3Bytes = fs.statSync(mp3Path).size;
  const vttBytes = fs.statSync(vttPath).size;
  const durationSec = probeDurationSec(mp3Path);

  console.log(
    `${fresh ? 'SKIP' : 'GEN '} ${stem}: ${durationSec.toFixed(1)}s | ` +
      `opus=${(opusBytes / 1024).toFixed(1)}KB | mp3=${(mp3Bytes / 1024).toFixed(1)}KB | vtt=${(vttBytes / 1024).toFixed(1)}KB`,
  );

  return {
    episodeId,
    stem,
    title: parsed.title,
    voice: VOICE,
    rate: RATE,
    audioOpus: `${BASE_URL}/${stem}.opus`,
    audioMp3: `${BASE_URL}/${stem}.mp3`,
    captionsVtt: `${BASE_URL}/${stem}.vtt`,
    scriptSource: `portal/narration/${path.basename(scriptPath)}`,
    durationSec,
    opusBytes,
    mp3Bytes,
    vttBytes,
    wordCount: parsed.wordCount,
    sections: parsed.sections,
  };
}

function main() {
  const { force, episode } = parseArgs(process.argv.slice(2));
  fs.mkdirSync(AUDIO_DIR, { recursive: true });
  fs.mkdirSync(TMP_DIR, { recursive: true });

  try {
    const scripts = fs
      .readdirSync(NARRATION_DIR)
      .filter((f) => f.endsWith('.md') || f.endsWith('.txt'))
      .sort();

    if (scripts.length === 0) {
      throw new Error(`No narration scripts found in ${NARRATION_DIR}`);
    }

    const targets = episode
      ? scripts.filter((f) => f.replace(/\.(md|txt)$/, '') === episode || f === episode || f.startsWith(`${episode}-`))
      : scripts;

    if (targets.length === 0) {
      throw new Error(`No narration script matched --episode ${episode}`);
    }

    // Generate requested scripts and keep manifest complete across all existing bundles.
    for (let i = 0; i < targets.length; i += 1) {
      const file = targets[i];
      const stem = file.replace(/\.(md|txt)$/, '');
      synthesizeEpisode(path.join(NARRATION_DIR, file), stem, force);
      if (i < targets.length - 1) sleepSync(1500);
    }

    const entries = [];
    for (const file of scripts) {
      const stem = file.replace(/\.(md|txt)$/, '');
      const opusPath = path.join(AUDIO_DIR, `${stem}.opus`);
      const mp3Path = path.join(AUDIO_DIR, `${stem}.mp3`);
      const vttPath = path.join(AUDIO_DIR, `${stem}.vtt`);
      if (!fs.existsSync(opusPath) || !fs.existsSync(mp3Path) || !fs.existsSync(vttPath)) {
        continue;
      }
      const parsed = parseScriptMarkdown(fs.readFileSync(path.join(NARRATION_DIR, file), 'utf8'));
      const epMatch = stem.match(/^(ep-\d+)/);
      entries.push({
        episodeId: epMatch ? epMatch[1] : stem,
        stem,
        title: parsed.title,
        voice: VOICE,
        rate: RATE,
        audioOpus: `${BASE_URL}/${stem}.opus`,
        audioMp3: `${BASE_URL}/${stem}.mp3`,
        captionsVtt: `${BASE_URL}/${stem}.vtt`,
        scriptSource: `portal/narration/${file}`,
        durationSec: probeDurationSec(mp3Path),
        opusBytes: fs.statSync(opusPath).size,
        mp3Bytes: fs.statSync(mp3Path).size,
        vttBytes: fs.statSync(vttPath).size,
        wordCount: parsed.wordCount,
        sections: parsed.sections,
      });
    }

    const totalOpusBytes = entries.reduce((sum, e) => sum + e.opusBytes, 0);
    const totalMp3Bytes = entries.reduce((sum, e) => sum + e.mp3Bytes, 0);
    const totalVttBytes = entries.reduce((sum, e) => sum + e.vttBytes, 0);
    const totalBytes = totalOpusBytes + totalMp3Bytes + totalVttBytes;
    const totalDurationSec = Number(entries.reduce((sum, e) => sum + e.durationSec, 0).toFixed(2));

    const manifest = {
      schemaVersion: 1,
      generatedAt: new Date().toISOString(),
      voice: VOICE,
      rate: RATE,
      encoding: {
        opus: '32k mono libopus voip',
        mp3: '48k mono libmp3lame',
        captions: 'WebVTT (converted from edge-tts SRT, non-overlapping cues)',
      },
      budgetBytes: BUDGET_BYTES,
      totals: {
        episodes: entries.length,
        durationSec: totalDurationSec,
        opusBytes: totalOpusBytes,
        mp3Bytes: totalMp3Bytes,
        vttBytes: totalVttBytes,
        totalBytes,
      },
      episodes: entries,
    };

    const manifestPath = path.join(AUDIO_DIR, 'manifest.json');
    fs.writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`, 'utf8');

    console.log(
      `TOTAL: ${entries.length} episodes, ${totalDurationSec.toFixed(1)}s, ` +
        `opus=${(totalOpusBytes / 1024 / 1024).toFixed(2)}MB, ` +
        `mp3=${(totalMp3Bytes / 1024 / 1024).toFixed(2)}MB, ` +
        `vtt=${(totalVttBytes / 1024).toFixed(1)}KB, ` +
        `all=${(totalBytes / 1024 / 1024).toFixed(2)}MB / 25.00MB`,
    );

    if (totalBytes > BUDGET_BYTES) {
      throw new Error(`Audio budget exceeded: ${totalBytes} > ${BUDGET_BYTES}`);
    }
  } finally {
    fs.rmSync(TMP_DIR, { recursive: true, force: true });
  }
}

main();
