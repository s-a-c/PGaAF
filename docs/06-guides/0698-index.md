---
type: index
title: Guides Semantic Index and Glossary
description: Alphabetical topic index and glossary for PGaAF v3 developer guides and tutorials.
tags: [documentation, guides, index, glossary, dx1]
timestamp: 2026-12-27
provenance: agent
status: stable
related: [docs/98, docs/0601, docs/0602, docs/0604, docs/0607, docs/0608]
---

# Guides Semantic Index and Glossary

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Topic Index](#1-topic-index)
- [2. Glossary](#2-glossary)

</details>

---

## 1. Topic Index

- **Atelier deployment** — [Deploy with dba-ops migrate apply-atelier](0602-build-your-first-consumer-app-in-atelier.md#6-deploy-with-dba-ops-migrate-apply-atelier)
- **Atelier revision registration** — [Register the Revision in Atelier](0602-build-your-first-consumer-app-in-atelier.md#5-register-the-revision-in-atelier)
- **Atelier task streaming** — [Stream Staged Atelier Build Tasks](0608-mcp-budgets-task-streaming-and-shell-completions.md#3-stream-staged-atelier-build-tasks)
- **`cargo-auditable` metadata** — [Inspect cargo-auditable Metadata and CycloneDX 1.5 SBOMs](0607-signed-releases-oci-and-sbom-verification.md#3-inspect-cargo-auditable-metadata-and-cyclonedx-15-sboms)
- **Compatibility checks** — [Evolve Safely with forma compat](0602-build-your-first-consumer-app-in-atelier.md#8-evolve-safely-with-forma-compat)
- **CycloneDX SBOMs** — [Inspect cargo-auditable Metadata and CycloneDX 1.5 SBOMs](0607-signed-releases-oci-and-sbom-verification.md#3-inspect-cargo-auditable-metadata-and-cyclonedx-15-sboms)
- **`dba-ops dev-bootstrap`** — [dba-ops dev-bootstrap Flags](0604-local-dev-bootstrap-and-cli-reference.md#5-dba-ops-dev-bootstrap-flags)
- **Distroless OCI images** — [Deploy Non-Root Distroless OCI Images](0607-signed-releases-oci-and-sbom-verification.md#4-deploy-non-root-distroless-oci-images)
- **Docker Compose vs Homebrew** — [Local PostgreSQL 19 Options](0604-local-dev-bootstrap-and-cli-reference.md#1-local-postgresql-19-options)
- **`forma new`** — [forma new Flags](0604-local-dev-bootstrap-and-cli-reference.md#3-forma-new-flags)
- **Keyless `cosign` verification** — [Verify Archives, Signatures, and Attestations](0607-signed-releases-oci-and-sbom-verification.md#2-verify-archives-signatures-and-attestations)
- **MCP core budget (`pgaaf.mcpBudget`)** — [Inspect Multi-App MCP Core Budgets](0608-mcp-budgets-task-streaming-and-shell-completions.md#2-inspect-multi-app-mcp-core-budgets)
- **`pgaaf completions`** — [pgaaf completions Flags](0604-local-dev-bootstrap-and-cli-reference.md#6-pgaaf-completions-flags)
- **`pgaaf_discover_tools`** — [Discover overflow operations with pgaaf_discover_tools](0608-mcp-budgets-task-streaming-and-shell-completions.md#22-discover-overflow-operations-with-pgaaf_discover_tools)
- **`pgaaf init`** — [pgaaf init Flags](0604-local-dev-bootstrap-and-cli-reference.md#4-pgaaf-init-flags)
- **`pgaaf mcp serve --stdio`** — [Stream tasks concurrently over pgaaf mcp serve --stdio](0608-mcp-budgets-task-streaming-and-shell-completions.md#32-stream-tasks-concurrently-over-pgaaf-mcp-serve---stdio)
- **Policy epoch revocation (`event: revoked`)** — [Cancel active tasks and handle policy revocation](0608-mcp-budgets-task-streaming-and-shell-completions.md#33-cancel-active-tasks-and-handle-policy-revocation)
- **Release dry-run lane** — [Run Local and CI Release Dry-Runs](0607-signed-releases-oci-and-sbom-verification.md#5-run-local-and-ci-release-dry-runs)
- **Shell completions (`bash`, `zsh`, `fish`, `powershell`, `elvish`)** — [Configure pgaaf Shell Completions](0608-mcp-budgets-task-streaming-and-shell-completions.md#4-configure-pgaaf-shell-completions)
- **Surface discovery** — [Discover Contracts Across Surfaces](0602-build-your-first-consumer-app-in-atelier.md#7-discover-contracts-across-surfaces)

## 2. Glossary

- **Auditable Release Binary** — Stripped release binary with embedded `.dep-v0` dependency JSON ([Inspect cargo-auditable Metadata and CycloneDX 1.5 SBOMs](0607-signed-releases-oci-and-sbom-verification.md#3-inspect-cargo-auditable-metadata-and-cyclonedx-15-sboms)).
- **Dev Bootstrap** — Idempotent local PostgreSQL 19 database, Core extension, and non-superuser role provisioning via `dba-ops dev-bootstrap` ([Local Dev Bootstrap and CLI Reference](0604-local-dev-bootstrap-and-cli-reference.md#2-non-superuser-roles-and-security-defaults)).
- **Dynamic MCP Core Budget** — Schema-fair `4,000`-token packing for `tools/list` with overflow discovery metadata under `_meta["pgaaf.mcpBudget"]` ([Inspect Multi-App MCP Core Budgets](0608-mcp-budgets-task-streaming-and-shell-completions.md#2-inspect-multi-app-mcp-core-budgets)).
- **Hybrid Shell Completions** — Static `clap_complete` scripts plus live `surface.json`-backed Tab completion via `pgaaf completions --dynamic` ([Configure pgaaf Shell Completions](0608-mcp-budgets-task-streaming-and-shell-completions.md#4-configure-pgaaf-shell-completions)).
- **MCP Task Stage Stream** — Staged `notifications/tasks/status` and `notifications/progress` stream over HTTP SSE and `pgaaf mcp serve --stdio` ([Stream Staged Atelier Build Tasks](0608-mcp-budgets-task-streaming-and-shell-completions.md#3-stream-staged-atelier-build-tasks)).
- **Minimal OCI Runtime Image** — Non-root (`UID 65532`), shell-free distroless image for `pgaaf-gateway` or `pgaaf-outbox-worker` ([Deploy Non-Root Distroless OCI Images](0607-signed-releases-oci-and-sbom-verification.md#4-deploy-non-root-distroless-oci-images)).
- **Starter App Template** — Self-verified `minimal` or `temporal` `Forma` blueprint emitted by `forma new` or `pgaaf init` ([Scaffold and Compile a Starter App](0602-build-your-first-consumer-app-in-atelier.md#4-scaffold-and-compile-a-starter-app)).
