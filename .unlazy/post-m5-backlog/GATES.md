# Gates: Post-M5 Backlog Wave (S-1015 to S-1018)

OWNS: crates/surfaces/cli/**, crates/bin/cli/**, crates/surfaces/mcp/**, crates/forma/**, crates/conformance/**, docs/05-architecture/**, Cargo.toml, Cargo.lock, deny.toml

Scope: Complete S-1015 (OAuth 2.1 CLI auth + OS keyring + config profiles), S-1016 (dynamic nested clap <schema> <proc> + --input - + stale-cache auto-refresh), S-1017 (MCP 2026-07-28 Tasks protocol methods in McpServer), and S-1018 (Forma FOREIGN KEY ... PERIOD codegen + live PG 19 Tier 1 conformance test) with zero A1-A8 or license regressions.

- [x] G1: S-1015 OAuth 2.1 PKCE/Device/M2M login, logout/status, config profiles, and KeyringTokenStore unit and mock-IdP tests pass
  CHECK: cargo test -p pgaaf-surface-cli -p pgaaf-bin-cli -- oauth_or_config_or_keyring
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=0c5058383cc17d6435ac7ad4e94da86f1c5821c3656e6b1abf42f944e2ca97a7; exit=0; EXPECT=matched; output-sha256=a7944f3f3851973662ce6d832272783e61a3ee9bbc1ca7a7dbd30578a0bd8dc1; output-bytes=967; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=639a36940726/53 entries

- [x] G2: S-1016 Dynamic nested clap <schema> <proc> dispatch, kebab-case aliases, --input - stdin payload, static-name reservation, and stale-cache refresh tests pass
  CHECK: cargo test -p pgaaf-surface-cli -p pgaaf-bin-cli -- dynamic_cli
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=7faa01e80b1820de04011bda3a21df8fa6149275a45df0a46ead4de529f9baa1; exit=0; EXPECT=matched; output-sha256=1f41cd39392aef422774fedf95450fd08244fcdd2538b37c438488a55ad24710; output-bytes=833; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=639a36940726/53 entries

- [x] G3: S-1017 MCP 2026-07-28 Tasks protocol (task-augmented tools/call, tasks/get, tasks/list, tasks/result, tasks/cancel, policy_epoch eviction) tests pass
  CHECK: cargo test -p pgaaf-surface-mcp -- mcp_tasks
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=cbcf149b38c8b94034c5855af167615a882fbece8f8b72aa1081b95b3838f6a4; exit=0; EXPECT=matched; output-sha256=f5507162ca4f6d02da6507ab7975117ae0f75004538671c5ed27758d482db929; output-bytes=538; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=639a36940726/53 entries

- [x] G4: S-1018 Forma FOREIGN KEY ... PERIOD IR validation, SQL codegen, JSON Schema, and LedgerDesk FORMA_IR_SHA256 invariance tests pass
  CHECK: cargo test -p pgaaf-forma -- temporal_foreign_key
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=4f96556e7fc028f00861e3b40a90870678a060f6597324b6440bc2a363f2fc22; exit=0; EXPECT=matched; output-sha256=b11b4f70e9dd052651399c1ad28ad6faaac7f17afad52f932e4f4801f57e1c2e; output-bytes=743; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=639a36940726/53 entries

- [x] G5: S-1018 Live PostgreSQL 19 Tier 1 conformance test proves FOREIGN KEY ... PERIOD enforcement (valid insert passes, out-of-range child insert fails with 23503)
  CHECK: cargo test -p pgaaf-conformance --test tier1_axioms temporal_foreign_key_period -- --nocapture
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=d3e100b7aec2d91c03235976f8383bab9f4f0e65d0db95e72550d7306a9c6b7a; exit=0; EXPECT=matched; output-sha256=2ca5f45316164608f2ae518694eb5eb95980c7e5b5ef9ee6de72a95e0c7460c2; output-bytes=373; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=639a36940726/53 entries

- [x] G6: Full headless 16-crate workspace test suite, static A4/A7/A8 DAG conformance, and clippy pass with zero warnings
  CHECK: cargo test -- --test-threads=1 && cargo clippy --all-targets -- -D warnings
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=43beb513899f44ac3a6ceaeb36221e816c939d36f571c2ca51400c3aed25b978; exit=0; EXPECT=matched; output-sha256=a9d028f1cc9079d4f907442b63efa6bebd13c5630b5efad78a0e47de3cbe7be4; output-bytes=15226; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=639a36940726/53 entries

- [x] G7: Workspace license and dependency policy passes cargo-deny for headless A8 and full workspace
  CHECK: cargo deny --exclude pgaaf-surface-desktop-slint check && cargo deny check
  EXPECT: licenses ok
  EVIDENCE: automatic-evidence=v1; definition-sha256=4c886ffb8d980145485c4f13de1acfb1abf7e400613c27f7358eaa12bcd738a5; exit=0; EXPECT=matched; output-sha256=30cd90f76bf2d97602eb599a8bcf58830b87b16fad7298cc9806119067966122; output-bytes=5012; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=639a36940726/53 entries

- [x] G8: Architecture decision doc 0521 passes ASD-STE100 structural lint with zero hard violations
  CHECK: python3 /Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py --disable synonym-rotation docs/05-architecture/0521-post-m5-backlog-wave-decisions.md
  EXPECT: 0 violations
  EVIDENCE: automatic-evidence=v1; definition-sha256=261d1e02cb574f998daaf19cc7c666ea2f6b48f4b7c9c86926907ca647246424; exit=0; EXPECT=matched; output-sha256=16bbc34ff6f7f094a574e25f852df29080062a71bb0430efec8bb67dd54f1c1d; output-bytes=143; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=639a36940726/53 entries
