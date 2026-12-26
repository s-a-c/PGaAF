# Gates: Milestone DX2 Signed Releases, OCI Images, and SBOMs

OWNS: Cargo.toml, LICENSE-MIT, LICENSE-APACHE, .dockerignore, .github/workflows/ci.yml, .github/workflows/release.yml, crates/bin/cli/**, crates/bin/gateway/**, crates/conformance/tests/dx2_release_packaging.rs, infra/oci/**, scripts/generate-sbom.py, scripts/release-package.sh, scripts/local-ci.sh, docs/05-architecture/0501-contents.md, docs/05-architecture/0562-dx2-signed-releases-oci-images-and-sboms-decisions.md, docs/05-architecture/0598-index.md, docs/06-guides/0601-contents.md, docs/06-guides/0604-local-dev-bootstrap-and-cli-reference.md, docs/06-guides/0607-signed-releases-oci-and-sbom-verification.md, docs/06-guides/0698-index.md, docs/agents/issue-tracker.md

Scope: Deliver DX2 binary aliases, stripped release profile, license notices, non-root distroless OCI images with native health probes, CycloneDX SBOM and dry-run release packaging, SHA-pinned release workflow, verification guide with doc parity, and executable conformance falsifiers.

- [x] G0: Gate ledger passes unlazy structural lint
  CHECK: node /Users/s-a-c/.gemini/config/skills/unlazy/scripts/gate-lint.mjs GATES.md
  EXPECT: LINT OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=84a56d62a55405fad8a7549b8064645756c54b168ad7cc89434c4e558fb32527; exit=0; EXPECT=matched; output-sha256=48630b7361dd44ee870917b12c3d19b9d7bdea738aaca16bb04d4cab83b772d2; output-bytes=8; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx2-signed-releases-oci-sbom; path=b35259629d2a/55 entries

- [x] G1: Static and Archify CI lanes pass with zero warnings
  CHECK: ./scripts/local-ci.sh --lane static --lane archify
  EXPECT: TOTAL        | PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=63136b9efff8063f2e401b93cca23b135472d52f05e0ddbe3b11bcb199a39c6c; exit=0; EXPECT=matched; output-sha256=dece331aa8545bc003620e87acf8e693c1e21080745fd4624e7b80706615cc86; output-bytes=37926; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx2-signed-releases-oci-sbom; path=b35259629d2a/55 entries

- [x] G2: DX2 release packaging conformance suite passes
  CHECK: cargo test --package pgaaf-conformance --test dx2_release_packaging -- --nocapture
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=2adfcb1411929ff89167223a690c0a2a8120e9f55dc87e18668c4752decd54ac; exit=0; EXPECT=matched; output-sha256=cad1d29dca833f6f63672eee3d97839958daa3bd152f1cbe52c2196a94d2e752; output-bytes=1069; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx2-signed-releases-oci-sbom; path=b35259629d2a/55 entries

- [x] G3: Local release dry-run lane passes auditable, SBOM, checksum, stripped-symbol, secret, and OCI healthcheck checks
  CHECK: ./scripts/local-ci.sh --lane release
  EXPECT: TOTAL        | PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=b5daaaf8386f315679c5335e7b2409e78382a63a9d0cff4322aae0e18687691f; exit=0; EXPECT=matched; output-sha256=b64df03aea150174efa79798f1a4f7d624c29ca7defe8d2a5a513dd6583c3cdc; output-bytes=8246; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx2-signed-releases-oci-sbom; path=b35259629d2a/55 entries

- [x] G4: ASD-STE100 linter reports zero hard violations on 0562 and 0607
  CHECK: python3 /Users/s-a-c/.gemini/config/skills/asd-ste100/scripts/ste-lint.py docs/05-architecture/0562-dx2-signed-releases-oci-images-and-sboms-decisions.md docs/06-guides/0607-signed-releases-oci-and-sbom-verification.md
  EXPECT: 0 violations (0 hard
  EVIDENCE: automatic-evidence=v1; definition-sha256=e09708ec3257c8db946cce585b56b6c683fd3ae000c1aeff418967b60fcea701; exit=0; EXPECT=matched; output-sha256=48c95b5763f03fa08fac986299937fe879173bf5bae11bd9ec17ce323cef05da; output-bytes=144; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx2-signed-releases-oci-sbom; path=b35259629d2a/55 entries

- [x] G5: Documentation tree passes strict prefix and format parity checks
  CHECK: documentation-structure check --strict docs
  EXPECT: compliant: docs
  EVIDENCE: automatic-evidence=v1; definition-sha256=07670cb2d55e86af67e2fb07062ba04193ab90501f487968588479059cb718ef; exit=0; EXPECT=matched; output-sha256=d7f39f68354556215e31555aaa061ff256a045e411976e794000681988a4327f; output-bytes=16; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx2-signed-releases-oci-sbom; path=b35259629d2a/55 entries

- [x] G6: Headless and full workspace cargo-deny policies pass
  CHECK: cargo deny --exclude pgaaf-surface-desktop-slint check && cargo deny check
  EXPECT: licenses ok
  EVIDENCE: automatic-evidence=v1; definition-sha256=4c886ffb8d980145485c4f13de1acfb1abf7e400613c27f7358eaa12bcd738a5; exit=0; EXPECT=matched; output-sha256=07139297d4faccb6ef312c7e72895359bd4847bdc48d43f709b5d43e57f80988; output-bytes=5584; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx2-signed-releases-oci-sbom; path=b35259629d2a/55 entries

- [x] G7: Graphify knowledge graph updates cleanly
  CHECK: graphify update .
  EXPECT: Code graph updated.
  EVIDENCE: automatic-evidence=v1; definition-sha256=1afed54274e20a84f436aadb78702b34d1a93bed2053cc9d20ccec5611e53075; exit=0; EXPECT=matched; output-sha256=4586799b38105622845124d3077264cc2b6f1d8734e53a53654490f0b3109cc8; output-bytes=702; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx2-signed-releases-oci-sbom; path=b35259629d2a/55 entries
