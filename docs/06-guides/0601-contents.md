---
type: contents
title: Guides Documentation Contents
description: Structural contents page and reading order for PGaAF v3 Operator/Admin, Developer, and End User guides.
tags: [documentation, guides, tutorials, contents, dx1, admin, developer, users]
timestamp: 2026-12-28
provenance: agent
status: stable
related: [docs/01, docs/0561, docs/0562, docs/0564, docs/0602, docs/0604, docs/0607, docs/0608, docs/0611, docs/0613, docs/0614, docs/0698]
---

# Guides Documentation Contents

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Purpose and Parent Navigation](#1-purpose-and-parent-navigation)
- [2. Direct Children in Reading Order](#2-direct-children-in-reading-order)

</details>

---

## 1. Purpose and Parent Navigation

This folder stores task-oriented playbooks, runbooks, tutorials, and CLI references across three role tracks: Operator/Admin, App Developer, and End User.

Parent folder: [PGaAF Documentation Contents](../01-contents.md).

## 2. Direct Children in Reading Order

1. [Build Your First Consumer App in Atelier](0602-build-your-first-consumer-app-in-atelier.md) (`Developer`) — Tutorial covering local PostgreSQL 19 bootstrap, app scaffolding, `Atelier` registration, live deployment, surface discovery, and compatibility checks.
2. [Local Dev Bootstrap and CLI Reference](0604-local-dev-bootstrap-and-cli-reference.md) (`Developer`) — Side-by-side Homebrew `postgresql@19` and Docker Compose setup plus flag references for `forma new`, `pgaaf init`, and `dba-ops dev-bootstrap`.
3. [Signed Releases, OCI Images, and SBOM Verification](0607-signed-releases-oci-and-sbom-verification.md) (`Admin`) — Operator guide for checking release archives, keyless Sigstore `cosign` bundles, SLSA v1 attestations, CycloneDX 1.5 SBOMs, and distroless OCI images.
4. [Multi-App MCP Budgets, Task Streaming, and Shell Completions](0608-mcp-budgets-task-streaming-and-shell-completions.md) (`Developer`) — Playbook for inspecting `4,000`-token MCP budgets, streaming staged `Atelier` tasks over SSE and stdio, handling `policy_epoch` revocation, and configuring `pgaaf` completions for five shells.
5. [Operator and Admin Production Operations and Security Runbook](0611-operator-admin-production-operations-and-security-runbook.md) (`Admin`) — Production runbook covering the five-role trust model, `dba-ops` telemetry, partition rollover, online `REPACK`, PITR drills, KEK rotation, crypto-shredding offboarding, optional seams, and error triage.
6. [Developer Guide to Domain Modules, Forma Types, and Local CI](0613-developer-domain-modules-forma-types-and-local-ci.md) (`Developer`) — Engineering guide covering the 19-crate workspace DAG, null-impossible `FormaIR` types, Gather-Decide-Commit `DomainModule` rules, two-transaction upgrades, and local CI lanes.
7. [End User Guide to Surfaces, Authentication, and Daily Workflows](0614-end-user-surfaces-authentication-and-workflows-guide.md) (`User`) — User guide covering OAuth 2.1 sign-in, all eight surfaces, app switching, daily `Atelier`/`B3ZL`/`Rex` workflows, causal reads, and conflict recovery.
8. [Guides Semantic Index and Glossary](0698-index.md) — Alphabetical topic index and glossary for all role guides.
