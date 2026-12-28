# PGaAF Agent Router

Context pointers for `PGaAF` v3 (Rust 2024 19-crate workspace — 18 headless `default-members` + `desktop-slint` — + PostgreSQL 19):

- **Issue tracker (`linear` only, Initiative `I-2` Completed / Initiative `I-3` Active):** [docs/agents/issue-tracker.md](docs/agents/issue-tracker.md) — read before filing, moving, or closing issues.
- **Axioms (`A1`–`A8`), Rejection Gate, Workspace DAG:** [docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md](docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md) — read before adding crates, dependencies, or DDL.
- **Architecture index:** [docs/05-architecture/0501-contents.md](docs/05-architecture/0501-contents.md) and [GLOSSARY.md](GLOSSARY.md).
- **Review standards:** [CODING_STANDARDS.md](CODING_STANDARDS.md) — read during `/code-review`.
- **CI & license guardrails:** [.github/workflows/ci.yml](.github/workflows/ci.yml), [scripts/local-ci.sh](scripts/local-ci.sh) (run `./scripts/local-ci.sh --lane static --lane archify` — files `< 1,500` lines, fn complexity `<= 25` — before pushing, or enable `.githooks/pre-push` via `git config core.hooksPath .githooks`), and [deny.toml](deny.toml).
- **Bare-repo worktree layout:** `main` lives in `PGaAF/main`. Run `git pull --ff-only origin main` there, and omit `--delete-branch` when running `gh pr merge` from sibling worktrees.
- **Kernel migrations:** [sql/kernel/migrations/](sql/kernel/migrations/) — add an idempotent upgrade script alongside any `sql/kernel/02_runtime_schema.sql` change.
- **Local PG 19 harness:** Use Homebrew `postgresql@19` on `127.0.0.1:5432` for Tier 1. Use Docker Compose in `infra/pg19-harness/` for Tier 2 (`--lane pg19`), 3-node failover (`docker-compose.chaos.yml`, `--lane chaos`), PITR drills (`docker-compose.pitr.yml`, `--lane pitr`), permissive optional seams (`docker-compose.seams.yml`, `--lane seams`), and isolated `GPL-2.0+` PostGIS (`docker-compose.postgis.yml`, `--lane postgis`).
- **Doc-tree §6.1 exemptions:** `docs/agents/` is an agent working directory (exempt from prefix grammar, reserved nav pages, and document shape; keeps YAML frontmatter and numbered headings). `docs/superpowers/` is an R&D archive directory (exempt from prefix grammar; keeps unnumbered `contents.md`/`index.md`, YAML frontmatter, and numbered headings).
