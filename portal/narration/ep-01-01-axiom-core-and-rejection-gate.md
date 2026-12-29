# Episode 1: Axiom Core A1 to A8 and Rejection Gate

## Step 1: Database owns relational truth

PostgreSQL 19 owns relational truth inside ACID transactions. It checks every rule with CHECK, FOREIGN KEY, UNIQUE, EXCLUDE, and WITHOUT OVERLAPS constraints. A direct psql write that breaks a rule fails with SQLSTATE 23xxx or 22xxx.

## Step 2: Fail-closed RLS and append-only facts

Runtime roles run with NOSUPERUSER and NOBYPASSRLS. Every governed table uses FORCE ROW LEVEL SECURITY and NOT NULL columns. Immutable fact ledgers raise SQLSTATE P0007 when a caller attempts `UPDATE`, `DELETE`, or `TRUNCATE`.

## Step 3: Pure decision split and causal reads

Decision crates hold zero async or I/O dependencies. They compute facts from typed inputs alone. Gateways advance reads in monotonic order with the timeline_id and lsn token. Aborted commits leave zero rows in runtime.outbox.

## Step 4: One-way ownership across 19 crates

Leaf surface crates depend only on foundation with zero PostgreSQL drivers. Eighteen headless crates stay in Cargo default-members. The desktop-slint GUI crate stays outside the headless build. Axiom A8 CI builds only Rust, cargo-deny, and PostgreSQL 19.

## Step 5: Five-gate mechanical Rejection Gate

Each new crate, C extension, or daemon must pass five gates. The gates check Derivation, Falsifiable Necessity, Binary Minimality, Executable Falsifier, and Containment. When you remove a Gate 5 seam, Tier 1 and Tier 2 checks stay green.
