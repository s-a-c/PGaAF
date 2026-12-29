# Episode 6: Core A8 vs Gate 5 Optional Seams

## Step 1: Lock the Core PostgreSQL 19 extension set

The core extension set holds six extensions. They are btree_gist, pg_stat_statements, pg_trgm, pgstattuple, amcheck, and plpgsql_check. The similarity_op function uses LEAKPROOF so FORCE RLS pushes down GiST indexes.

## Step 2: Keep headless Axiom A8 CI minimal

The Axiom A8 CI image installs only Rust, cargo-deny, and PostgreSQL 19. It excludes GUI libraries, Node, and Bun toolchains. The `verify-a8-isolation` script blocks portal references in `Cargo.toml` and `local-ci.sh`.

## Step 3: Contain permissive optional seams

Optional extensions mount under sql/seams behind explicit Gate 5 adapters. These seams include pgcrypto, ltree, pgaudit, pgvector, and pg_partman. When you remove any seam, Tier 1 and Tier 2 checks stay green.

## Step 4: Isolate GPL-2.0+ PostGIS

PostGIS runs inside its own docker-compose.postgis.yml lane. Copyleft artifacts never enter the core binary image. The deny.toml policy checks license rules on every CI push.

## Step 5: Run the docs portal in a separate CI lane

The portal.yml workflow runs Astro, Bun, and GitHub Pages checks. It stays separate from all Rust CI lanes. Code and documentation share one repository with zero toolchain leakage.
