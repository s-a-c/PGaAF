# Web Surface (`crates/surfaces/web`)

## Overview
Library crate (`pgaaf-surface-web`) providing the Axum + Maud server-driven hypermedia web surface mounted under `/web/*`, including Bearer/cookie auth with same-origin CSRF checks, generic and LedgerDesk HTML views, Atelier TOML preview, and 50 ms coalesced SSE fragment streaming.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) — Core Rust modules (`auth`, `router`, `views`) and surface identity helpers.
