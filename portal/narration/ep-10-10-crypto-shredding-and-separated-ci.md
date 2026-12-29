# Episode 10: Crypto-Shredding Offboarding and Separated CI Lanes

## Step 1: Protect tenant secrets with KekRing

The runtime.tenant_keys table stores wrapped per-tenant key material. FORCE ROW LEVEL SECURITY isolates each key row by tenant. Gateway restarts never lose key-wrapping audit records.

## Step 2: Shred tenant keys and record receipt

Tenant offboarding removes the tenant key permanently. It appends an immutable row in runtime.tenant_offboarding_receipt. Later requests for that tenant fail with HTTP 410 and SQLSTATE P0016.

## Step 3: Gate merges with 7 local CI lanes

The local-ci.sh script runs static, archify, gui-slint, pg19, seams, chaos, and pitr lanes. Every source file stays under 1500 lines. Every function stays at complexity 25 or lower.

## Step 4: Sign distroless OCI images and SBOMs

The release.yml workflow builds distroless OCI images and CycloneDX SBOMs. It attaches SLSA v1 provenance and cosign signatures to each release. Operators check signatures before they deploy to production.

## Step 5: Ship documentation through the Portal CI Lane

The portal.yml workflow builds Astro 7 and checks internal links and A8 isolation. It deploys static output to GitHub Pages. Rust CI stays free of Bun, Node, and Astro.
