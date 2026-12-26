---
type: decision
title: Milestone DX2 Signed Release Binaries, OCI Images, and SBOM Decisions (ADR-086 to ADR-090)
description: Locked DX2 decisions for release binary aliases and A8 archive partitioning, cargo-auditable/CycloneDX/Sigstore provenance, distroless OCI images, release dry-run workflows, and DX2 verification guides.
tags: [architecture, dx2, releases, oci, distroless, sbom, sigstore, cosign, auditable]
timestamp: 2026-12-26
provenance: mixed
status: stable
related: [docs/0501, docs/0502, docs/0549, docs/0559, docs/0561, docs/0598, docs/0601]
---

# Milestone DX2 Signed Release Binaries, OCI Images, and SBOM Decisions (ADR-086 to ADR-090)

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked decisions](#4-locked-decisions)
  - [4.1. Release binary naming, target matrix, and A8 partition packaging (q1, ADR-086)](#41-release-binary-naming-target-matrix-and-a8-partition-packaging-q1-adr-086)
  - [4.2. Supply-chain provenance, SBOM format, and signing stack (q2, ADR-087)](#42-supply-chain-provenance-sbom-format-and-signing-stack-q2-adr-087)
  - [4.3. Minimal OCI runtime image topology and distroless healthcheck wiring (q3, ADR-088)](#43-minimal-oci-runtime-image-topology-and-distroless-healthcheck-wiring-q3-adr-088)
  - [4.4. Release workflow triggers and local dry-run verification lane (q4, ADR-089)](#44-release-workflow-triggers-and-local-dry-run-verification-lane-q4-adr-089)
  - [4.5. DX2 verification guide prefix, conformance falsifiers, and S-1030 handoff (q5, ADR-090)](#45-dx2-verification-guide-prefix-conformance-falsifiers-and-s-1030-handoff-q5-adr-090)
- [5. Routine choices](#5-routine-choices)
- [6. Verified facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open threads](#9-open-threads)
- [10. Navigation](#10-navigation)

</details>

---

## 1. Summary

This decision record locks five decisions (`q1` through `q5`, `ADR-086` through `ADR-090`) for Milestone `DX2` under Project `P-S-17` and Wayfinder Map `S-1030`. The operator accepted Option `A` on every question. The grill session produced no visual diagram. `DX2` adds canonical `[[bin]]` aliases (`pgaaf` and `pgaaf-gateway`), workspace `[profile.release]` symbol stripping, and separate permissive headless and `pgaaf-desktop` archives. Release builds embed `cargo-auditable` `.dep-v0` metadata, emit CycloneDX 1.5 JSON SBOMs, sign with keyless Sigstore `cosign`, and attach GitHub SLSA v1 attestations. Two non-root distroless OCI images (`gateway` and `outbox-worker`) wire native `healthcheck` probes to `GET /healthz` and `GET /readyz`. `.github/workflows/release.yml` and `scripts/local-ci.sh --lane release` provide tag publishing and non-publishing dry-run checks. `docs/06-guides/0607-signed-releases-oci-and-sbom-verification.md` and `crates/conformance/tests/dx2_release_packaging.rs` close the loop while keeping `S-1030` and `P-S-17` open for `M11`.

```mermaid
---
title: Milestone DX2 Release Packaging, Provenance, and OCI Architecture
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#313244"
    primaryTextColor: "#cdd6f4"
    primaryBorderColor: "#89b4fa"
    lineColor: "#74c7ec"
    secondaryColor: "#45475a"
    secondaryTextColor: "#cdd6f4"
    secondaryBorderColor: "#cba6f7"
    tertiaryColor: "#181825"
    tertiaryTextColor: "#cdd6f4"
    tertiaryBorderColor: "#94e2d5"
    mainBkg: "#313244"
    secondBkg: "#45475a"
    tertiaryBkg: "#181825"
    textColor: "#cdd6f4"
    nodeTextColor: "#cdd6f4"
    nodeBorder: "#89b4fa"
    clusterBkg: "#181825"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
flowchart LR
    SRC["Rust 2024 Workspace (Stripped Release Profile)"]
    AUD["cargo auditable (.dep-v0 Metadata + SOURCE_DATE_EPOCH)"]
    HEAD["Headless Archive (pgaaf, pgaaf-gateway, dba-ops, forma)"]
    GUI["GUI Archive (pgaaf-desktop, A8 Slint Partition)"]
    OCI["Distroless Non-Root OCI (gateway + outbox-worker, UID 65532)"]
    PROV["CycloneDX 1.5 SBOM + SHA256SUMS + Keyless Cosign + SLSA v1"]
    VER["0607 Guide + dx2_release_packaging.rs + --lane release"]

    SRC --> AUD
    AUD --> HEAD
    AUD --> GUI
    AUD --> OCI
    HEAD --> PROV
    GUI --> PROV
    OCI --> PROV
    PROV -. "verified by" .-> VER
```

Diagram summary: The stripped Rust release build passes through `cargo auditable` into separate headless archives, `pgaaf-desktop` GUI archives, and two non-root distroless OCI images. CycloneDX 1.5 SBOMs, `SHA256SUMS`, keyless Sigstore `cosign` signatures, and GitHub SLSA v1 attestations cover all outputs. The `0607` guide, `dx2_release_packaging.rs`, and `scripts/local-ci.sh --lane release` check every invariant.

## 2. Terms

Full platform vocabulary lives in [GLOSSARY.md](../../GLOSSARY.md).

- **Auditable Release Binary:** A release-profile Rust binary built with `cargo auditable` containing embedded `.dep-v0` dependency JSON and stripped debug symbols. Avoid: `untracked release artifact`, `debug build`.
- **Headless Release Archive:** A permissive (`MIT OR Apache-2.0`) target archive containing `pgaaf`, `pgaaf-gateway`, `dba-ops`, and `forma`, separate from `pgaaf-desktop` under Axiom `A8`. Avoid: `monolithic bundle`, `mixed-license tarball`.
- **Minimal OCI Runtime Image:** A non-root (`UID 65532`), shell-free distroless container image for `pgaaf-gateway` or `pgaaf-outbox-worker` isolated from `GPL-2.0+` PostGIS images. Avoid: `fat slim container`, `combined DB+gateway image`.
- **Keyless Provenance Attestation:** A Sigstore `cosign` bundle and GitHub SLSA or SBOM attestation minted from short-lived GitHub OIDC credentials without static signing keys. Avoid: `static GPG secret`, `unsigned checksum`.
- **Release Dry-Run Lane:** A non-publishing CI (`workflow_dispatch`) and local (`scripts/local-ci.sh --lane release`) check that builds binaries, SBOMs, and OCI images and tests checksums, healthchecks, and secret absence. Avoid: `tag-only testing`, `live release trial`.

## 3. Why

Milestone `DX1` ([0561-dx1-app-scaffolding-and-atelier-tutorials-decisions.md](0561-dx1-app-scaffolding-and-atelier-tutorials-decisions.md)) shipped app scaffolding, local PostgreSQL 19 bootstrap, and `Atelier` tutorials. The repository still lacked canonical `pgaaf` and `pgaaf-gateway` binary aliases, stripped release settings, `cargo-auditable` SBOMs, signed cross-platform archives, and minimal non-root OCI runtime images. Two `DX2` prerequisite tasks (`S-1115` PostGIS serialized build and `S-1116` gateway `/healthz` and `/readyz`) are already `Done`. This record locks the remaining `DX2` design choices before implementation starts.

## 4. Locked decisions

### 4.1. Release binary naming, target matrix, and A8 partition packaging (q1, ADR-086)

**Decision:** **Option A: Add canonical `[[bin]]` aliases `pgaaf` (`crates/bin/cli`) and `pgaaf-gateway` (`crates/bin/gateway`) while keeping `pgaaf-bin-*` compatibility aliases. Add workspace `[profile.release]` (`strip = "symbols"`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`). Package separate headless permissive archives (`pgaaf`, `pgaaf-gateway`, `dba-ops`, `forma`) and `pgaaf-desktop` GUI archives for `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, and `aarch64-apple-darwin` with `SHA256SUMS` and license notices.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Dual `[[bin]]` aliases, stripped `[profile.release]`, and separate A8 archives** | good | good | good | good |
| B: Single combined archive per target including `pgaaf-desktop` | good | poor | poor | good |
| C: Drop `pgaaf-bin-*` names and build Linux `musl` targets only | mixed | mixed | mixed | mixed |

- **Why A won:** Option A is best on every axis. Dual `[[bin]]` targets match the existing `crates/bin/dba-ops` pattern and avoid breaking conformance tests that invoke `pgaaf-bin-cli`. Workspace `[profile.release]` strips debug symbols consistently. Separate headless and `pgaaf-desktop` archives preserve Axiom `A8` and Slint license isolation.
- **Why B lost:** Combining `pgaaf-desktop` with headless binaries mixes Slint `GPL-3.0-only` licensing into permissive (`MIT OR Apache-2.0`) archives and breaches `A8`.
- **Why C lost:** Dropping `pgaaf-bin-*` breaks existing tests, and `musl`-only builds exclude `aarch64-apple-darwin`.

### 4.2. Supply-chain provenance, SBOM format, and signing stack (q2, ADR-087)

**Decision:** **Option A: Compile release binaries with `cargo auditable` (embedded `.dep-v0` metadata). Generate CycloneDX 1.5 JSON SBOMs (`*.cdx.json`) for release archives and OCI images. Sign archives, `SHA256SUMS`, and OCI digests with keyless Sigstore `cosign` (GitHub OIDC). Attach GitHub SLSA v1 build-provenance and SBOM attestations. Pin every action in `release.yml` to a 40-char commit SHA and propagate `SOURCE_DATE_EPOCH`.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `cargo auditable`, CycloneDX 1.5, keyless `cosign`, GitHub SLSA v1, SHA-pinned** | good | good | good | mixed |
| B: GitHub Artifact Attestations (SLSA and SPDX) only | mixed | mixed | mixed | good |
| C: Static GPG and `cosign` private keys in GitHub Secrets | poor | mixed | poor | good |

- **Why A won (and weakest axis):** Option A layers offline binary auditability (`cargo-auditable`), CycloneDX 1.5 JSON SBOMs, keyless Sigstore `cosign` bundles, and native GitHub SLSA v1 attestations. Its weakest axis is cost because release CI runs extra auditable, SBOM, and OIDC signing steps.
- **Why B lost:** Omitting `cargo-auditable` and standalone `cosign` bundles limits offline and non-GitHub verification.
- **Why C lost:** Long-lived signing keys stored in secrets raise key-rotation and leak risk.

### 4.3. Minimal OCI runtime image topology and distroless healthcheck wiring (q3, ADR-088)

**Decision:** **Option A: Publish two multi-arch (`linux/amd64`, `linux/arm64`) non-root (`UID 65532`) distroless images (`infra/oci/Dockerfile.gateway` and `infra/oci/Dockerfile.outbox-worker`) built on digest-pinned `gcr.io/distroless/cc-debian12:nonroot`, isolated from `GPL-2.0+` `Dockerfile.pg19-postgis`. Add a built-in `pgaaf-gateway healthcheck --url <URL>` subcommand. Add an opt-in worker health listener (`PGAAF_HEALTH_BIND` serving `GET /healthz` and `GET /readyz`) for Docker `HEALTHCHECK` and Kubernetes probes.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Two distroless non-root images with `healthcheck` and worker `PGAAF_HEALTH_BIND`** | good | good | good | mixed |
| B: Single combined distroless image with no `HEALTHCHECK` and no worker health listener | mixed | mixed | mixed | good |
| C: `debian:bookworm-slim` runtime images with `curl` installed | good | poor | poor | mixed |

- **Why A won (and weakest axis):** Option A removes shells, `curl`, and apt packages while keeping working Docker `HEALTHCHECK` and Kubernetes probes. It isolates `GPL-2.0+` PostGIS outside runtime images. Its weakest axis is cost because it adds a small worker health listener, a `healthcheck` subcommand, and two thin runtime Dockerfiles.
- **Why B lost:** Omitting `HEALTHCHECK` and worker `/healthz` and `/readyz` endpoints leaves worker readiness invisible to orchestrators.
- **Why C lost:** Shipping `debian:bookworm-slim` with `curl` expands the shell and CVE attack surface unnecessarily.

### 4.4. Release workflow triggers and local dry-run verification lane (q4, ADR-089)

**Decision:** **Option A: Trigger `.github/workflows/release.yml` on `v*` tags (full GitHub Release and GHCR publish with keyless `cosign` and SLSA or SBOM attestations). Also trigger it on `workflow_dispatch` (default `dry_run: true`, no publishing). Add `scripts/release-package.sh` and `scripts/local-ci.sh --lane release` to build auditable binaries using host `cargo-auditable` or a Docker builder fallback. Those scripts generate CycloneDX SBOMs and `SHA256SUMS`, check zero debug symbols and zero leaked secrets, and test local OCI container `GET /healthz` and `GET /readyz`.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `release.yml` (`v*` + `workflow_dispatch` dry-run), `release-package.sh`, `--lane release`** | good | good | good | good |
| B: `release.yml` on `v*` tags only with no local release lane | poor | mixed | poor | good |
| C: Full multi-arch release packaging inside `ci.yml` on every pull request | mixed | good | mixed | poor |

- **Why A won:** Option A is best on every axis. It keeps pull-request `ci.yml` fast while validating archives, SBOMs, stripped symbols, secret absence, and OCI healthchecks both in `workflow_dispatch` dry runs and locally before tagging.
- **Why B lost:** Tag-only testing catches packaging bugs only after a release tag exists.
- **Why C lost:** Running multi-arch release builds on every pull request slows routine CI and wastes runner compute.

### 4.5. DX2 verification guide prefix, conformance falsifiers, and S-1030 handoff (q5, ADR-090)

**Decision:** **Option A: Publish `docs/06-guides/0607-signed-releases-oci-and-sbom-verification.md` (valid non-3/5-divisible prefix `0607`) with `0601`, `0698`, `0501`, `0598`, `01`, and `98` navigation parity. Add `crates/conformance/tests/dx2_release_packaging.rs` to test binary targets, the stripped release profile, `A8` separation, and SHA-pinned `release.yml`. Also test distroless non-root OCI Dockerfiles with zero GPL PostGIS references and live gateway and worker health endpoints. Close only `DX2` child `wayfinder:task` issues while keeping `S-1030` `In Progress` and `P-S-17` open for `M11`.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `0607` guide with nav parity, `dx2_release_packaging.rs`, partial-milestone handoff** | good | good | good | good |
| B: Document inside `0562` only with shell-only checks | mixed | mixed | mixed | good |
| C: Close `S-1030` after `DX2` and open a new map for `M11` | poor | poor | mixed | good |

- **Why A won:** Option A is best on every axis. Prefix `0607` passes strict doc-tree checks, `dx2_release_packaging.rs` turns release invariants into executable Rust tests, and keeping `S-1030` and `P-S-17` open preserves `M11` continuity.
- **Why B lost:** Skipping the operator guide and Rust conformance file weakens discoverability and regression coverage.
- **Why C lost:** Closing `S-1030` early splits one cohesive developer-experience map across duplicate tracker items.

## 5. Routine choices

None. All five grill questions (`q1` through `q5`) are durable architecture decisions recorded in Section 4.

## 6. Verified facts

- `crates/bin/dba-ops/Cargo.toml` defines `default-run = "dba-ops"` alongside dual `[[bin]]` targets (`pgaaf-bin-dba-ops` and `dba-ops`).
- `crates/bin/cli/src/main.rs` contains `1,469` lines, so any new CLI code must stay in separate modules below the `1,500`-line limit.
- `crates/bin/gateway/src/lib.rs` serves unauthenticated `GET /healthz` and `GET /readyz` (`S-1116`), while worker mode currently lacks an HTTP health listener.
- `docs/06-guides/` contains `0601`, `0602`, `0604`, and `0698`. Prefix `0606` is invalid because `06` is divisible by `3`, so `0607` is the next valid file prefix.
- `S-1115` and `S-1116` are already `Done` on `S-1030` under `DX2`.
- Local macOS arm64 host provides `rustc 1.100.1`, `cargo 1.100.1`, `cargo-deny`, `docker`, `docker buildx v0.39.1`, `shellcheck`, `wt`, `graphify`, and `documentation-structure`. It lacks `cargo-auditable`, `cargo-cyclonedx`, `syft`, `cosign`, and `actionlint`.

## 7. Risks

- **Missing local supply-chain binaries:** Developers on clean hosts may lack `cargo-auditable`, `cargo-cyclonedx`, or `cosign`. Mitigation: `scripts/release-package.sh` uses host tools when installed and offers a containerized builder fallback for auditable builds and SBOMs. Keyless OIDC signing runs in GitHub Actions.
- **Digest drift on distroless base image:** Hardcoded digests become stale across security rebuilds. Mitigation: pin `gcr.io/distroless/cc-debian12:nonroot` by SHA-256 digest and document the update check in `0607`.
- **Action SHA pinning hygiene:** Unpinned GitHub Actions allow silent tag mutation. Mitigation: enforce 40-char commit SHA pins across `.github/workflows/release.yml` via `dx2_release_packaging.rs`.
- **Binary size and `main.rs` line cap:** Adding `healthcheck` directly into `crates/bin/cli/src/main.rs` would breach `1,500` lines. Mitigation: place gateway `healthcheck` and worker health listener logic in `crates/bin/gateway/src/health.rs`.

## 8. Deferred

- **`M11` (dynamic `<= 4,000`-token MCP tier budgeting, live MCP task streaming, `clap_complete` shell completions):** Remains open on `S-1030` under `P-S-17`.
- **Polyglot runtime installers or wrapper CLIs:** Explicitly out of scope on `S-1030`.

## 9. Open threads

None. The operator accepted Option `A` on all five questions (`q1` through `q5`) with zero unresolved threads.

## 10. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Milestone DX1 App Scaffolding, Local PG 19 Bootstrap, and Atelier Tutorials Decisions (ADR-081 to ADR-085)](0561-dx1-app-scaffolding-and-atelier-tutorials-decisions.md)
- Related: [Guides Documentation Contents](../06-guides/0601-contents.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
