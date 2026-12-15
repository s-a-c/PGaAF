# Gates: Post-M5 Backlog Wave (S-1015 to S-1018)

OWNS: crates/surfaces/cli/**, crates/bin/cli/**, crates/surfaces/mcp/**, crates/forma/**, crates/conformance/**, docs/05-architecture/**, Cargo.toml, Cargo.lock, deny.toml

Scope: Complete S-1015 (OAuth 2.1 CLI auth + OS keyring + config profiles), S-1016 (dynamic nested clap <schema> <proc> + --input - + stale-cache auto-refresh), S-1017 (MCP 2026-07-28 Tasks protocol methods in McpServer), and S-1018 (Forma FOREIGN KEY ... PERIOD codegen + live PG 19 Tier 1 conformance test) with zero A1-A8 or license regressions.

- [x] G1: S-1015 OAuth 2.1 PKCE/Device/M2M login, logout/status, config profiles, and KeyringTokenStore unit and mock-IdP tests pass
  CHECK: cargo test -p pgaaf-surface-cli -p pgaaf-bin-cli -- oauth_or_config_or_keyring
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=0c5058383cc17d6435ac7ad4e94da86f1c5821c3656e6b1abf42f944e2ca97a7; exit=0; EXPECT=matched; output-sha256=9b466bc2de521c770653d03ba176ee9852bba71543e0bda6b306cc4ed1b790dd; output-bytes=1796; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=296e1601d02b/53 entries

- [x] G2: S-1016 Dynamic nested clap <schema> <proc> dispatch, kebab-case aliases, --input - stdin payload, static-name reservation, and stale-cache refresh tests pass
  CHECK: cargo test -p pgaaf-surface-cli -p pgaaf-bin-cli -- dynamic_cli
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=7faa01e80b1820de04011bda3a21df8fa6149275a45df0a46ead4de529f9baa1; exit=0; EXPECT=matched; output-sha256=2c6096cb198abf5a6765401dd63bac7bc214263634f5947da33366ef9b019ea6; output-bytes=833; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=296e1601d02b/53 entries

- [x] G3: S-1017 MCP 2026-07-28 Tasks protocol (task-augmented tools/call, tasks/get, tasks/list, tasks/result, tasks/cancel, policy_epoch eviction) tests pass
  CHECK: cargo test -p pgaaf-surface-mcp -- mcp_tasks
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=cbcf149b38c8b94034c5855af167615a882fbece8f8b72aa1081b95b3838f6a4; exit=0; EXPECT=matched; output-sha256=5da635b3ac292dddddee88326f69f65612c53f4b30b3dea233790667d77ac1ff; output-bytes=666; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=296e1601d02b/53 entries

- [x] G4: S-1018 Forma FOREIGN KEY ... PERIOD IR validation, SQL codegen, JSON Schema, and LedgerDesk FORMA_IR_SHA256 invariance tests pass
  CHECK: cargo test -p pgaaf-forma -- temporal_foreign_key
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=4f96556e7fc028f00861e3b40a90870678a060f6597324b6440bc2a363f2fc22; exit=0; EXPECT=matched; output-sha256=e5609a26bbbca45abb9cd0824316574b2caf9f92d3cb4f917ae5ae3133c999bc; output-bytes=858; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=296e1601d02b/53 entries

- [x] G5: S-1018 Live PostgreSQL 19 Tier 1 conformance test proves FOREIGN KEY ... PERIOD enforcement (valid insert passes, out-of-range child insert fails with 23503)
  CHECK: cargo test -p pgaaf-conformance --test tier1_axioms temporal_foreign_key_period -- --nocapture
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=d3e100b7aec2d91c03235976f8383bab9f4f0e65d0db95e72550d7306a9c6b7a; exit=0; EXPECT=matched; output-sha256=fb582f0db48ffdead3e4bdc3bd69d645e76ac9d29aabb489710cecda0888657d; output-bytes=870; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=296e1601d02b/53 entries

- [x] G6: Full headless 16-crate workspace test suite, static A4/A7/A8 DAG conformance, and clippy pass with zero warnings
  CHECK: cargo test -- --test-threads=1 && cargo clippy --all-targets -- -D warnings
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=43beb513899f44ac3a6ceaeb36221e816c939d36f571c2ca51400c3aed25b978; exit=0; EXPECT=matched; output-sha256=cdf65de29202f67795ee06ddf41b70e9503a9c3df99eadcbfe60df62e97d5cd6; output-bytes=17779; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=296e1601d02b/53 entries

- [x] G7: Workspace license and dependency policy passes cargo-deny for headless A8 and full workspace
  CHECK: cargo deny --exclude pgaaf-surface-desktop-slint check && cargo deny check
  EXPECT: licenses ok
  EVIDENCE: automatic-evidence=v1; definition-sha256=4c886ffb8d980145485c4f13de1acfb1abf7e400613c27f7358eaa12bcd738a5; exit=0; EXPECT=matched; output-sha256=30cd90f76bf2d97602eb599a8bcf58830b87b16fad7298cc9806119067966122; output-bytes=5012; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=296e1601d02b/53 entries

- [x] G8: Architecture decision doc 0521 passes ASD-STE100 structural lint with zero hard violations
  CHECK: python3 /Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py --disable synonym-rotation docs/05-architecture/0521-post-m5-backlog-wave-decisions.md
  EXPECT: 0 violations
  EVIDENCE: automatic-evidence=v1; definition-sha256=261d1e02cb574f998daaf19cc7c666ea2f6b48f4b7c9c86926907ca647246424; exit=0; EXPECT=matched; output-sha256=16bbc34ff6f7f094a574e25f852df29080062a71bb0430efec8bb67dd54f1c1d; output-bytes=143; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/complete_next_wave; path=296e1601d02b/53 entries
