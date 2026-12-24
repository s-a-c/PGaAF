# `pgaaf-bin-cli` (`crates/bin/cli`)

## Overview
Crate root for `pgaaf-bin-cli`, the zero-driver Composition Binary packaging `pgaaf-surface-cli`, `pgaaf-surface-tui`, `pgaaf-surface-rex`, OAuth 2.1 login flows, OS keyring storage, MCP stdio proxying, and RexLivePane streaming [`Cargo.toml`].

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - CLI entrypoint (`main.rs`), contract invocation (`contract.rs`), OAuth 2.1 flows (`oauth.rs`), and RexLivePane streaming (`rex_live.rs`).
