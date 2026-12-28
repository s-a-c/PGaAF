---
type: spec
title: Portal UI, Editorial, Narration, and Token Design Decisions
description: Stage 2 design record locking the Explainer Episode arc, Infographic Sheet layout, narration pipeline, WCAG AAA tokens, portal dependencies, and .archify/ tracking.
tags: [documentation, architecture, astro, bun, accessibility, narration, themes]
timestamp: 2026-12-28
provenance: mixed
status: stable
related: [docs/0501, docs/0502, docs/0565, docs/0598]
---

# Portal UI, Editorial, Narration, and Token Design Decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Ten-Episode Two-Tier Explainer Series (q1)](#41-ten-episode-two-tier-explainer-series-q1)
  - [4.2. Neural Narration Engine and Caption Pipeline (q3)](#42-neural-narration-engine-and-caption-pipeline-q3)
  - [4.3. Catppuccin-Derived High-Contrast AAA Tokens (q4)](#43-catppuccin-derived-high-contrast-aaa-tokens-q4)
  - [4.4. Lean Curated Astro 7 and Starlight Dependencies (q5)](#44-lean-curated-astro-7-and-starlight-dependencies-q5)
  - [4.5. Track Curated v3 Packs in PGaAF/main/.archify/ (q6)](#45-track-curated-v3-packs-in-pgaafmainarchify-q6)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)

</details>

---

## 1. Summary

This specification records the six decisions locked in the Stage 2 `grill-with-ui` interview for Linear Initiative `I-3`. It extends [0565-documentation-initiative-orchestrator-design.md](0565-documentation-initiative-orchestrator-design.md) before Stage 3 creates the Linear initiative, projects, and Wayfinder map. It locks the 10-episode **Explainer Episode** curriculum, three-view **Infographic Sheet** layout, neural narration pipeline, exact `HC Dark` and `HC Light` WCAG AAA tokens, `portal/` dependencies, and `.archify/` tracking inside `PGaAF/main`. The session did not request a visual prototype.

## 2. Terms

- **Explainer Episode:** An interactive Astro Island walkthrough that pairs step controls, animated visuals, and a **Narration Bundle** for one core PGaAF v3 mechanism. _Avoid:_ `blog post`, `static slide deck`.
- **High-Contrast Token Pair:** Dedicated `HC Dark` and `HC Light` CSS custom-property palettes that meet WCAG AAA (`>= 7:1` text, `>= 8:1` borders) inside the **Theme Token Matrix**. _Avoid:_ `inverted theme`, `OS-only override`.
- **Infographic Sheet:** A high-contrast interactive reference visual paired with a static reduced-motion SVG fallback and a semantic HTML table under `/infographics/`. _Avoid:_ `PNG poster`, `table-only page`.

## 3. Why

Specification `0565` locked the overall `portal/` architecture, 20-diagram v3 remapping, **Theme Token Matrix** shape, **Dual-Mode Graph Viewer**, and Portal CI Lane. Five visual and editorial details remained open before Stage 3 could create accurate Linear projects and Unlazy gates. Stage 1 inventory also showed that `PGaAF/main/.archify/` did not exist inside the `main` worktree, which would break GitHub Actions builds.

## 4. Locked Decisions

### 4.1. Ten-Episode Two-Tier Explainer Series (q1)

**Decision:** **Combined `A + C` — Ten-episode two-tier curriculum (6 Core Arc episodes plus 4 Deep-Dive episodes).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: 6-episode Core Arc (selected with C)** | good | good | good | good |
| B: 5-episode exact prompt minimum | mixed | good | good | good |
| **C: 10-episode exhaustive series (selected with A)** | mixed | good | mixed | poor |

- **Core Arc (Episodes 1–6):**
  1. Axiom Core `A1`–`A8` and Rejection Gate
  2. Gather-Decide-Commit and Causal `(TLI, LSN)` Routing
  3. Null-Impossible Types and `Forma` 3VL Linting
  4. Two-Plane Reactivity and `pgaaf_policy_epoch` Eviction
  5. One Contract, Eight Surfaces (`discover_surface()` `3.3`)
  6. Core `A8` vs. Gate 5 Optional Seams (`sql/seams/` and isolated `PostGIS`)
- **Deep-Dive Arc (Episodes 7–10):**
  7. `Atelier` Self-Upgrade and Expand/Contract Migrations
  8. `B3ZL` Temporal DAG and Dual `PERIOD` Constraints
  9. Automated PITR Drills and `REPACK (CONCURRENTLY)`
  10. Crypto-Shredding Offboarding and Separated CI Lanes
- **Why `A + C` won (and weakest axes):** New readers can finish the 6-episode Core Arc first. Operators and contributors can then continue through the 4 Deep-Dive episodes. Its weakest axes are risk and cost from `C`. Authoring 10 scripts and clips increases maintenance and audio size. At ~2 minutes per episode (`~240 KB/min` Opus plus `~360 KB/min` MP3 fallback), 10 episodes estimate `~12 MB` total, which stays inside the `<= 25 MB` audio budget.
- **Why B lost:** Dropping the eight-surface and reactivity arcs leaves gaps in the core PGaAF v3 mental model.

### 4.2. Neural Narration Engine and Caption Pipeline (q3)

**Decision:** **Option A — Neural `uvx edge-tts` with `ffmpeg` 32 kbps mono Opus (48 kbps MP3 fallback) and exact WebVTT captions.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `uvx edge-tts` + `ffmpeg` Opus/MP3 + exact VTT** | good | good | mixed | good |
| B: Offline local neural (`uvx kokoro`/`piper`) + alignment | good | good | good | mixed |
| C: macOS `say` + `ffmpeg` + estimated VTT | poor | mixed | good | good |

- **Implementation contract:** `portal/scripts/generate-narration.mjs` invokes `uvx edge-tts` with a neutral English voice (such as `en-GB-RyanNeural` or `en-US-AndrewNeural`) at rate `+0%`. It emits synced `.vtt` subtitles via `--write-subtitles` and transcodes audio via `ffmpeg` to 32 kbps mono Opus with a 48 kbps MP3 fallback.
- **Why A won (and weakest axis):** Option A produces natural neural speech and deterministic VTT timestamps with zero local model downloads. Its weakest axis is risk. Regenerating clips requires network access to the Microsoft TTS endpoint. Because generated clips commit statically, CI and GitHub Pages stay fully offline.
- **Why B lost:** Local neural models require roughly `300 MB` of voice weights and an extra alignment pass for VTT timing.
- **Why C lost:** macOS `say` sounds synthetic, cannot run on Linux CI runners, and lacks native VTT cue timing.

### 4.3. Catppuccin-Derived High-Contrast AAA Tokens (q4)

**Decision:** **Option A — Catppuccin-derived pure AAA tokens for `HC Dark` and `HC Light`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Catppuccin-derived pure AAA tokens** | good | good | good | good |
| B: Strict monochrome black/white + single accent | mixed | mixed | good | good |
| C: OS `forced-colors: active` passthrough only | poor | poor | mixed | good |

- **`HC Dark` tokens:** `#000000` canvas, `#0c0c14` surface, `#ffffff` text (`21:1`), `#e6edf7` muted text (`17.8:1`), `#7cc4ff` primary (`11.6:1`), `#d8b4fe` secondary (`11.2:1`), `#5eead4` success (`13.8:1`), `#fde047` warning and focus (`16.3:1`), `#ff8080` danger (`8.2:1`), and `#a6adc8` border (`8.9:1`).
- **`HC Light` tokens:** `#ffffff` canvas, `#f4f6fa` surface, `#000000` text (`21:1`), `#222530` muted text (`15.2:1`), `#003d99` primary and focus (`10.2:1`), `#5b1996` secondary (`10.1:1`), `#005a46` success (`8.1:1`), `#6b3f00` warning (`8.7:1`), `#9b0014` danger (`8.6:1`), and `#3b4052` border (`10.1:1`).
- **Focus indicator:** Both modes apply a `3px` focus ring with `2px` offset.
- **Why A won:** Best on every axis. It costs nothing extra here. Every text pair clears `>= 7:1` AAA and every border or accent clears `>= 8:1` while keeping semantic diagram color cues legible alongside shape and label encoding.
- **Why B lost:** Dropping semantic layer hues makes multi-layer diagrams harder to scan.
- **Why C lost:** Removing the explicit portal toggle hides AAA contrast from readers who do not enable OS high-contrast mode.

### 4.4. Lean Curated Astro 7 and Starlight Dependencies (q5)

**Decision:** **Option A — Lean curated Astro 7 and Starlight dependency set pinned to `~/infra/docs-site`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Lean curated Astro 7 + Starlight set** | good | good | good | good |
| B: Full mirror of `~/infra/docs-site/package.json` | good | mixed | mixed | mixed |
| C: Bare Astro 7 + Starlight only | mixed | mixed | mixed | mixed |

- **Pinned runtime packages:** `astro@^7.4.13`, `@astrojs/starlight@^0.43.2`, `@catppuccin/starlight@^2.1.0`, `typescript@^7.0.2`, `starlight-links-validator@^0.27.1`, `starlight-sidebar-topics@^0.9.0`, `starlight-image-zoom@^0.16.3`, `starlight-llms-txt@^0.12.0`, and `motion`.
- **Pinned dev packages:** `@playwright/test` and `@axe-core/playwright`.
- **Lockfile:** Commit `portal/bun.lock`. Exclude unused blog, versions, docsearch, and video plugins.
- **Why A won:** Best on every axis. It costs nothing extra here. It reuses proven versions from `~/infra/docs-site` without carrying unused plugin overhead into CI.
- **Why B lost:** Carrying 20+ plugins increases upgrade churn and install time without serving PGaAF v3 routes.
- **Why C lost:** Removing core plugins forces manual maintenance of sidebar lenses, link validation, and image zoom.

### 4.5. Track Curated v3 Packs in PGaAF/main/.archify/ (q6)

**Decision:** **Option A — Track curated v3 packs directly inside `PGaAF/main/.archify/`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Track curated v3 packs in `PGaAF/main/.archify/`** | good | good | good | good |
| B: Local symlink to `../.archify` | poor | poor | poor | good |
| C: Store Archify outputs only in `portal/public/archify/` | mixed | mixed | mixed | good |

- **Migration plan (Wave 4):** Copy and refresh the latest verified Dec 24 packs (`architecture`, `code-analysis`, `erd`, `explainer`, and `story`) from bare-repo parent `PGaAF/.archify/` into `PGaAF/main/.archify/`. Author all Wave 3 Archify packs inside `PGaAF/main/.archify/`.
- **Why A won:** Best on every axis. It costs nothing extra here. It aligns with `.github/workflows/portal.yml` path filters (`.archify/**`) and makes GitHub Actions builds deterministic.
- **Why B lost:** `../.archify` does not exist on GitHub Actions runners, so the symlink breaks CI.
- **Why C lost:** Putting source outputs only inside `portal/public/` breaks the `0565` contract that treats `.archify/` as an upstream read-only input.

## 5. Routine Choices

- **Infographic Sheet layout (`q2` -> Combined `A + C`):** Ship three synchronized views on every sheet under `/infographics/`. Include interactive filterable cards, a printable static `.still.svg` fallback for `prefers-reduced-motion`, and a semantic sortable HTML reference table for screen readers. Apply this layout to Axiom Core `A1`–`A8`, the `P0001`–`P0016` Error Catalog, and the 5-role Dual-Path Session Trust and `FORCE RLS` matrix.

## 6. Verified Facts

- Stage 1 confirmed `PGaAF/main` is clean at `bea2683` (`main...origin/main [ahead 1]`).
- Stage 1 confirmed `PGaAF/main/.archify/` does not exist yet. Thirty historical packs exist in parent `PGaAF/.archify/`.
- Stage 1 confirmed `graphify-out/graph.json` is `6.9M` (`7,249,185` bytes) and `graphify-out/` totals `18M`.
- Stage 1 found local installs of `bun 1.5.0`, `node v26.13.0`, `ffmpeg`, macOS `say`, `uv`, and `python3`.
- Stage 1 confirmed Linear Initiative `I-2` is `Completed` on team `S-a-c`, and GitHub Pages on `s-a-c/PGaAF` returns HTTP `404`.
- `GLOSSARY-MAP.md` maps platform and portal governance terms to root `GLOSSARY.md`.

## 7. Risks

- **Audio budget pressure from 10 episodes (`q1`):** Extending the curriculum from 6 to 10 episodes roughly doubles audio output to `~12 MB` (`Opus` + `MP3` fallback). Mitigation: keep scripts tight in STE100 Strict mode and enforce the `<= 25 MB` gate in Portal CI Lane.
- **External TTS endpoint drift (`q3`):** `uvx edge-tts` depends on an external service during clip regeneration. Mitigation: commit rendered clips statically so CI and Pages remain offline, and keep offline neural TTS (`q3` Option B) documented as a fallback.
- **Repository size growth from `.archify/` packs (`q6`):** Tracking full historical packs inflates Git history. Mitigation: copy only the curated Dec 24 v3 packs and active Wave 3 diagrams into `PGaAF/main/.archify/`.

## 8. Deferred

- **Offline neural TTS (`q3` Option B):** Reopen only if `edge-tts` fails or becomes unavailable during Wave 5 narration generation.
- **External Release/CDN audio hosting:** Reopen only if total committed audio exceeds `25 MB`.

## 9. Open Threads

None. All six Stage 2 decisions resolved cleanly and unblock Stage 3 Linear Initiative `I-3` creation.
