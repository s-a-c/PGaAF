# B3ZL

B3ZL is a first-party graph and temporal work-tracking **Leaf Consumer App** proving PGaAF v3's deep relational, DAG, temporal foreign-key, and Gate 5 optional seam capabilities with strict vocabulary isolation from core platform crates.

## Language

**Bead**:
The primary work-item aggregate in B3ZL, carrying a label, lifecycle status, fuzzy-searchable text via Core `pg_trgm`, and immutable **Fact Ledger** history.
_Avoid_: generic task, work item (LedgerDesk)

**Lattice Link**:
A directed dependency edge (`depends_on`, `blocks`, `refines`, `relates_to`) between two **Beads**, guarded against cycles on acyclic kinds by dual-layer pure Rust BFS validation and a PostgreSQL 19 **DAG Guard**.
_Avoid_: unguarded edge, foreign key join

**Semantic Vector Seam**:
The opt-in Gate 5 `pgvector` adapter in the isolated `seam_vector` schema storing **Bead** embeddings with `FORCE RLS` and HNSW indexing so dropping the seam leaves core B3ZL tables intact.
_Avoid_: core vector column, required pgvector dependency

**Temporal Link**:
A time-bounded association (`warp_link`) joining two **Beads** during a bounded validity interval constrained by dual PostgreSQL 19 `FOREIGN KEY ... PERIOD` (`NO ACTION`) references to each **Bead**'s **Warp Window**.
_Avoid_: untimed link, trigger-checked period join

**Warp Window**:
A non-overlapping bounded validity interval (`WITHOUT OVERLAPS`) defining when a **Bead** is active and serving as the temporal parent target for **Temporal Links**.
_Avoid_: nullable start/end columns, soft-delete window
