---
type: index
title: Guides Semantic Index and Glossary
description: Alphabetical topic index and glossary for PGaAF v3 Operator/Admin, Developer, and End User guides.
tags: [documentation, guides, index, glossary, dx1, admin, developer, users]
timestamp: 2026-12-28
provenance: agent
status: stable
related: [docs/98, docs/0601, docs/0602, docs/0604, docs/0607, docs/0608, docs/0611, docs/0613, docs/0614]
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
- **Causal reads (`X-Pg-After-Token`)** — [Causal Reads and Conflict Recovery](0614-end-user-surfaces-authentication-and-workflows-guide.md#5-causal-reads-and-conflict-recovery)
- **Compatibility checks** — [Evolve Safely with forma compat](0602-build-your-first-consumer-app-in-atelier.md#8-evolve-safely-with-forma-compat)
- **CycloneDX SBOMs** — [Inspect cargo-auditable Metadata and CycloneDX 1.5 SBOMs](0607-signed-releases-oci-and-sbom-verification.md#3-inspect-cargo-auditable-metadata-and-cyclonedx-15-sboms)
- **`dba-ops dev-bootstrap`** — [dba-ops dev-bootstrap Flags](0604-local-dev-bootstrap-and-cli-reference.md#5-dba-ops-dev-bootstrap-flags)
- **`dba-ops inspect` telemetry** — [Direct Operator Telemetry and Integrity Checks](0611-operator-admin-production-operations-and-security-runbook.md#3-direct-operator-telemetry-and-integrity-checks)
- **Distroless OCI images** — [Deploy Non-Root Distroless OCI Images](0607-signed-releases-oci-and-sbom-verification.md#4-deploy-non-root-distroless-oci-images)
- **Docker Compose vs Homebrew** — [Local PostgreSQL 19 Options](0604-local-dev-bootstrap-and-cli-reference.md#1-local-postgresql-19-options)
- **`DomainModule` and Gather-Decide-Commit** — [Gather-Decide-Commit and DomainModule Implementation](0613-developer-domain-modules-forma-types-and-local-ci.md#3-gather-decide-commit-and-domainmodule-implementation)
- **Eight surfaces overview** — [Overview: One Contract, Eight Surfaces](0614-end-user-surfaces-authentication-and-workflows-guide.md#1-overview-one-contract-eight-surfaces)
- **Five-role trust model** — [Five-Role Trust Model and Connection Topology](0611-operator-admin-production-operations-and-security-runbook.md#2-five-role-trust-model-and-connection-topology)
- **`forma new`** — [forma new Flags](0604-local-dev-bootstrap-and-cli-reference.md#3-forma-new-flags)
- **`FormaIR` null-impossible types** — [Null-Impossible Types and FormaIR Authoring](0613-developer-domain-modules-forma-types-and-local-ci.md#2-null-impossible-types-and-formair-authoring)
- **KEK rotation and crypto-shredding** — [Online KEK Rotation, Policy Revocation, and Tenant Offboarding](0611-operator-admin-production-operations-and-security-runbook.md#6-online-kek-rotation-policy-revocation-and-tenant-offboarding)
- **Keyless `cosign` verification** — [Verify Archives, Signatures, and Attestations](0607-signed-releases-oci-and-sbom-verification.md#2-verify-archives-signatures-and-attestations)
- **Local CI lanes and guardrails** — [Local CI Lanes and Structural Guardrails](0613-developer-domain-modules-forma-types-and-local-ci.md#5-local-ci-lanes-and-structural-guardrails)
- **MCP core budget (`pgaaf.mcpBudget`)** — [Inspect Multi-App MCP Core Budgets](0608-mcp-budgets-task-streaming-and-shell-completions.md#2-inspect-multi-app-mcp-core-budgets)
- **OAuth 2.1 login and profiles** — [Sign In and Manage Profiles](0614-end-user-surfaces-authentication-and-workflows-guide.md#2-sign-in-and-manage-profiles)
- **Optional Gate 5 seams** — [Optional Gate 5 Adapter Seams](0611-operator-admin-production-operations-and-security-runbook.md#7-optional-gate-5-adapter-seams)
- **Partition rollover and `REPACK`** — [Partition Rollover, Idempotency Maintenance, and Online REPACK](0611-operator-admin-production-operations-and-security-runbook.md#4-partition-rollover-idempotency-maintenance-and-online-repack)
- **`pgaaf completions`** — [pgaaf completions Flags](0604-local-dev-bootstrap-and-cli-reference.md#6-pgaaf-completions-flags)
- **`pgaaf_discover_tools`** — [Discover overflow operations with pgaaf_discover_tools](0608-mcp-budgets-task-streaming-and-shell-completions.md#22-discover-overflow-operations-with-pgaaf_discover_tools)
- **`pgaaf init`** — [pgaaf init Flags](0604-local-dev-bootstrap-and-cli-reference.md#4-pgaaf-init-flags)
- **`pgaaf mcp serve --stdio`** — [Stream tasks concurrently over pgaaf mcp serve --stdio](0608-mcp-budgets-task-streaming-and-shell-completions.md#32-stream-tasks-concurrently-over-pgaaf-mcp-serve---stdio)
- **PITR drills and failover** — [Automated PITR Drills and Failover Checks](0611-operator-admin-production-operations-and-security-runbook.md#5-automated-pitr-drills-and-failover-checks)
- **Policy epoch revocation (`event: revoked`)** — [Cancel active tasks and handle policy revocation](0608-mcp-budgets-task-streaming-and-shell-completions.md#33-cancel-active-tasks-and-handle-policy-revocation)
- **Production error triage (`P0004`–`P0016`)** — [Production Error Triage Reference](0611-operator-admin-production-operations-and-security-runbook.md#8-production-error-triage-reference)
- **Release dry-run lane** — [Run Local and CI Release Dry-Runs](0607-signed-releases-oci-and-sbom-verification.md#5-run-local-and-ci-release-dry-runs)
- **Shell completions (`bash`, `zsh`, `fish`, `powershell`, `elvish`)** — [Configure pgaaf Shell Completions](0608-mcp-budgets-task-streaming-and-shell-completions.md#4-configure-pgaaf-shell-completions)
- **Surface discovery** — [Discover Contracts Across Surfaces](0602-build-your-first-consumer-app-in-atelier.md#7-discover-contracts-across-surfaces)
- **Two-transaction upgrades** — [Two-Transaction Upgrades and Sidecar Migrations](0613-developer-domain-modules-forma-types-and-local-ci.md#4-two-transaction-upgrades-and-sidecar-migrations)
- **Workspace DAG (19 crates)** — [Overview and Cargo Workspace DAG](0613-developer-domain-modules-forma-types-and-local-ci.md#1-overview-and-cargo-workspace-dag)

## 2. Glossary

- **Auditable Release Binary** — Stripped release binary with embedded `.dep-v0` dependency JSON ([Inspect cargo-auditable Metadata and CycloneDX 1.5 SBOMs](0607-signed-releases-oci-and-sbom-verification.md#3-inspect-cargo-auditable-metadata-and-cyclonedx-15-sboms)).
- **Causal Token** — `<timeline_id>:<HEX>/<HEX>` watermark passed in `X-Pg-After-Token` for Read-Your-Writes ([Causal Reads and Conflict Recovery](0614-end-user-surfaces-authentication-and-workflows-guide.md#5-causal-reads-and-conflict-recovery)).
- **Dev Bootstrap** — Idempotent local PostgreSQL 19 database, Core extension, and non-superuser role provisioning via `dba-ops dev-bootstrap` ([Local Dev Bootstrap and CLI Reference](0604-local-dev-bootstrap-and-cli-reference.md#2-non-superuser-roles-and-security-defaults)).
- **Dynamic MCP Core Budget** — Schema-fair `4,000`-token packing for `tools/list` with overflow discovery metadata under `_meta["pgaaf.mcpBudget"]` ([Inspect Multi-App MCP Core Budgets](0608-mcp-budgets-task-streaming-and-shell-completions.md#2-inspect-multi-app-mcp-core-budgets)).
- **Hybrid Shell Completions** — Static `clap_complete` scripts plus live `surface.json`-backed Tab completion via `pgaaf completions --dynamic` ([Configure pgaaf Shell Completions](0608-mcp-budgets-task-streaming-and-shell-completions.md#4-configure-pgaaf-shell-completions)).
- **MCP Task Stage Stream** — Staged `notifications/tasks/status` and `notifications/progress` stream over HTTP SSE and `pgaaf mcp serve --stdio` ([Stream Staged Atelier Build Tasks](0608-mcp-budgets-task-streaming-and-shell-completions.md#3-stream-staged-atelier-build-tasks)).
- **Minimal OCI Runtime Image** — Non-root (`UID 65532`), shell-free distroless image for `pgaaf-gateway` or `pgaaf-outbox-worker` ([Deploy Non-Root Distroless OCI Images](0607-signed-releases-oci-and-sbom-verification.md#4-deploy-non-root-distroless-oci-images)).
- **OffboardingCertificate** — Recorded proof in `runtime.tenant_offboarding_receipt` emitted when `dba-ops tenant offboard` shreds tenant keys ([Offboard a tenant with crypto-shredding](0611-operator-admin-production-operations-and-security-runbook.md#63-offboard-a-tenant-with-crypto-shredding)).
- **Starter App Template** — Self-verified `minimal` or `temporal` `Forma` blueprint emitted by `forma new` or `pgaaf init` ([Scaffold and Compile a Starter App](0602-build-your-first-consumer-app-in-atelier.md#4-scaffold-and-compile-a-starter-app)).
- **Two-Transaction Upgrade** — Separate enum-only `01_types.sql` commit followed by DDL and `schema_type_epoch` bump ([Two-Transaction Upgrades and Sidecar Migrations](0613-developer-domain-modules-forma-types-and-local-ci.md#4-two-transaction-upgrades-and-sidecar-migrations)).
