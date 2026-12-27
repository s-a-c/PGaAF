# Gates: Milestone M11 Multi-App MCP Budgets, Task Streaming, and Shell Completions

OWNS: Cargo.lock, crates/surfaces/mcp/**, crates/surfaces/cli/**, crates/bin/gateway/**, crates/bin/cli/**, crates/conformance/tests/m11_mcp_tasks_and_completions.rs, .github/workflows/ci.yml, scripts/local-ci.sh, docs/01-contents.md, docs/98-index.md, docs/05-architecture/0501-contents.md, docs/05-architecture/0564-m11-multi-app-mcp-budgets-task-streaming-and-completions-decisions.md, docs/05-architecture/0598-index.md, docs/06-guides/0601-contents.md, docs/06-guides/0604-local-dev-bootstrap-and-cli-reference.md, docs/06-guides/0608-mcp-budgets-task-streaming-and-shell-completions.md, docs/06-guides/0698-index.md, docs/agents/issue-tracker.md, GATES.md

Scope: Deliver schema-fair <= 4,000-token MCP core budgeting, staged Atelier MCP 2026-07-28 task streaming with foundation::sse_router eviction and stdio SSE relay, clap_complete static and dynamic shell completions for 5 shells, live PG 19 conformance tests, docs/06-guides/0608 with full doc parity, and P-S-17 closeout.

- [x] G0: Gate ledger passes unlazy structural lint
  CHECK: node /Users/s-a-c/.gemini/config/skills/unlazy/scripts/gate-lint.mjs GATES.md
  EXPECT: LINT OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=84a56d62a55405fad8a7549b8064645756c54b168ad7cc89434c4e558fb32527; exit=0; EXPECT=matched; output-sha256=48630b7361dd44ee870917b12c3d19b9d7bdea738aaca16bb04d4cab83b772d2; output-bytes=8; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-m11-mcp-budgets-streaming-completions; path=31a096ad9b21/55 entries

- [x] G1: Static and Archify CI lanes pass with zero warnings
  CHECK: ./scripts/local-ci.sh --lane static --lane archify
  EXPECT: TOTAL        | PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=63136b9efff8063f2e401b93cca23b135472d52f05e0ddbe3b11bcb199a39c6c; exit=0; EXPECT=matched; output-sha256=aa4ee9a803b85dce335262c613232f30da42f63671698fb66c5da9fff84bf53d; output-bytes=41981; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-m11-mcp-budgets-streaming-completions; path=31a096ad9b21/55 entries

- [x] G2: Unit and integration tests pass for MCP, CLI surface, CLI binary, and gateway crates
  CHECK: cargo test --package pgaaf-surface-mcp --package pgaaf-surface-cli --package pgaaf-bin-cli --package pgaaf-bin-gateway --lib --bins --tests
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=2041ae3317942f4929779335ceda841e89fe5e46ed135b43c55da1dcafe36c68; exit=0; EXPECT=matched; output-sha256=dab072e24e8ba7c58358ca35d9e644685b88c9ce716f5a3a8be38a2c0c7fbfe6; output-bytes=9342; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-m11-mcp-budgets-streaming-completions; path=31a096ad9b21/55 entries

- [x] G3: Live PG 19 M11 conformance suite passes
  CHECK: cargo test --package pgaaf-conformance --test m11_mcp_tasks_and_completions -- --test-threads=1 --nocapture
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=4fc2416fd1610a16aefb4f8bd7433622896fb5a3e73f6d08f7a9777701729516; exit=0; EXPECT=matched; output-sha256=acdb908a0d2a3e57a7dc7b1fed4928039fdce31a220594e35a6f2bf44ecb39b4; output-bytes=689; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-m11-mcp-budgets-streaming-completions; path=31a096ad9b21/55 entries

- [x] G4: ASD-STE100 linter reports zero hard violations on 0564, 0608, and 0604
  CHECK: python3 /Users/s-a-c/.gemini/config/skills/asd-ste100/scripts/ste-lint.py docs/05-architecture/0564-m11-multi-app-mcp-budgets-task-streaming-and-completions-decisions.md docs/06-guides/0608-mcp-budgets-task-streaming-and-shell-completions.md docs/06-guides/0604-local-dev-bootstrap-and-cli-reference.md
  EXPECT: 0 violations (0 hard
  EVIDENCE: automatic-evidence=v1; definition-sha256=73fd2bf3d7b29828d792a1caf3eda8a449fc9185a0f51a1b31e57459f973ba97; exit=0; EXPECT=matched; output-sha256=ea50e41c7e35968954c87b27d3f6db42fac24ee55128196fdd4bd84323e3f945; output-bytes=144; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-m11-mcp-budgets-streaming-completions; path=31a096ad9b21/55 entries

- [x] G5: Documentation tree passes strict prefix and format parity checks
  CHECK: documentation-structure check --strict docs
  EXPECT: compliant: docs
  EVIDENCE: automatic-evidence=v1; definition-sha256=07670cb2d55e86af67e2fb07062ba04193ab90501f487968588479059cb718ef; exit=0; EXPECT=matched; output-sha256=d7f39f68354556215e31555aaa061ff256a045e411976e794000681988a4327f; output-bytes=16; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-m11-mcp-budgets-streaming-completions; path=31a096ad9b21/55 entries

- [x] G6: Headless and full workspace cargo-deny policies pass
  CHECK: cargo deny --exclude pgaaf-surface-desktop-slint check && cargo deny check
  EXPECT: licenses ok
  EVIDENCE: automatic-evidence=v1; definition-sha256=4c886ffb8d980145485c4f13de1acfb1abf7e400613c27f7358eaa12bcd738a5; exit=0; EXPECT=matched; output-sha256=6e238f0bc9d99cc60a3c9e03a78e994e2d78195f213c75765c57a7a88697a874; output-bytes=5737; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-m11-mcp-budgets-streaming-completions; path=31a096ad9b21/55 entries

- [x] G7: Graphify knowledge graph updates cleanly
  CHECK: graphify update .
  EXPECT: Code graph updated.
  EVIDENCE: automatic-evidence=v1; definition-sha256=1afed54274e20a84f436aadb78702b34d1a93bed2053cc9d20ccec5611e53075; exit=0; EXPECT=matched; output-sha256=dad1730bed8d87f71be8d2b3d418cb9f203c1ed7a0ee1768540cabdeadbb97c1; output-bytes=1036; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-m11-mcp-budgets-streaming-completions; path=31a096ad9b21/55 entries
