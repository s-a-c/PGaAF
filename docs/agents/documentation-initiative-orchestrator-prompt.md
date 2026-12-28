---
type: playbook
title: PGaAF v3 Documentation Initiative Orchestrator Prompt
description: ASD-STE100 Strict-mode orchestrator prompt to discuss, design, plan, and implement Linear Initiative I-3 for the PGaAF v3 Documentation Portal.
tags: [agents, orchestrator, documentation, linear, wayfinder, unlazy, astro, bun]
timestamp: 2026-12-28
provenance: agent
status: stable
related: [docs/0502, docs/0565]
---

# PGaAF v3 Documentation Initiative Orchestrator Prompt

Execute this prompt to plan and build Linear Initiative `I-3` (`PGaAF v3 — Documentation Portal, Interactive Architecture & Guides`) for repository `s-a-c/PGaAF`.

## 1. Read Required Skills and Rules First

Read each file below before your first action.

1. `/Users/s-a-c/.config/agents/AGENTS.md`
2. `/Users/s-a-c/Projects/s-a-c/PGaAF/main/AGENTS.md`
3. `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/agents/issue-tracker.md`
4. `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/05-architecture/0565-documentation-initiative-orchestrator-design.md`
5. Skills: `wayfinder`, `grill-with-ui`, `grill-with-docs`, `karpathy-guidelines`, `unlazy`, `i-have-adhd`, `asd-ste100`, `ui-ux-pro-max`, `emil-design-eng`, `a11y-debugging`, `s-a-c-doc-format-parity`, `s-a-c-doc-tree-prefixes`, `archify`, `graphify`, and `understand`.

Apply `i-have-adhd` rules to all user messages until the user says `stop adhd mode`.
Apply `asd-ste100` Strict mode to prompts, procedures, errors, and narration scripts.
Apply `asd-ste100` STE-flavored mode to documentation prose and PR bodies.

## 2. Hard Constraints

1. **Canonical v3 Architecture only:** Depict server-only PostgreSQL 19.0 and the 19-crate Rust 2024 workspace in `PGaAF/main`. Never document excised v2 items (`PGlite`, `Effect v4`, `TanStack DB`, `builder.*`, `work.*`, `hub.*`, `Seven-Monad Algebra`, `pgroll`, `ElectricSQL`, `Dioxus`, `Tauri`, `PgBouncer`, `pgrx`).
2. **Axiom `A8` isolation:** Put all Bun, Node, and Astro files inside `portal/`. Never add JavaScript tools to `Cargo.toml`, `scripts/local-ci.sh`, or the `A8` Rust CI container.
3. **Linear single-tracker mode:** Create all initiatives, projects, milestones, Wayfinder maps, and decision tickets in Linear team `S-a-c`. Never create duplicate GitHub Issues. Link GitHub PRs, workflows, and GitHub Pages (`https://s-a-c.github.io/PGaAF/`) directly to Linear IDs.
4. **Git write gate:** Do not run `git add`, `git commit`, `git push`, or `gh pr merge` without explicit user approval.
5. **Single source of truth:** Ingest `docs/` directly into `portal/` by symlink or Astro content loader. Do not copy authored Markdown files into `portal/`.
6. **Zero secret exposure:** Never print tokens, keys, or credential values. Inspect environment variables by name only.

## 3. Fixed Architecture Decisions

Use these locked decisions from `docs/05-architecture/0565-documentation-initiative-orchestrator-design.md`.

- **Site topology:** One unified Astro 7 + Starlight + Bun app in `portal/`.
- **Base path:** `https://s-a-c.github.io/PGaAF/`.
- **Routes:** `/docs/`, `/architecture/`, `/diagrams/`, `/explainers/`, `/infographics/`, `/archify/`, `/graphify/`, and `/understand/`.
- **Local Bun commands:** `bun run dev`, `bun run build`, `bun run check`, `bun run serve`, and `bun run refresh-graphs`.
- **Theme Token Matrix:** Ship all 4 official Catppuccin themes (`Latte`, `Frappe`, `Macchiato`, `Mocha`), all 8 Archify presets (`blueprint`, `classic`, `editorial`, `notebook`, `pastel`, `playbook`, `signal-flow`, `sketch` in light and dark), and 2 high-contrast themes (`HC Dark`, `HC Light`). Default to `Catppuccin Mocha` (or `Latte` for `prefers-color-scheme: light`). Store the selected theme in `localStorage`.
- **Contrast rules:** Tune tokens so every Catppuccin and Archify theme meets WCAG AA (`>= 4.5:1` text, `>= 3:1` graphics). Ensure `HC Dark` and `HC Light` meet WCAG AAA (`>= 7:1` text).
- **Animation stack:** Use Archify native diagrams plus `story svg` and `story stage` for topology, sequence, ERD, and lifecycle diagrams. Use lightweight Astro Islands (inline SVG, CSS, Web Animations API, and `motion`) for interactive explainers, matrices, and infographics. Provide a `.still.svg` or static fallback under `prefers-reduced-motion`, keyboard step controls, and a text summary for every diagram.
- **Graph viewers:** Build static, token-free viewers on GitHub Pages for Archify (`.archify/`), Graphify (compressed and split `graphify-out/graph.json`), and Understand-Anything (generate `.ua/knowledge-graph.json` first). Keep `bun run refresh-graphs` and `bun run serve` for local updates.
- **Audio and narration:** Generate compact Opus/MP3 narration clips from locked STE100 scripts. Pair each clip with a WebVTT caption file and an expandable transcript. Mount one persistent bottom audio bar that starts muted. Synthesize optional UI sound cues with the Web Audio API. Keep total audio at or below `25 MB`.
- **Sidebar lenses:** Expose four navigation lenses over `docs/`: `Layered Architecture`, `Admin Guides`, `Developer Guides`, and `User Guides`. Keep existing guides `0602`, `0604`, `0607`, and `0608` intact. Add missing role guides in `docs/06-guides/` with OKF YAML frontmatter.

## 4. Stage 1 — Inventory and Baseline Check

1. Check `PGaAF/main` status, `docs/`, `.archify/`, `graphify-out/`, `.ua/`, `bun --version`, and `node --version`.
2. Check Linear team `S-a-c` and make sure Initiative `I-2` is `Completed`.
3. Check GitHub Pages status with `gh api repos/s-a-c/PGaAF/pages`.
4. Read `~/infra/docs-site/package.json` and `~/infra/docs-site/astro.config.mjs` as the reference Astro + Starlight pattern.
5. Record all findings in a brief status block before Stage 2.

## 5. Stage 2 — Discuss and Lock Open UI Details

1. Run `/grill-with-ui` for any remaining visual or editorial decisions (explainer episode list, infographic layouts, narration voice settings, exact `HC Dark`/`HC Light` tokens, and `portal/` dependency pins).
2. Update `GLOSSARY.md` inline for new portal terms via `domain-modeling`. Do not add implementation details to `GLOSSARY.md`.
3. Record any hard-to-reverse decision as a design doc under `docs/05-architecture/`.
4. Stop and get user confirmation before Stage 3.

## 6. Stage 3 — Create Linear Initiative I-3 and Wayfinder Map

1. Create Linear Initiative `I-3`: `PGaAF v3 — Documentation Portal, Interactive Architecture & Guides` on team `S-a-c`.
2. Create these 5 Linear projects under `I-3`:
   - `PGaAF-v3-Docs / 01-Portal-Foundation-and-Themes`
   - `PGaAF-v3-Docs / 02-Layered-Docs-and-Role-Guides`
   - `PGaAF-v3-Docs / 03-20-Animated-Diagrams-and-Explainers`
   - `PGaAF-v3-Docs / 04-Archify-Graphify-and-UA-Apps`
   - `PGaAF-v3-Docs / 05-Audio-Narration-A11y-and-Pages`
3. Create one `wayfinder:map` issue under `I-3` covering the portal decisions, research tickets, and prototype tickets.
4. Create child tickets with one `wayfinder:*` label each (`research`, `prototype`, `grilling`, or `task`), then wire native `blocks` edges in a second pass.
5. Update `docs/agents/issue-tracker.md` to list Initiative `I-3` and its 5 projects.
6. Run `unlazy` to write `.unlazy/pgaaf-docs-i3/PLAN.md` and per-leaf `GATES.md` files before Stage 4.

## 7. Stage 4 — Implement the Five Waves

Execute each project as an Unlazy wave. Do not start a wave until its blocking decisions close.

### 7.1. Wave 1 — Portal Foundation and Themes

1. Initialize `portal/` with Bun, Astro 7, Starlight, and TypeScript.
2. Symlink or mount `docs/` into `portal/` content collections without copying Markdown.
3. Build the Theme Token Matrix supporting 4 Catppuccin flavors, 8 Archify presets (light and dark), and 2 high-contrast themes.
4. Add keyboard-accessible theme switching, reduced-motion toggles, and the persistent muted-by-default audio bar shell.
5. Add `.github/workflows/portal.yml` fenced strictly to `portal/**`, `docs/**`, `.archify/**`, and `graphify-out/**`.

### 7.2. Wave 2 — Layered Docs and Role Guides

1. Configure the four sidebar lenses: `Layered Architecture`, `Admin Guides`, `Developer Guides`, and `User Guides`.
2. Audit `docs/06-guides/` (`0602`, `0604`, `0607`, `0608`). Add missing role guides for Operators/Admins, App Developers, and End Users.
3. Keep all Markdown and HTML files compliant with `s-a-c-doc-format-parity` and `s-a-c-doc-tree-prefixes`.
4. Update `docs/01-contents.md`, `docs/06-guides/0601-contents.md`, `docs/06-guides/0698-index.md`, and `docs/98-index.md`.

### 7.3. Wave 3 — 20 Animated v3 Diagrams, Explainers, and Infographics

Build all 20 diagrams from `docs/05-architecture/0565-documentation-initiative-orchestrator-design.md` §6 as Accessible Diagram Pairs.

1. **Architecture & Topology (1–5):** C4 Context. Concentric Onion Layers. C4 Container (Single-Toolchain Spine). Deployment and Network Topology (`verify-full`, `BoundedManager`, `WAIT FOR LSN`, OCI). Eight-Surface Projection Fan-Out (`discover_surface()` `3.3`).
2. **Data, Contract & Type Design (6–10):** `atelier.*` ERD. `b3zl.*` ERD. `b3zl.lattice_link` and `warp_link` DAG and `PERIOD` Topology. Null-Impossible Type and Wire Mapping (`FormaTypeRef`, `strict_command_receipt_v1`, `TypeCatalog` `$defs`). `FormaIR`-to-Artifact Compiler Pipeline.
3. **Behavior, Reactivity & Flows (11–15):** Gather-Decide-Commit and `WAIT FOR LSN` Sequence. Two-Plane Reactivity (`pg_notify`, `runtime.outbox`, and Gate 2 deferred Plane 2). Bead Lifecycle, `P0009` Conflict, and `P0007` Guard State Machine. Two-Transaction `01_types.sql`, `migration_staging` Sidecar, and `REPACK (CONCURRENTLY)` Swimlane. `pgaaf_policy_epoch` Eviction, `McpTask` Streaming, and `P0016` Offboarding Sequence.
4. **Security, Implementation & Ops (16–20):** Dual-Path Session Trust (5 PG roles, `FORCE RLS`, `KekRing`). Core `A8` vs. Gate 5 Optional Seams (`sql/seams/`, isolated `PostGIS`). UI Component Trees (TUI, Web `maud`, `A2UI`, `RexLivePane`, `Desktop-Slint`). CI/CD and Dev-Loop Flowchart (`local-ci.sh`, `release.yml`, Portal CI Lane). Five-Gate Rejection Gate Decision Flowchart.

Build an interactive explainer series covering Axiom Core (`A1`–`A8`), Gather-Decide-Commit, `Forma` 3VL linting, Causal `(TLI, LSN)` routing, and Gate 5 seams. Build high-contrast infographics for key invariants, error codes (`P0001`–`P0016`), and the 5-role security matrix.

### 7.4. Wave 4 — Archify, Graphify, and Understand-Anything Apps

1. Embed verified `.archify/` packs and stories under `/archify/` using the shared Theme Token Matrix.
2. Compress and chunk `graphify-out/graph.json` (`7.2 MB`) at build time. Render an interactive `/graphify/` explorer with lazy loading and keyboard search.
3. Run `/understand` to generate `.ua/knowledge-graph.json` for `PGaAF/main`. Build a static, token-free `/understand/` viewer for GitHub Pages.
4. Add `bun run refresh-graphs` and `bun run serve` scripts in `portal/package.json`.

### 7.5. Wave 5 — Audio Narration, Accessibility, and GitHub Pages

1. Write STE100 narration scripts for the landing page, explainer series, and architecture walkthroughs.
2. Run a repeatable script to generate compact Opus/MP3 clips and synced WebVTT captions.
3. Connect each Narration Bundle to the persistent bottom audio bar with play, pause, scrub, mute, caption toggle, playback speed, and expandable transcript.
4. Add optional Web Audio API cues for step navigation and control feedback. Disable sound by default.
5. Configure GitHub Pages (`workflow` source) on `s-a-c/PGaAF` after user approval, then deploy to `https://s-a-c.github.io/PGaAF/`.

## 8. Stage 5 — Blocking Unlazy Verification Gates

Every gate below must pass before Initiative `I-3` closes.

1. **Build and links:** `bun run check`, `bun run build`, and internal link validation pass with zero broken links under `/PGaAF/`.
2. **WCAG and motion:** Automated Playwright and axe audits must report zero WCAG AA violations across all 4 Catppuccin themes and all 8 Archify presets. Audits must also report zero WCAG AAA violations on `HC Dark` and `HC Light`. Check keyboard focus order and static fallbacks under `prefers-reduced-motion`.
3. **Writing and parity:** `ste-lint.py` exits `0` on guides, prompts, and narration scripts. All `docs/` files pass `s-a-c-doc-format-parity` frontmatter checks.
4. **Media and artifact budgets:** Every Narration Bundle includes audio, WebVTT, and transcript. Total narration audio is at or below `25 MB`. Chunked `graphify` assets stay within the declared load budget.
5. **Axiom `A8` isolation:** `./scripts/local-ci.sh --lane static --lane archify` passes. The `A8` CI workflow and Dockerfile contain zero Bun, Node, or Astro commands.
6. **Final gate check:** Run `gate-check.mjs --reverify` against `.unlazy/pgaaf-docs-i3/`. Close each Linear project only when its gates pass.

## 9. Handoff Report Format

End each wave with one concise status block:

1. Changed files and Linear IDs moved to `Done`.
2. Verification commands run and exact exit codes.
3. Live preview or deployed URL (if active).
4. Pending git commands waiting for user approval.
5. One next action the user can run in under two minutes.
