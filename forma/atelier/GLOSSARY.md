# Atelier

Atelier is PGaAF v3's first-party declarative model-authoring **Leaf Consumer App**, managing content-addressed `FormaIR` revisions, temporal release windows, and read-only SQL AST projections.

## Language

**Atelier Deployment Pull**:
The operator workflow that reads a verified **Model Revision** (by pinned revision or active **Release Window** channel) over an RLS-enforced connection, verifies its `FormaIR` digest in memory, and applies its compiled `FormaPackage` DDL under a dedicated migration role.
_Avoid_: auto-DDL daemon, RLS bypass migration

**Derived AST Projection**:
A normalized, read-only relational projection (entities, columns, types, operations, and invoker-scoped views) materialized atomically from a committed **Model Revision**'s canonical TOML `FormaIR` for cross-project schema queries.
_Avoid_: mutable AST store, canonical schema table, Derived Surface Projection

**Model Project**:
The aggregate root representing an authored target application schema, slug, title, lifecycle status, and latest registered **Model Revision** digest.
_Avoid_: workspace repo, raw schema namespace

**Model Revision**:
An immutable, content-addressed snapshot of a **Model Project**'s `forma.toml` and model sources pinned to its verified `FormaIR` `sha256` digest and atomically projected into **Derived AST Projections**.
_Avoid_: draft file, unverified migration script

**Release Window**:
A bitemporal publication interval binding a **Model Project** and **Model Revision** to a named release channel (`canary`, `stable`, `lts`) with non-overlapping temporal uniqueness (`WITHOUT OVERLAPS`).
_Avoid_: mutable latest pointer, git tag
