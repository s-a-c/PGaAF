# `pgaaf-bin-cli` (`crates/bin/cli`)

## Overview
Crate root for `pgaaf-bin-cli`, the zero-driver v3 CLI binary packaging `pgaaf-surface-cli`, `pgaaf-surface-tui`, `pgaaf-surface-rex`, OAuth 2.1 login flows, OS keyring token storage, and stdio MCP proxying.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - CLI entrypoint (`main.rs`), dynamic/static contract invocation (`contract.rs`), and OAuth 2.1 + OS keyring flows (`oauth.rs`).
