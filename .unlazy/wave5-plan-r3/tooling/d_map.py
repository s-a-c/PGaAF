"""Raw-finding map: every `<reviewer>-3-<n>` id to one round-3 issue, or to `None` when it re-raises a
settled finding. Each entry carries the severity the reviewer gave it, so the generator can prove that
no issue carries a severity other than the highest one among its raw findings.
"""

COUNTS = {
    "comprehension": 10,
    "implementation-readiness": 15,
    "codebase-details": 13,
    "style": 16,
    "zoom-out": 11,
    "structural": 9,
    "design": 12,
}

# reviewer -> list of (issue id or None, raw severity, note); index n is position n-1 in the raw report.
MAP = {
    "comprehension": [
        ("M-2", "Major", "unbound operator-binding inputs"),
        ("M-3", "Major", "no hook for `generated_virtual` and `set_columns`"),
        ("M-4", "Major", "fetch-path handoff"),
        ("N-8", "Nit", "unlinked references"),
        ("N-8", "Nit", "`reverted-Beta4` undefined"),
        ("N-8", "Nit", "policy epoch never defined"),
        ("M-7", "Nit", "\"Wave 5 packages declare no sidecars\" is vague"),
        ("B-1", "Nit", "`PGAAF_OPERATOR_PASSWORD` origin; fixed inside the role bootstrap"),
        ("N-17", "Nit", "\"`desk` counts as explicit\""),
        ("N-8", "Nit", "IR field names descriptive, not located"),
    ],
    "implementation-readiness": [
        ("B-1", "Blocker", "the `--dsn` role cannot create the schema"),
        ("M-5", "Major", "`refresh_active_schema` does not fit the sharing model"),
        ("M-6", "Major", "prompt panel height"),
        ("B-2", "Major", "\"One `deny`\" is wrong"),
        ("N-22", "Nit", "helper and probe placement"),
        ("N-13", "Nit", "Task 1 diagnostics"),
        ("N-14", "Nit", "`parse_operation_args` rules"),
        ("M-6", "Nit", "TUI runtime details"),
        ("N-15", "Nit", "Slint Schema Switcher bar"),
        ("M-1", "Nit", "undeclared deviation"),
        ("N-16", "Nit", "gate order"),
        ("N-3", "Nit", "citation precision at L166"),
        ("N-2", "Nit", "residual-risk row"),
        ("M-7", "Nit", "sidecars: warn or refuse"),
        ("N-23", "Nit", "index entry for the new terms; contested"),
    ],
    "codebase-details": [
        ("B-1", "Blocker", "no `CREATE` on the database"),
        ("M-5", "Major", "Desktop error rule needs a status"),
        ("M-2", "Major", "L711 misstates `SYSTEM_USER`"),
        ("B-2", "Major", "L841: one `deny` is false"),
        ("N-3", "Nit", "L166: line 1807 is a `04_migrations` unit"),
        ("N-24", "Nit", "inline dialect temporary; contested"),
        ("N-21", "Nit", "`POST` on a GET-only route"),
        ("N-13", "Nit", "L248 diagnostics text"),
        ("M-1", "Nit", "L44 mTLS deviation undeclared"),
        ("M-5", "Nit", "L423 `default_list_query`"),
        ("N-14", "Nit", "blank priority returns `400`"),
        ("M-6", "Nit", "test 7 render path"),
        ("N-17", "Nit", "two unspecified responses"),
    ],
    "style": [
        ("B-2", "Blocker", "L841 \"one `deny`\""),
        ("M-6", "Major", "key rules contradict each other"),
        ("M-5", "Major", "error rule without a detection mechanism"),
        ("N-3", "Nit", "hedges on true claims"),
        ("N-3", "Nit", "L645 \"inferred from\"; a bare file name"),
        ("N-3", "Nit", "L166 collide set"),
        ("N-5", "Nit", "L63 any matched delta"),
        ("N-4", "Nit", "daemon rule at L121 and L37"),
        ("N-4", "Nit", "L99 \"every task preserves all eight\""),
        ("N-4", "Nit", "L46 workstation observation"),
        (None, "Nit", "rationale repeated; settled as round-2 N-5"),
        ("M-4", "Nit", "\"Handoff to commit\""),
        ("M-1", "Nit", "undeclared deviation"),
        ("N-7", "Nit", "GLOSSARY `_Avoid_` lists"),
        ("M-2", "Nit", "L122 split the bullet"),
        ("N-6", "Nit", "word-level precision"),
    ],
    "zoom-out": [
        ("B-1", "Blocker", "missing `CREATE` on the database"),
        ("M-5", "Major", "Desktop status detection"),
        ("N-13", "Nit", "multi-violation `diagnostics` (part); re-plumbing settled as A-24"),
        (None, "Nit", "duplicated wrappers; settled as round-2 N-5"),
        ("M-4", "Nit", "handoff unimplementable on the `fetch` path"),
        ("N-1", "Nit", "`is_bare_pg_type` beside an existing parser"),
        ("N-22", "Nit", "probe scope and helper shape (part); `G5` check in N-16"),
        (None, "Nit", "third copy of the harness; settled as A-25"),
        ("M-6", "Nit", "`r` contradiction (part); altitude settled as A-26"),
        ("N-20", "Nit", "Linear writes"),
        ("M-1", "Nit", "deviations list incomplete; `--package DIR` in N-22"),
    ],
    "structural": [
        ("B-2", "Blocker", "false statement inherited by a ticket"),
        ("M-1", "Major", "incomplete deviation list"),
        (None, "Nit", "header split and heading-less blocks; settled as round-2 N-5"),
        ("N-9", "Nit", "sentence-case H3 (nesting not adopted: round-2 N-5)"),
        ("N-10", "Nit", "fixtures declared inside test 3"),
        ("N-22", "Nit", "`--package DIR` behaviour change undeclared"),
        ("N-11", "Nit", "Step 5 title promises `A7`"),
        ("N-12", "Nit", "plan-level Alternatives rows"),
        ("N-3", "Nit", "three loosely worded citations"),
    ],
    "design": [
        ("M-7", "Major", "sidecar revisions recorded as applied"),
        ("M-6", "Major", "no rendering path on non-`desk` schemas"),
        ("N-1", "Nit", "type check admits constraints (CTE part in N-2)"),
        ("N-3", "Nit", "L166 citations"),
        ("N-22", "Nit", "L645 and L660 contradict"),
        ("M-5", "Nit", "Desktop status detection"),
        ("N-17", "Nit", "preview handler ordering"),
        ("M-1", "Nit", "undeclared naming deviation"),
        ("M-6", "Nit", "contradictory key rule"),
        ("N-18", "Nit", "multi-line TOML"),
        ("N-19", "Nit", "fragile assertion"),
        ("N-18", "Nit", "no undeploy path"),
    ],
}

# One raw finding that was split between two issues. The primary mapping above keeps the raw id; this
# table names the second issue, and the matrix prints it as a "(part)" row.
ALSO = {
    ("zoom-out", 7): ("N-16", "the `G5` check half of the same finding"),
    ("design", 3): ("N-2", "the data-modifying CTE half of the same finding"),
}

# The raw findings that re-raise a settled item, with what settled it. Order: raw id.
SETTLED_DROPS = [
    ("structural-3-3", "round-2 N-5 (`DECLINE`)", "\"Goals & Non-Goals\" header split and heading-less preamble blocks. Declined in round 2 at the same scope."),
    ("style-3-11", "round-2 N-5 (`DECLINE`)", "Rationale repeated across sections. Declined in round 2 at the same scope."),
    ("zoom-out-3-4", "round-2 N-5 (`DECLINE`)", "Duplicated client wrappers across the TUI and Desktop crates. Declined in round 2 at the same scope."),
    ("zoom-out-3-8", "A-25 (`CONTEST`)", "Third copy of the test harness. Contested in round 1 at the same scope."),
    ("zoom-out-3-3 (part)", "A-24 (`CONTEST`)", "Re-plumbing `verify_atelier_revision_forma` through a new helper. Contested in round 1 at the same scope."),
    ("zoom-out-3-9 (part)", "A-26 (`DECLINE`)", "Prompt panel geometry as code-level detail. Declined in round 1 at the same scope."),
    ("structural-3-2 (part)", "A-28 (`CONTEST`)", "The `S-1036` item 3 CLI smoke path against `run_smoke`. Contested in round 1. Recorded as a declared deviation only (M-1)."),
]
