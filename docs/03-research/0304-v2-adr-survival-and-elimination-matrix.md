---
type: reference
title: PGaAF v2 ADR Survival and Elimination Matrix
description: Complete adversarial disposition of all 58 PGaAF v2 ADRs under server-only PostgreSQL 19, Rust-only, and strict axiom constraints.
tags: [research, adr, architecture, postgresql, rust]
timestamp: 2026-12-13
provenance: agent
status: draft
related: [docs/0301, docs/0302, docs/0307, docs/0308, docs/0311]
---

# PGaAF v2 ADR Survival and Elimination Matrix

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Disposition Summary](#1-disposition-summary)
- [2. Cross-ADR Contradictions and Ceremony Clusters](#2-cross-adr-contradictions-and-ceremony-clusters)
- [3. Complete 58-ADR Triage Matrix](#3-complete-58-adr-triage-matrix)
- [4. Normative Document Defects Outside ADRs](#4-normative-document-defects-outside-adrs)

</details>

---

## 1. Disposition Summary

This matrix evaluates all 58 ADRs in `repos/pgaaf-pgaak/docs/04-decisions/` against four rules. Those rules are a minimal axiom core, DB-enforced invariants, server-only PG 19, and Rust-only code.

| Disposition | Count | Share | Meaning for Strict v3 |
| --- | ---: | ---: | --- |
| **KEEP** | 16 | 27.6% | Irreducible axiom or essential relational boundary. |
| **REDUCE** | 16 | 27.6% | Valid core rule buried inside v2 ceremony or stub bloat. |
| **REPLACE** | 4 | 6.9% | Right concern, wrong v2 mechanism (`PGlite`, polyglot, or WASI split-brain). |
| **DROP** | 22 | 37.9% | Obsolete `PGlite`, Python, multi-repo, or unproved extension machinery. |

```mermaid
---
title: Disposition Breakdown of All 58 PGaAF v2 ADRs
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#313244"
    primaryTextColor: "#cdd6f4"
    primaryBorderColor: "#89b4fa"
    lineColor: "#74c7ec"
    secondaryColor: "#45475a"
    secondaryTextColor: "#cdd6f4"
    secondaryBorderColor: "#cba6f7"
    tertiaryColor: "#181825"
    tertiaryTextColor: "#cdd6f4"
    tertiaryBorderColor: "#94e2d5"
    mainBkg: "#313244"
    secondBkg: "#45475a"
    tertiaryBkg: "#181825"
    textColor: "#cdd6f4"
    nodeTextColor: "#cdd6f4"
    nodeBorder: "#89b4fa"
    clusterBkg: "#181825"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
flowchart LR
    ALL["58 v2 ADRs (ADR-001 to ADR-058)"]
    ALL --> K["KEEP: 16 ADRs (27.6%)"]
    ALL --> R["REDUCE: 16 ADRs (27.6%)"]
    ALL --> P["REPLACE: 4 ADRs (6.9%)"]
    ALL --> D["DROP: 22 ADRs (37.9%)"]
    K --> CORE["Strict v3 Axiom Core"]
    R --> CORE
    P --> REWRITE["Native PG 19 + Rust Redesign"]
    D --> EXC["Excised from v3"]
```

Diagram summary: Sixteen v2 ADRs survive intact, and sixteen shrink into tighter rules. Four require PG 19 and Rust replacement, while twenty-two drop.

## 2. Cross-ADR Contradictions and Ceremony Clusters

Six structural contradictions recur across `repos/pgaaf-pgaak/docs/04-decisions/`:

1. **Dual-Kernel split-brain (`ADR-055` and `ADR-057` vs `ADR-001`):** `ADR-001` designates PostgreSQL as the kernel, yet `ADR-057` blocks PG 19 SQL in domain apps to preserve `PGlite` (`PG 18.7`) parity.
2. **Catalogue split vs unified discovery (`ADR-034` to `ADR-037` vs `ADR-057`):** `ADR-037` separates `Strata` and `Foundation` catalogues, yet `ADR-057` joins `pg_catalog` and `runtime.contract_metadata` into one `discover_surface()` call.
3. **Unrecorded file amendments (`0401-adr-index.md` vs `adr-038` and `adr-044`):** `0401-adr-index.md` marks `ADR-038` and `ADR-044` as amended by `ADR-057`, yet both ADR files still state `Accepted` with no supersession.
4. **Thirteen-ADR unproved extension stack (`ADR-013` to `ADR-018`, `ADR-023` to `ADR-028`, `ADR-030`):** Eight lifecycle nouns, six dependency nouns, five extension-point ADRs, and five compatibility dimensions remain unbuilt frontiers (`0201-pgaaf-architecture.md` §16).
5. **Stub-ADR inflation (`ADR-001` to `ADR-052`):** All 52 baseline ADRs are 26-line stubs. Eight (`ADR-001`, `002`, `003`, `006`, `008`, `010`, `014`, `015`) repeat their title verbatim as their entire decision.
6. **Performative closure (`ADR-052` vs `ADR-053` to `ADR-058`):** `ADR-052` declared the architecture closed on `2026-10-04`, yet four rounds of ADRs reopened it within nine weeks.

```mermaid
---
title: Major Contradiction Clusters Across v2 ADRs
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#313244"
    primaryTextColor: "#cdd6f4"
    primaryBorderColor: "#89b4fa"
    lineColor: "#74c7ec"
    secondaryColor: "#45475a"
    secondaryTextColor: "#cdd6f4"
    secondaryBorderColor: "#cba6f7"
    tertiaryColor: "#181825"
    tertiaryTextColor: "#cdd6f4"
    tertiaryBorderColor: "#94e2d5"
    mainBkg: "#313244"
    secondBkg: "#45475a"
    tertiaryBkg: "#181825"
    textColor: "#cdd6f4"
    nodeTextColor: "#cdd6f4"
    nodeBorder: "#89b4fa"
    clusterBkg: "#181825"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
flowchart TD
    A001["ADR-001: PG Kernel"] <-->|"Blocks PG19 SQL"| A057["ADR-057: pg18_wasm_compatible"]
    A037["ADR-037: Split Catalogues"] <-->|"Collapses to 1"| A057D["ADR-057: discover_surface()"]
    A052["ADR-052: Closed Frontier"] <-->|"Reopened 4x"| A058["ADR-053..058 Amendments"]
    A046["ADR-046/050: Multi-Repo"] <-->|"Colocated"| A054["ADR-054: Monorepo Dirs"]
    A023["ADR-023..027: Extension Points"] -->|"0 Built"| FR["0201 §16 Open Frontiers"]
```

Diagram summary: Five direct contradictions split v2's ADR corpus across dialect rules, catalogue ownership, frontier closure, repository layout, and unbuilt extension frameworks.

## 3. Complete 58-ADR Triage Matrix

Every ADR from `repos/pgaaf-pgaak/docs/04-decisions/` appears below with its exact title and strict v3 disposition.

| ADR | Exact Title | Disposition | Technical Rationale |
| --- | --- | --- | --- |
| ADR-001 | Establish PostgreSQL-centred application-kernel direction | KEEP | Core relational axiom: PG 19 owns authoritative transactional state. |
| ADR-002 | Treat portable CORE semantics as the cross-runtime contract | DROP | Exists only to bridge `LOCAL` (`PGlite`) and `SERVER` runtimes. |
| ADR-003 | Separate application contracts from interface mechanisms | KEEP | Core axiom allowing all seven UI surfaces to project from one contract. |
| ADR-004 | Name the application modelling and compiler capability Forma | REDUCE | Pure 26-line naming stub. Fold the name into the core glossary. |
| ADR-005 | Separate Forma design/compilation authority from Strata runtime authority | KEEP | Keeps compile-time DDL generation decoupled from runtime execution. |
| ADR-006 | Establish Application Foundation as reusable application-facing capability | REDUCE | One-sentence stub duplicating `ADR-007`. Merge into one Rust protocol boundary. |
| ADR-007 | Establish the neutral Foundation presentation substrate | REDUCE | Keep neutral `Presentation Model` and `Application Protocol`. Strip B3ZL aliases. |
| ADR-008 | Define Application Mount as the runtime binding | REDUCE | Collapse into a concrete PG 19 relational binding of package, tenant, and role. |
| ADR-009 | Require qualified state terminology | KEEP | Prevents mixing PG 19 `Domain State` with `Presentation Model` and `Renderer State`. |
| ADR-010 | Define the minimum Forma metamodel | REPLACE | Stub omits the metamodel. Replace with a formal PG 19-native metamodel. |
| ADR-011 | Define Application Package as Forma's immutable compiled deliverable | REDUCE | Keep content-addressed DDL packages. Delete `Engine-Once WASM` bytecode rules. |
| ADR-012 | Package the normalized Application Model with compiled artifacts | KEEP | Required for deterministic compilation and `pg_catalog` drift verification. |
| ADR-013 | Separate application identity, version, package, release, installation, mount and session | REDUCE | Collapse eight lifecycle nouns to four (`Application`, `Package`, `Installation`, `Session`). |
| ADR-014 | Distinguish Dependencies, Requirements, Capabilities, Constraints and Resolutions | DROP | Six-noun capability taxonomy exists for `LOCAL`/`SERVER` and plugin variance. |
| ADR-015 | Resolve deterministic dependencies early and variable capabilities late | DROP | Late capability resolution is a `PGlite` portability artifact. Resolve at compile time. |
| ADR-016 | Define CORE as baseline and LOCAL/SERVER as execution profiles | DROP | Directly invalidated by server-only PG 19. |
| ADR-017 | Keep execution profile and authority orthogonal | DROP | Vacuous once `Execution Profile` disappears. Authority maps to PG 19 roles and RLS. |
| ADR-018 | Define portability by capabilities plus preserved CORE semantics | DROP | Cross-runtime `PGlite+jco` vs `PG+wasmtime` portability no longer exists. |
| ADR-019 | Define Atelier semantic self-hosting | REDUCE | Keep zero-backdoor dogfooding. Drop reproductive `N -> N+1` ceremony. |
| ADR-020 | Make Atelier an ordinary first-party PGaAF application and Forma client | KEEP | Proves first-party authoring consumes the same public PG 19 contracts. |
| ADR-021 | Bootstrap Atelier progressively to reproductive self-hosting | DROP | Historical R7/R8 Bun/TS delivery sequence, not a normative axiom. |
| ADR-022 | Use side-by-side installation for Atelier self-upgrade | REDUCE | Generalize to atomic PG 19 expand-and-contract cutover for all applications. |
| ADR-023 | Model extensions as Packages contributing through declared Extension Points | DROP | Unproved plugin framework rejected by the minimal axiom core. |
| ADR-024 | Distinguish Dependency, Contribution and Provider | DROP | Extension taxonomy bloat dependent on `ADR-014` and `ADR-023`. |
| ADR-025 | Make Extension Points typed, versioned and host-owned | DROP | Unproved extension-point machinery with zero shipped consumers. |
| ADR-026 | Deny ambient extension access and require explicit capabilities | REDUCE | Keep zero ambient authority via PG 19 `NOBYPASSRLS` and `REVOKE ALL`. Drop plugin grants. |
| ADR-027 | Keep Foundation presentation extensions semantic and renderer extensions renderer-side | DROP | Dependent on rejected `ADR-023` to `ADR-025` extension frameworks. |
| ADR-028 | Make compatibility explicit and multidimensional | REDUCE | Reduce five-dimensional matrix to PG 19 schema and wire-protocol compatibility. |
| ADR-029 | Evaluate compatibility directionally | KEEP | Sound rule: verify consumer requirements directionally against database guarantees. |
| ADR-030 | Version Strata, Application Protocol, Capability and Extension Point contracts independently | REDUCE | Version only Kernel SQL and `Application Protocol`. Drop plugin and v1 echo shims. |
| ADR-031 | Record Model Revision independently of Application Version | KEEP | Separates content-addressed schema hash from human release version. |
| ADR-032 | Make Forma produce machine-readable Compatibility Reports | REDUCE | Keep deterministic schema diff verdicts. Drop multi-dimensional policy ceremony. |
| ADR-033 | Declare and verify migration and rollback compatibility independently | KEEP | Reversible SQL does not prove safe data rollback. Verify both directions. |
| ADR-034 | Use multiple authoritative Catalogues scoped to architectural ownership | REDUCE | Collapse seven catalogues to `pg_catalog`, `runtime.contract_metadata`, and `Forma` artifacts. |
| ADR-035 | Distinguish Catalogue ownership from Registry discovery | DROP | Unproved registry layer redundant with `discover_surface()`. |
| ADR-036 | Provide a federated PGaAF Registry without transferring authority | DROP | Speculative federated discovery index with zero proved need. |
| ADR-037 | Separate Strata and Foundation Contract Catalogues | DROP | Contradicted by `ADR-057` unified `runtime.contract_metadata`. |
| ADR-038 | Use PostgreSQL system catalogues for realization verification, not design intent | KEEP | Retain with `ADR-057` amendment: `pg_catalog` verifies physical PG 19 state. |
| ADR-039 | Keep Reed as B3ZL vocabulary/configuration projection | DROP | Application-specific B3ZL naming cleanup, not a platform axiom. |
| ADR-040 | Make physical boundaries follow semantic ownership | KEEP | Maps semantic owners cleanly to Cargo workspace crates. |
| ADR-041 | Make pgaaf-pgaak the normative specification and integration repository | DROP | Multi-repo relic superseded by a single Rust Cargo workspace. |
| ADR-042 | Keep shared implementation packages architecturally subordinate | KEEP | Prevents shared Rust utility crates from acquiring kernel authority. |
| ADR-043 | Separate generated artifacts from authored models and source | KEEP | Never edit generated PG 19 DDL or protocol schemas as authored source. |
| ADR-044 | Do not require Forma runtime services in Strata deployments | KEEP | Deployed PG 19 kernels execute compiled contracts without `Forma` running. |
| ADR-045 | Mechanically enforce architectural dependency rules | KEEP | Enforce crate DAGs via `cargo-deny` and SQL boundaries via PG 19 privileges. |
| ADR-046 | Maintain Strata, Forma and Foundation as independently versioned repositories | DROP | Dead multi-repo rule already amended by `ADR-054`. |
| ADR-047 | Maintain Ateliers and B3ZL as independently lifecycle-managed first-party consumers | REDUCE | Keep leaf-consumer isolation. Drop multi-repo ceremony. |
| ADR-048 | Use the PGaAF GitHub Project as the cross-repository planning plane | DROP | Already superseded by `ADR-053`. |
| ADR-049 | Do not equate architectural capability with repository identity | REDUCE | Valid anti-conflation rule. Fold into `ADR-040`. |
| ADR-050 | Maintain pgaaf-libraries as a subordinate shared-library monorepo | DROP | Multi-repo relic hosting TS 7-monad stubs. Redundant with `ADR-042`. |
| ADR-051 | Keep normative contracts with their semantic owner | KEEP | Colocate SQL and protocol contracts with their owning Rust crate. |
| ADR-052 | Close the major architecture frontier set at the 2026-10-04 baseline | DROP | Performative closure reopened four times in nine weeks. |
| ADR-053 | Use Linear as the programme planning plane | DROP | Tracker policy belongs in repository operations docs, not core architecture ADRs. |
| ADR-054 | Colocate all PGaAF components in one Git/JJ monorepo with directory-scoped ownership | REDUCE | Keep one monorepo. Delete ten-repo `repos/` layout for one Cargo workspace. |
| ADR-055 | Adopt staged functional, null-free, immutable and WASI 0.2 runtime evolution | REPLACE | Keep null-impossibility and append-only ledgers. Delete TS, Python, `PGlite`, and Model A WASI. |
| ADR-056 | Define Python v1 oracle sunset and retirement criteria | DROP | Rust-only rules ban Python. Sunset rules for Python oracles are obsolete. |
| ADR-057 | Adopt Meta-Circular PG 19 Dual-Kernel, Dialect Split, and Seven-Primitive Contract | REPLACE | Keep PG 19 invariants and catalog metadata. Delete `pg18_wasm_compatible`, `PGlite`, WASI split-brain, and 7-monad SDK. |
| ADR-058 | Adopt Dual-Principal Security, Three-Plane Reactivity, and Seven-Surface Projections | REPLACE | Keep Dual-Principal auth, PG 19 `NOTIFY`, and `WAIT FOR LSN`. Delete `PGlite`, `TanStack DB`, `OpenTUI`, Flutter/SwiftUI/Kotlin, and Lua. |

```mermaid
---
title: ADR Consolidation Path from 58 v2 ADRs to Strict v3 Baseline
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#313244"
    primaryTextColor: "#cdd6f4"
    primaryBorderColor: "#89b4fa"
    lineColor: "#74c7ec"
    secondaryColor: "#45475a"
    secondaryTextColor: "#cdd6f4"
    secondaryBorderColor: "#cba6f7"
    tertiaryColor: "#181825"
    tertiaryTextColor: "#cdd6f4"
    tertiaryBorderColor: "#94e2d5"
    mainBkg: "#313244"
    secondBkg: "#45475a"
    tertiaryBkg: "#181825"
    textColor: "#cdd6f4"
    nodeTextColor: "#cdd6f4"
    nodeBorder: "#89b4fa"
    clusterBkg: "#181825"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
flowchart LR
    G1["Kernel & Invariants (ADR-001, 005, 009, 038, 044)"] --> N1["Axioms A1-A5: PG19 Kernel & Catalog"]
    G2["Contracts & Migrations (ADR-003, 012, 029, 031, 033)"] --> N2["Axiom A5 & Forma Compiler"]
    G3["Workspace & Ownership (ADR-040, 042, 043, 045, 051)"] --> N3["Single Rust Cargo Workspace"]
    G4["Replaced Omnibus ADRs (ADR-010, 055, 057, 058)"] --> N4["Stage 2 Grill & New v3 ADRs"]
```

Diagram summary: Sixteen surviving ADRs map into the PG 19 kernel, Forma compiler, and single Cargo workspace. Four replaced omnibus ADRs feed directly into Stage 2 grilling.

## 4. Normative Document Defects Outside ADRs

Four core normative files in `repos/pgaaf-pgaak/docs/` contain verified defects that block direct reuse:

1. **`02-architecture/0201-pgaaf-architecture.md`:** Marks `ADR-056` as proposed while `0401-adr-index.md` marks it accepted. Mixes `PGlite` versions (`0.5.17`/`18.7`, `REL_18_3`, `18.6`). Violates its own `ADR-009` rule by using unqualified `State`.
2. **`02-architecture/0202-glossary.md`:** Bans application vocabulary on line 5, then embeds 17 B3ZL poetic aliases (`Bed`, `Bead`, `Lattice`, `Loom`, `Accord`, `Mala`, `Meru`, `Reed`, `Warp`, `Strand`, `Shuttle`, `Weft`) and 7 Atelier terms.
3. **`07-conformance/0701-conformance-baseline.md`:** Frozen on `2026-12-02` before `ADR-057` and `ADR-058`. Centers conformance on `PGlite+jco` vs `PG 18.6+wasmtime` and claims `75/75` passes while owner suites set `certifies_runtime_semantics: false`.
4. **`09-governance/0901-development-and-decision-governance.md`:** Retains stale multi-repo diagrams patched with a disclaimer, hardcodes one external Linear URL, and lacks any mechanical gate rejecting unproved extensions.
