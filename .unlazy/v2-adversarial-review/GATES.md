# Gates: v2 adversarial review

OWNS: docs/**

Scope: Complete the adversarial review of PGaAF-v2-archive and write ten verified Markdown research documents under docs/03-research/ plus root docs navigation.

- [x] G0: Ledger oracles satisfy strict gate-lint rules
  CHECK: node /Users/s-a-c/.agents/skills/unlazy/scripts/gate-lint.mjs --strict .unlazy/v2-adversarial-review/GATES.md
  EXPECT: LINT OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=f26651b77a1927aa49b6c947182ba6d3047655183718b744886fb21faaa5dfcb; exit=0; EXPECT=matched; output-sha256=48630b7361dd44ee870917b12c3d19b9d7bdea738aaca16bb04d4cab83b772d2; output-bytes=8; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=7aafc831dfb6/53 entries

- [x] G1: Main worktree git status resolves without gitfile errors
  CHECK: node .unlazy/v2-adversarial-review/verify-worktree-git.mjs
  EXPECT: WORKTREE_GIT_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=9b191543e251f2dcf1b0201c414b2a5d50ccc882fac822643f69c5ed3463d1a8; exit=0; EXPECT=matched; output-sha256=e72f0e0d78b86197ddeb1cb26f9be7f446be3d93af0c9deee001494bf47e19f3; output-bytes=22; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=7aafc831dfb6/53 entries

- [x] G2: Research suite satisfies prefix, frontmatter, TOC, Mermaid theme, link, navigation, and 58-ADR coverage checks
  CHECK: node .unlazy/v2-adversarial-review/verify-research-docs.mjs
  EXPECT: RESEARCH_DOCS_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=123abfd1d9ebc34ddd37f20aef01a80e7076b4597fa6531e7b99ece7f6f4de84; exit=0; EXPECT=matched; output-sha256=2d20de00894b2a8450930527fc1430234ccf032bb5d9703b1c4c1cef0e117e9e; output-bytes=23; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=7aafc831dfb6/53 entries

- [x] G3: Every Markdown document under docs/ passes ASD-STE100 structural lint with zero hard violations
  CHECK: node .unlazy/v2-adversarial-review/verify-ste-lint.mjs
  EXPECT: STE_LINT_ALL_CLEAN
  EVIDENCE: automatic-evidence=v1; definition-sha256=d6696ba1b771a42d1d94089b9c9131dbeea384593ed3e10b364d1ba40931b774; exit=0; EXPECT=matched; output-sha256=35cded3b2e09f45dc982f841b87901f5ab9977b950eae1a120fad87eb17abcc7; output-bytes=19; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=7aafc831dfb6/53 entries

- [x] G4: Negative control confirms verify-research-docs rejects malformed documents
  CHECK: node .unlazy/v2-adversarial-review/verify-negative-control.mjs
  EXPECT: NEGATIVE_CONTROL_FAILED_AS_EXPECTED
  EVIDENCE: automatic-evidence=v1; definition-sha256=0174453086a371f06acf5712ac04a957a58cc60a81789b6c9d2746d7099d9121; exit=0; EXPECT=matched; output-sha256=3ef903965202ee8bc4b53b3f64c5f6a226dda637f7e45e03982c36844ed05847; output-bytes=36; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=7aafc831dfb6/53 entries

- [x] G5: Adversarial evidence audit confirms archive citations, critique-first framing, UI surface coverage, EGM brief structure, and Linear Wayfinder seed
  CHECK: node .unlazy/v2-adversarial-review/verify-adversarial-evidence.mjs
  EXPECT: ADVERSARIAL_EVIDENCE_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=0eb22abc4b8df7b1d4cd6aec6767ba7a0289ac480ad9b90d7211a27e7c164797; exit=0; EXPECT=matched; output-sha256=cb51a7788d7ce76ffbc9d1dd63eb995194cea18a9b2266175bbcf3fbcabe8129; output-bytes=30; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=7aafc831dfb6/53 entries
