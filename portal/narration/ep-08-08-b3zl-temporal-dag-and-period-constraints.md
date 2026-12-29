# Episode 8: B3ZL Temporal DAG and Dual PERIOD Constraints

## Step 1: Model work items in b3zl.bead

Each bead row stores identity, ownership, and a monotonic ledger_seq counter. Append-only b3zl.bead_fact rows back every state change. Direct updates against b3zl.bead_fact raise SQLSTATE P0007.

## Step 2: Enforce temporal windows in SQL

The b3zl.warp_window table uses PostgreSQL 19 WITHOUT OVERLAPS constraints. It pairs them with FOREIGN KEY PERIOD references. Invalid range values fail inside SQL with SQLSTATE 22xxx or 23xxx.

## Step 3: Connect dependencies with lattice_link

The b3zl.lattice_link table stores strict directed acyclic graph edges. The b3zl.warp_link table stores temporal associations separately. Unique constraints reject self-loops and duplicate active edges.

## Step 4: Serialize cycle checks with advisory locks

An advisory lock guards recursive CTE cycle checks per tenant graph. PostgreSQL acquires that lock before inserting any new lattice_link edge. Concurrent writes cannot create a hidden cycle.

## Step 5: Combine trigram and optional vector search

Core search uses LEAKPROOF pg_trgm GiST indexes. The optional Gate 5 pgvector seam adds tenant-scoped semantic recall. FORCE ROW LEVEL SECURITY applies identically to both search indexes.
