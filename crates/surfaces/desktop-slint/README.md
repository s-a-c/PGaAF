# Desktop Slint Surface (`crates/surfaces/desktop-slint`)

## Overview
Native desktop GUI surface crate (`pgaaf-surface-desktop-slint`) built on Slint (`renderer-skia` / `renderer-software`) and Tokio. Consumes the PGaAF HTTP/SSE gateway wire contract over OAuth 2.1 Bearer authentication with zero direct PostgreSQL drivers, supporting both the structured `desk` work-item view and generic views/commands for any discovered schema.

## Interface
- `build.rs::main()`: compiles `ui/app.slint` at build time via `slint_build::compile_with_config` with debug info enabled (`with_debug_info(true)`).
- Package artifacts (`Cargo.toml`): library crate `pgaaf_surface_desktop_slint` and binary target `pgaaf-desktop` (`src/bin/pgaaf-desktop.rs`).
- Subdirectories:
  - [src](./src/README.md) — `DesktopClient`, `DesktopState`, work-item row parsing, Slint binding re-exports, and the `pgaaf-desktop` binary.
  - [ui](./ui/README.md) — Declarative Slint `LedgerDeskWindow`, `WorkItemView`, `GenericRowView`, and `ConflictDialogState` definitions (`app.slint`).

## Invariants
- `build.rs` enforces `#![forbid(unsafe_code)]` and panics the build if `ui/app.slint` fails to compile.
- `skia-safe` enables `textlayout` (default features disabled) in `Cargo.toml` to unify feature flags with `i-slint-renderer-skia` so prebuilt Skia binaries match on macOS arm64 and Linux x86_64.
- Mandatory `AboutSlint` attribution is compiled into `LedgerDeskWindow` and verified by headless `i-slint-backend-testing` unit tests.

## Side Effects
- `build.rs` invokes `slint-build` during Cargo compilation to generate Rust UI bindings in `OUT_DIR`.

## Verification
- Run: `cargo test -p pgaaf-surface-desktop-slint`
- GUI lane: `./scripts/local-ci.sh --lane gui-slint`
