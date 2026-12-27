---
type: contents
title: Guides Documentation Contents
description: Structural contents page and reading order for PGaAF v3 developer guides and tutorials.
tags: [documentation, guides, tutorials, contents, dx1]
timestamp: 2026-12-27
provenance: agent
status: stable
related: [docs/01, docs/0561, docs/0562, docs/0564, docs/0602, docs/0604, docs/0607, docs/0608, docs/0698]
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

This folder stores task-oriented playbooks, tutorials, and CLI references for PGaAF v3 developers.

Parent folder: [PGaAF Documentation Contents](../01-contents.md).

## 2. Direct Children in Reading Order

1. [Build Your First Consumer App in Atelier](0602-build-your-first-consumer-app-in-atelier.md) — Tutorial covering local PostgreSQL 19 bootstrap, app scaffolding, `Atelier` registration, live deployment, surface discovery, and compatibility checks.
2. [Local Dev Bootstrap and CLI Reference](0604-local-dev-bootstrap-and-cli-reference.md) — Side-by-side Homebrew `postgresql@19` and Docker Compose setup plus flag references for `forma new`, `pgaaf init`, and `dba-ops dev-bootstrap`.
3. [Signed Releases, OCI Images, and SBOM Verification](0607-signed-releases-oci-and-sbom-verification.md) — Operator guide for checking release archives, keyless Sigstore `cosign` bundles, SLSA v1 attestations, CycloneDX 1.5 SBOMs, and distroless OCI images.
4. [Multi-App MCP Budgets, Task Streaming, and Shell Completions](0608-mcp-budgets-task-streaming-and-shell-completions.md) — Playbook for inspecting `4,000`-token MCP budgets, streaming staged `Atelier` tasks over SSE and stdio, handling `policy_epoch` revocation, and configuring `pgaaf` completions for five shells.
5. [Guides Semantic Index and Glossary](0698-index.md) — Alphabetical topic index and glossary for developer guides.
