# cli

## Overview
The `pgaaf-surface-cli` workspace crate provides the dynamic CLI surface library for PGaAF: OAuth 2.1 credential/PKCE primitives, multi-profile config and causal-token persistence, discovery-driven `clap` subcommand augmentation, typed argument coercion, and JSON/table output formatting.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Token store abstractions, PKCE `S256`, `CliConfig`, `CausalTokenCache`, dynamic `clap` subcommand builder/extractor, argument coercion, and output renderer.
