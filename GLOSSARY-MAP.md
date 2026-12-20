# Glossary Map

## Contexts

- [PGaAF v3 Platform](./GLOSSARY.md): core PostgreSQL 19 runtime, Axiom Core invariants (`A1`–`A8`), Forma compiler, Strata driver layer, Gateway, and all eight Surfaces (including the `LedgerDesk` Reference Domain)
- [Atelier](./forma/atelier/GLOSSARY.md): first-party declarative model-authoring Leaf Consumer App managing projects, verified FormaIR revisions, temporal release windows, and derived SQL AST projections
- [B3ZL](./forma/b3zl/GLOSSARY.md): first-party graph and temporal work-tracking Leaf Consumer App isolated from core platform vocabulary (`wave4_b3zl_vocabulary_isolation_from_core`)

## Relationships

- **PGaAF v3 Platform → Atelier**: compiles Atelier's declarative `forma/atelier/` model into a **FormaPackage**, hosts its **DomainModule** in the **Gateway**, and exposes the **Forma Preview Seam** and **Atelier Deployment Pull**
- **PGaAF v3 Platform → B3ZL**: compiles B3ZL's declarative `forma/b3zl/` model into a **FormaPackage** and hosts its **DomainModule** strictly over public **Axiom Core** contracts with zero domain vocabulary leakage into core crates or root `GLOSSARY.md`
- **Atelier → B3ZL**: authors, verifies, and publishes B3ZL **Model Revisions** and **Release Windows**, and projects B3ZL's committed **FormaIR** into read-only **Derived AST Projections**
