---
type: reference
title: PGaAF Issue Tracker Profile
description: Declares Linear as the sole project management and Wayfinder tracker profile for the PGaAF repository.
tags: [agents, linear, wayfinder, governance]
timestamp: 2026-12-13
provenance: agent
status: stable
related: [docs/0317]
---

# PGaAF Issue Tracker Profile

## 1. Declared Profile

- **Tracker profile:** `linear` (single-tracker mode, explicitly opting out of GitHub twin issues).
- **Team:** `S-a-c` (key `S`).
- **Initiative:** [PGaAF v3 — Axiomatically Strict Rust + PostgreSQL 19](https://linear.app/s-a-c/initiative/pgaaf-v3-axiomatically-strict-rust-postgresql-19-269e1b2f0a8f) (`I-2`).

## 2. Projects and Wayfinder Map

1. [PGaAF-v3 / 01-Axiom-Core-and-Kernel](https://linear.app/s-a-c/project/pgaaf-v3-01-axiom-core-and-kernel-e64a5d0ce083) (`P-S-11`) — hosts the canonical [Wayfinder Map: PGaAF v3 Axiom Core, Wave 1 Contracts, and Surface Frontiers](https://linear.app/s-a-c/issue/S-998/wayfinder-map-pgaaf-v3-axiom-core-wave-1-contracts-and-surface) (`S-998`).
2. [PGaAF-v3 / 02-Forma-Compiler-and-Catalog](https://linear.app/s-a-c/project/pgaaf-v3-02-forma-compiler-and-catalog-f552cd71fd06) (`P-S-12`).
3. [PGaAF-v3 / 03-Surfaces-and-Reference-Apps](https://linear.app/s-a-c/project/pgaaf-v3-03-surfaces-and-reference-apps-15813c33c80d) (`P-S-13`).

## 3. Working Rules

1. File all PGaAF v3 initiatives, projects, milestones, Wayfinder maps, and decision tickets in Linear under Initiative `I-2`.
2. Keep `wayfinder:*` labels as the sole labels on `S-998` and its child decision tickets.
3. Move a ticket to `In Progress` before work starts, post a one-sentence decision comment on resolution, and close it.
4. Keep `git add`, `git commit`, and `git push` gated on explicit operator authorization.
