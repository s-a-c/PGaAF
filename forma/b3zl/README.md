# B3ZL Consumer Application (`b3zl`)

`B3ZL` is a first-party Leaf Consumer App compiled by `Forma` and executed solely over PGaAF v3 PostgreSQL 19 `A1`–`A8` contracts. Its domain vocabulary lives strictly in this package (`forma/b3zl/`, `crates/decisions/b3zl/`, and `sql/kernel/05_b3zl_app.sql`) and must not leak into the root `GLOSSARY.md` or core crates.

## Local Domain Glossary

- **Bead (`b3zl.bead`):** The primary tracked unit of work in `B3ZL`. Each bead is an aggregate head with a validated `b3zl.bead_label` (`1..=160` trimmed characters), a lifecycle `state` (`open`, `active`, `done`, `archived`), an `owner`, and an append-only yearly-partitioned `b3zl.bead_fact` ledger.
- **Lattice Link (`b3zl.lattice_link`):** A directed, typed relationship from `source_bead_id` to a distinct `target_bead_id` using a `b3zl.relation_kind` (`depends_on`, `blocks`, `refines`, `relates_to`). Self-links (`source_bead_id == target_bead_id`) are rejected.
- **Warp Window (`b3zl.warp_window`):** A non-overlapping `tstzrange` scheduling interval (`scheduled_during`) bound to a `bead_id` and a `strand`, enforced in PostgreSQL 19 via `PRIMARY KEY (tenant_id, app_instance_id, bead_id, scheduled_during WITHOUT OVERLAPS)`.
- **Strand:** The named execution lane or track (stored on `b3zl.warp_window.strand`) onto which a bead's warp window is scheduled.

## Roles and Contracts

- **Roles:** `b3zl_viewer` (read queries and events) and `b3zl_operator` (queries, events, and all mutations).
- **Queries:** `b3zl.list_beads` (`core`), `b3zl.get_bead` (`core`), `b3zl.list_links` (`extended`).
- **Commands:** `b3zl.create_bead` (`core`), `b3zl.transition_bead` (`core`), `b3zl.link_beads` (`extended`), `b3zl.schedule_warp` (`extended`).
- **Events:** `b3zl.event_bead_created`, `b3zl.event_bead_transitioned`, `b3zl.event_beads_linked`.
