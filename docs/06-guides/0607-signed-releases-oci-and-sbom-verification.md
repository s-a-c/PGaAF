---
type: playbook
title: Signed Releases, OCI Images, and SBOM Verification
description: Operator guide for verifying PGaAF v3 release archives, keyless Sigstore signatures, CycloneDX 1.5 SBOMs, cargo-auditable binaries, and distroless OCI images.
tags: [guides, releases, oci, distroless, sbom, sigstore, cosign, dx2]
timestamp: 2026-12-26
provenance: agent
status: stable
related: [docs/0502, docs/0549, docs/0559, docs/0562, docs/0601, docs/0604, docs/0698]
---

# Signed Releases, OCI Images, and SBOM Verification

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Release Artifact Layout and Axiom A8 Partition](#1-release-artifact-layout-and-axiom-a8-partition)
- [2. Verify Archives, Signatures, and Attestations](#2-verify-archives-signatures-and-attestations)
- [3. Inspect cargo-auditable Metadata and CycloneDX 1.5 SBOMs](#3-inspect-cargo-auditable-metadata-and-cyclonedx-15-sboms)
- [4. Deploy Non-Root Distroless OCI Images](#4-deploy-non-root-distroless-oci-images)
- [5. Run Local and CI Release Dry-Runs](#5-run-local-and-ci-release-dry-runs)
- [6. Refresh Base Digests and Action Pins](#6-refresh-base-digests-and-action-pins)
- [7. Navigation](#7-navigation)

</details>

---

## 1. Release Artifact Layout and Axiom A8 Partition

Release builds split permissive headless binaries from the Slint desktop binary under Axiom `A8` ([0502](../05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md), [0562](../05-architecture/0562-dx2-signed-releases-oci-images-and-sboms-decisions.md)).

| Archive | License | Included Binaries | Supported Targets |
| --- | --- | --- | --- |
| `pgaaf-headless-<ver>-<target>.tar.gz` | `MIT OR Apache-2.0` | `pgaaf`, `pgaaf-gateway`, `dba-ops`, `forma` | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `aarch64-apple-darwin` |
| `pgaaf-desktop-<ver>-<target>.tar.gz` | `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0` | `pgaaf-desktop` | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `aarch64-apple-darwin` |

Each archive includes `LICENSE-MIT`, `LICENSE-APACHE`, and `THIRD-PARTY-NOTICES.txt`. Workspace `[profile.release]` strips debug symbols (`strip = "symbols"`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`).

```mermaid
---
title: DX2 Release Verification and Distroless Deployment Flow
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
    DL["Download Release Archive / OCI Digest"]
    SUM["Verify SHA256SUMS"]
    COS["Verify Keyless Cosign Bundle"]
    ATT["Verify GitHub SLSA v1 Attestation"]
    AUD["Inspect .dep-v0 & CycloneDX 1.5 SBOM"]
    RUN["Run Distroless Container (UID 65532)"]
    PRB["Probe GET /healthz & GET /readyz"]

    DL --> SUM
    SUM --> COS
    COS --> ATT
    ATT --> AUD
    AUD --> RUN
    RUN --> PRB
```

Diagram summary: Operators download the release archive or OCI digest, verify `SHA256SUMS`, keyless Sigstore `cosign` bundles, and GitHub SLSA v1 attestations. They inspect embedded `.dep-v0` metadata and CycloneDX 1.5 SBOMs before running the non-root container and probing `/healthz` and `/readyz`.

## 2. Verify Archives, Signatures, and Attestations

1. Download the release archive, `.cdx.json` SBOM, `SHA256SUMS`, and matching `.sigstore.json` bundles from GitHub Releases.
2. Verify SHA-256 digests locally.

```sh
sha256sum -c SHA256SUMS --ignore-missing
```

3. Verify the keyless Sigstore bundle against the `s-a-c/PGaAF` release workflow identity.

```sh
cosign verify-blob \
  --bundle SHA256SUMS.sigstore.json \
  --certificate-identity-regexp "^https://github.com/s-a-c/PGaAF/.github/workflows/release.yml@refs/tags/v" \
  --certificate-oidc-issuer "https://token.actions.githubusercontent.com" \
  SHA256SUMS
```

4. Verify the GitHub SLSA v1 build-provenance attestation.

```sh
gh attestation verify pgaaf-headless-0.1.0-x86_64-unknown-linux-gnu.tar.gz \
  --repo s-a-c/PGaAF
```

## 3. Inspect cargo-auditable Metadata and CycloneDX 1.5 SBOMs

Release binaries compiled in CI and OCI images embed dependency metadata inside the `.dep-v0` ELF section.

1. Audit any extracted binary offline with `cargo-audit`.

```sh
cargo audit bin ./pgaaf-gateway
```

2. Verify the CycloneDX 1.5 SBOM matches the expected partition and component list.

```sh
python3 -c 'import json, sys; d = json.load(open(sys.argv[1])); print(d["bomFormat"], d["specVersion"], len(d["components"]))' \
  pgaaf-headless-0.1.0-x86_64-unknown-linux-gnu.cdx.json
```

Headless SBOM generation fails closed if any `slint` crate or `GPL-3.0` license enters the headless dependency closure.

## 4. Deploy Non-Root Distroless OCI Images

Two multi-arch (`linux/amd64`, `linux/arm64`) images ship on digest-pinned `gcr.io/distroless/cc-debian12:nonroot` with `USER 65532:65532` and no shell or `curl`. Runtime images stay strictly separate from `GPL-2.0+` PostGIS images (`infra/pg19-harness/Dockerfile.pg19-postgis`).

| Image | Default Command | Default Health Port | Health Probe |
| --- | --- | --- | --- |
| `ghcr.io/s-a-c/pgaaf-gateway:<ver>` | `serve` | `8080` (`PGAAF_BIND_ADDR=0.0.0.0:8080`) | `GET /healthz`, `GET /readyz` |
| `ghcr.io/s-a-c/pgaaf-outbox-worker:<ver>` | `worker` | `8081` (`PGAAF_HEALTH_BIND=0.0.0.0:8081`) | `GET /healthz`, `GET /readyz` |

Verify the image signature before deployment.

```sh
cosign verify \
  --certificate-identity-regexp "^https://github.com/s-a-c/PGaAF/.github/workflows/release.yml@refs/tags/v" \
  --certificate-oidc-issuer "https://token.actions.githubusercontent.com" \
  ghcr.io/s-a-c/pgaaf-gateway@sha256:<DIGEST>
```

Key runtime environment variables:

- `PGAAF_PRIMARY_DSN` / `PGAAF_PRIMARY_DSNS` — Primary PostgreSQL 19 DSNs (`pgaaf_gateway_role`).
- `PGAAF_STANDBY_DSN` / `PGAAF_STANDBY_DSNS` — Optional streaming standby DSNs for causal reads.
- `PGAAF_WORKER_DSN` — PostgreSQL 19 DSN for `pgaaf-outbox-worker` (`pgaaf_outbox_worker`).
- `PGAAF_BIND_ADDR` — Gateway HTTP bind address (`0.0.0.0:8080` inside containers).
- `PGAAF_HEALTH_BIND` — Opt-in worker HTTP health bind address (`0.0.0.0:8081` inside containers).
- `PGAAF_METRICS_BIND` — Optional Prometheus `/metrics` listener address (for example `0.0.0.0:9090`).
- `OTEL_EXPORTER_OTLP_ENDPOINT` — Optional OTLP/HTTP JSON collector URL.

Both containers include a built-in Docker `HEALTHCHECK` running `/usr/local/bin/pgaaf-gateway healthcheck --url ...` without `curl` or `/bin/sh`.

## 5. Run Local and CI Release Dry-Runs

Run the full local release verification before tagging a release.

```sh
./scripts/local-ci.sh --lane release
```

This lane runs `scripts/release-package.sh --dry-run` to complete these verifications:

1. Build stripped `pgaaf`, `pgaaf-gateway`, `dba-ops`, and `forma` binaries.
2. Verify zero `.debug_info`, `.debug_line`, or `__DWARF` debug sections.
3. Generate deterministic `.tar.gz`, CycloneDX 1.5 SBOM, and `SHA256SUMS`.
4. Scan every output artifact for leaked credentials or private keys.
5. Build `pgaaf/gateway:dry-run` and `pgaaf/outbox-worker:dry-run`, inspect `.dep-v0`, verify `UID 65532` and absent `/bin/sh`, and test live `/healthz` and `/readyz` against ephemeral PostgreSQL 19.

To run a non-publishing cloud dry-run, trigger `.github/workflows/release.yml` via `workflow_dispatch` with `dry_run: true`.

## 6. Refresh Base Digests and Action Pins

1. Resolve the latest multi-arch digest with `docker buildx imagetools inspect gcr.io/distroless/cc-debian12:nonroot` and `rust:1-bookworm`.
2. Update both `FROM` lines in `infra/oci/Dockerfile.gateway` and `infra/oci/Dockerfile.outbox-worker`.
3. Resolve 40-char commit SHAs for every action in `.github/workflows/release.yml` with `git ls-remote`.
4. Run `cargo test --package pgaaf-conformance --test dx2_release_packaging` and `./scripts/local-ci.sh --lane release`.

## 7. Navigation

- Up: [Guides Documentation Contents](0601-contents.md)
- Previous: [Local Dev Bootstrap and CLI Reference](0604-local-dev-bootstrap-and-cli-reference.md)
- Related: [Milestone DX2 Signed Release Binaries, OCI Images, and SBOM Decisions](../05-architecture/0562-dx2-signed-releases-oci-images-and-sboms-decisions.md)
- Index: [Guides Semantic Index and Glossary](0698-index.md)
