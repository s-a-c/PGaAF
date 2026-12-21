# mcp

## Overview
The `pgaaf-surface-mcp` workspace crate implements the MCP (`2026-07-28`) JSON-RPC 2.0 server surface for PGaAF, providing session lifecycle and policy-epoch eviction, token-budgeted tool discovery, `pgaaf://` resource reads, causal-token propagation, and asynchronous MCP Task execution.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - `McpServer` JSON-RPC dispatcher, session/task state machines, tool schema projection, and caller-scoped task/eviction broadcast types.
