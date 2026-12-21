use crate::ir::{
    COMPILER_VERSION, ColumnDef, CommandDef, DomainDef, EntityDef, EnumDef, FormaError, FormaIR,
    ParamDef, QueryDef, SidecarDef,
};
use serde::{Deserialize, Serialize};
use sqlparser::ast::{Expr, SelectItem, SetExpr, Statement};
use sqlparser::dialect::PostgreSqlDialect;
use sqlparser::parser::Parser;
use std::collections::{BTreeMap, BTreeSet};

pub const COMPAT_REPORT_SCHEMA_VERSION: &str = "1.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompatibilityVerdict {
    Compatible,
    ExpandContractRequired,
    Breaking,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RollbackCompatibility {
    Safe,
    FacetHiddenEnumLabels,
    DataLossOrBreaking,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeSeverity {
    NonBreaking,
    ExpandContract,
    Breaking,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeCategory {
    Package,
    Domain,
    Enum,
    Entity,
    Column,
    Extension,
    Sidecar,
    Constraint,
    Index,
    Ledger,
    View,
    Query,
    Command,
    Event,
    Policy,
    ProjectionWriter,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatibilityChange {
    pub code: String,
    pub category: ChangeCategory,
    pub target: String,
    pub severity: ChangeSeverity,
    pub rollback: RollbackCompatibility,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatibilityReport {
    pub schema_version: String,
    pub schema: String,
    pub from_sha256: String,
    pub to_sha256: String,
    pub verdict: CompatibilityVerdict,
    pub rollback_compatibility: RollbackCompatibility,
    pub breaking_count: usize,
    pub expand_contract_count: usize,
    pub non_breaking_count: usize,
    pub changes: Vec<CompatibilityChange>,
}

impl CompatibilityReport {
    pub fn is_breaking(&self) -> bool {
        self.verdict == CompatibilityVerdict::Breaking
    }

    pub fn requires_expand_contract(&self) -> bool {
        self.verdict == CompatibilityVerdict::ExpandContractRequired
    }

    pub fn to_pretty_json(&self) -> Result<String, FormaError> {
        serde_json::to_string_pretty(self)
            .map_err(|e| FormaError::Validation(format!("serialize compatibility report: {e}")))
    }
}

/// Computes a deterministic directional compatibility report comparing `from` to `to` (`ADR-029`, `ADR-032`).
pub fn diff_ir(from: &FormaIR, to: &FormaIR) -> Result<CompatibilityReport, FormaError> {
    let from_sha256 = from.ir_sha256(COMPILER_VERSION)?;
    let to_sha256 = to.ir_sha256(COMPILER_VERSION)?;

    let mut changes = Vec::new();

    if from.package.schema != to.package.schema {
        changes.push(CompatibilityChange {
            code: "schema_changed".to_string(),
            category: ChangeCategory::Package,
            target: format!("{} -> {}", from.package.schema, to.package.schema),
            severity: ChangeSeverity::Breaking,
            rollback: RollbackCompatibility::DataLossOrBreaking,
            detail: format!(
                "target schema changed from `{}` to `{}`",
                from.package.schema, to.package.schema
            ),
        });
    }

    diff_domains(&from.domains, &to.domains, &mut changes);
    diff_enums(&from.enums, &to.enums, &mut changes);
    diff_entities(&from.entities, &to.entities, &mut changes);
    diff_views(from, to, &mut changes);
    diff_queries(&from.queries, &to.queries, &mut changes);
    diff_commands(&from.commands, &to.commands, &mut changes);
    diff_events(from, to, &mut changes);
    diff_policies(from, to, &mut changes);
    diff_projection_writers(from, to, &mut changes);

    changes.sort_by(|a, b| {
        a.category
            .cmp(&b.category)
            .then_with(|| a.target.cmp(&b.target))
            .then_with(|| a.code.cmp(&b.code))
            .then_with(|| a.detail.cmp(&b.detail))
    });

    let breaking_count = changes
        .iter()
        .filter(|c| c.severity == ChangeSeverity::Breaking)
        .count();
    let expand_contract_count = changes
        .iter()
        .filter(|c| c.severity == ChangeSeverity::ExpandContract)
        .count();
    let non_breaking_count = changes
        .iter()
        .filter(|c| c.severity == ChangeSeverity::NonBreaking)
        .count();

    let verdict = if breaking_count > 0 {
        CompatibilityVerdict::Breaking
    } else if expand_contract_count > 0 {
        CompatibilityVerdict::ExpandContractRequired
    } else {
        CompatibilityVerdict::Compatible
    };

    let rollback_compatibility = if changes
        .iter()
        .any(|c| c.rollback == RollbackCompatibility::DataLossOrBreaking)
    {
        RollbackCompatibility::DataLossOrBreaking
    } else if changes
        .iter()
        .any(|c| c.rollback == RollbackCompatibility::FacetHiddenEnumLabels)
    {
        RollbackCompatibility::FacetHiddenEnumLabels
    } else {
        RollbackCompatibility::Safe
    };

    Ok(CompatibilityReport {
        schema_version: COMPAT_REPORT_SCHEMA_VERSION.to_string(),
        schema: to.package.schema.clone(),
        from_sha256,
        to_sha256,
        verdict,
        rollback_compatibility,
        breaking_count,
        expand_contract_count,
        non_breaking_count,
        changes,
    })
}

/// Classifies domain constraint deltas as `(tightened, widened)`.
/// Note (`ADR-032`): regex-to-regex `ascii_pattern` changes fail closed as `tightened` (`Breaking`)
/// because general regex language inclusion is undecidable without a DFA prover; removing a pattern is `widened`.
fn classify_domain_constraint_change(old_d: &DomainDef, new_d: &DomainDef) -> (bool, bool) {
    let mut tightened = (!old_d.trim && new_d.trim)
        || matches!((old_d.min_len, new_d.min_len), (None, Some(_)))
        || matches!((old_d.min_len, new_d.min_len), (Some(a), Some(b)) if b > a)
        || matches!((old_d.max_len, new_d.max_len), (None, Some(_)))
        || matches!((old_d.max_len, new_d.max_len), (Some(a), Some(b)) if b < a)
        || (old_d.ascii_pattern != new_d.ascii_pattern && new_d.ascii_pattern.is_some());

    let mut widened = (old_d.trim && !new_d.trim)
        || matches!((old_d.min_len, new_d.min_len), (Some(_), None))
        || matches!((old_d.min_len, new_d.min_len), (Some(a), Some(b)) if b < a)
        || matches!((old_d.max_len, new_d.max_len), (Some(_), None))
        || matches!((old_d.max_len, new_d.max_len), (Some(a), Some(b)) if b > a)
        || (old_d.ascii_pattern.is_some() && new_d.ascii_pattern.is_none());

    match (old_d.int_range, new_d.int_range) {
        (None, Some(_)) => tightened = true,
        (Some(_), None) => widened = true,
        (Some([omin, omax]), Some([nmin, nmax])) => {
            tightened |= nmin > omin || nmax < omax;
            widened |= nmin < omin || nmax > omax;
        }
        _ => {}
    }

    (tightened, widened)
}

fn diff_domains(
    from: &BTreeMap<String, DomainDef>,
    to: &BTreeMap<String, DomainDef>,
    out: &mut Vec<CompatibilityChange>,
) {
    for name in to.keys() {
        if !from.contains_key(name) {
            out.push(CompatibilityChange {
                code: "domain_added".to_string(),
                category: ChangeCategory::Domain,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added domain `{name}`"),
            });
        }
    }
    for (name, old_d) in from {
        let Some(new_d) = to.get(name) else {
            out.push(CompatibilityChange {
                code: "domain_removed".to_string(),
                category: ChangeCategory::Domain,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed domain `{name}`"),
            });
            continue;
        };
        if old_d == new_d {
            continue;
        }
        if old_d.resolved_base_type() != new_d.resolved_base_type() {
            out.push(CompatibilityChange {
                code: "domain_base_changed".to_string(),
                category: ChangeCategory::Domain,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!(
                    "domain `{name}` base type changed from `{}` to `{}`",
                    old_d.resolved_base_type(),
                    new_d.resolved_base_type()
                ),
            });
            continue;
        }
        let (tightened, widened) = classify_domain_constraint_change(old_d, new_d);
        if tightened {
            out.push(CompatibilityChange {
                code: "domain_constraint_tightened".to_string(),
                category: ChangeCategory::Domain,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!(
                    "domain `{name}` constraint tightened: `{}` -> `{}`",
                    old_d.synthesized_check_sql(),
                    new_d.synthesized_check_sql()
                ),
            });
        } else if widened {
            out.push(CompatibilityChange {
                code: "domain_constraint_widened".to_string(),
                category: ChangeCategory::Domain,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!(
                    "domain `{name}` constraint widened: `{}` -> `{}`",
                    old_d.synthesized_check_sql(),
                    new_d.synthesized_check_sql()
                ),
            });
        }
    }
}

fn diff_enums(
    from: &BTreeMap<String, EnumDef>,
    to: &BTreeMap<String, EnumDef>,
    out: &mut Vec<CompatibilityChange>,
) {
    for name in to.keys() {
        if !from.contains_key(name) {
            out.push(CompatibilityChange {
                code: "enum_added".to_string(),
                category: ChangeCategory::Enum,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added enum `{name}`"),
            });
        }
    }
    for (name, old_e) in from {
        let Some(new_e) = to.get(name) else {
            out.push(CompatibilityChange {
                code: "enum_removed".to_string(),
                category: ChangeCategory::Enum,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed enum `{name}`"),
            });
            continue;
        };
        if old_e.labels == new_e.labels {
            continue;
        }
        let new_set: BTreeSet<&str> = new_e.labels.iter().map(String::as_str).collect();
        let removed: Vec<&str> = old_e
            .labels
            .iter()
            .map(String::as_str)
            .filter(|l| !new_set.contains(l))
            .collect();
        if !removed.is_empty() {
            out.push(CompatibilityChange {
                code: "enum_labels_removed".to_string(),
                category: ChangeCategory::Enum,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("enum `{name}` removed labels: {}", removed.join(", ")),
            });
            continue;
        }
        let old_prefix_matches = new_e.labels.len() >= old_e.labels.len()
            && new_e.labels[..old_e.labels.len()] == old_e.labels[..];
        if !old_prefix_matches {
            out.push(CompatibilityChange {
                code: "enum_labels_reordered".to_string(),
                category: ChangeCategory::Enum,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("enum `{name}` reordered existing labels"),
            });
            continue;
        }
        let added = &new_e.labels[old_e.labels.len()..];
        out.push(CompatibilityChange {
            code: "enum_labels_added".to_string(),
            category: ChangeCategory::Enum,
            target: name.clone(),
            severity: ChangeSeverity::ExpandContract,
            rollback: RollbackCompatibility::FacetHiddenEnumLabels,
            detail: format!(
                "enum `{name}` appended labels requiring Tx 1 55P04 commit: {}",
                added.join(", ")
            ),
        });
    }
}

fn diff_entities(
    from: &BTreeMap<String, EntityDef>,
    to: &BTreeMap<String, EntityDef>,
    out: &mut Vec<CompatibilityChange>,
) {
    for name in to.keys() {
        if !from.contains_key(name) {
            out.push(CompatibilityChange {
                code: "entity_added".to_string(),
                category: ChangeCategory::Entity,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added entity `{name}`"),
            });
        }
    }
    for (name, old_e) in from {
        let Some(new_e) = to.get(name) else {
            out.push(CompatibilityChange {
                code: "entity_removed".to_string(),
                category: ChangeCategory::Entity,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed entity `{name}`"),
            });
            continue;
        };
        if old_e.aggregate_head != new_e.aggregate_head {
            out.push(CompatibilityChange {
                code: "entity_aggregate_head_changed".to_string(),
                category: ChangeCategory::Entity,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!(
                    "entity `{name}` aggregate_head changed from {} to {}",
                    old_e.aggregate_head, new_e.aggregate_head
                ),
            });
        }
        if old_e.read_only_projection != new_e.read_only_projection {
            out.push(CompatibilityChange {
                code: "entity_read_only_projection_changed".to_string(),
                category: ChangeCategory::Entity,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!(
                    "entity `{name}` read_only_projection changed from {} to {}",
                    old_e.read_only_projection, new_e.read_only_projection
                ),
            });
        }
        if old_e.temporal_key != new_e.temporal_key {
            out.push(CompatibilityChange {
                code: "entity_temporal_key_changed".to_string(),
                category: ChangeCategory::Constraint,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("entity `{name}` temporal_key changed"),
            });
        }
        diff_entity_ledger(name, old_e, new_e, out);
        diff_entity_columns(name, old_e, new_e, out);
        diff_entity_sidecars(name, &old_e.sidecars, &new_e.sidecars, &old_e.columns, &new_e.columns, out);
        diff_entity_extensions(name, old_e, new_e, out);
        diff_entity_constraints_and_indexes(name, old_e, new_e, out);
    }
}

fn diff_entity_ledger(
    entity: &str,
    old_e: &EntityDef,
    new_e: &EntityDef,
    out: &mut Vec<CompatibilityChange>,
) {
    match (&old_e.ledger, &new_e.ledger) {
        (None, None) => {}
        (None, Some(l)) => out.push(CompatibilityChange {
            code: "ledger_added".to_string(),
            category: ChangeCategory::Ledger,
            target: format!("{entity}.{}", l.table_name),
            severity: ChangeSeverity::NonBreaking,
            rollback: RollbackCompatibility::Safe,
            detail: format!("added fact ledger `{}` on `{entity}`", l.table_name),
        }),
        (Some(l), None) => out.push(CompatibilityChange {
            code: "ledger_removed".to_string(),
            category: ChangeCategory::Ledger,
            target: format!("{entity}.{}", l.table_name),
            severity: ChangeSeverity::Breaking,
            rollback: RollbackCompatibility::DataLossOrBreaking,
            detail: format!("removed fact ledger `{}` from `{entity}`", l.table_name),
        }),
        (Some(old_l), Some(new_l)) => {
            if old_l.table_name != new_l.table_name
                || old_l.partition_interval != new_l.partition_interval
            {
                out.push(CompatibilityChange {
                    code: "ledger_identity_changed".to_string(),
                    category: ChangeCategory::Ledger,
                    target: entity.to_string(),
                    severity: ChangeSeverity::Breaking,
                    rollback: RollbackCompatibility::DataLossOrBreaking,
                    detail: format!("ledger identity changed on `{entity}`"),
                });
                return;
            }
            let old_parts: BTreeMap<&str, (&str, &str)> = old_l
                .partitions
                .iter()
                .map(|p| (p.suffix.as_str(), (p.from.as_str(), p.to.as_str())))
                .collect();
            let new_parts: BTreeMap<&str, (&str, &str)> = new_l
                .partitions
                .iter()
                .map(|p| (p.suffix.as_str(), (p.from.as_str(), p.to.as_str())))
                .collect();
            for (suffix, bounds) in &new_parts {
                match old_parts.get(suffix) {
                    None => out.push(CompatibilityChange {
                        code: "ledger_partition_added".to_string(),
                        category: ChangeCategory::Ledger,
                        target: format!("{entity}.{}_{suffix}", new_l.table_name),
                        severity: ChangeSeverity::NonBreaking,
                        rollback: RollbackCompatibility::Safe,
                        detail: format!("added ledger partition `{}_{suffix}`", new_l.table_name),
                    }),
                    Some(old_bounds) if old_bounds != bounds => out.push(CompatibilityChange {
                        code: "ledger_partition_bounds_changed".to_string(),
                        category: ChangeCategory::Ledger,
                        target: format!("{entity}.{}_{suffix}", new_l.table_name),
                        severity: ChangeSeverity::Breaking,
                        rollback: RollbackCompatibility::DataLossOrBreaking,
                        detail: format!(
                            "changed bounds on ledger partition `{}_{suffix}`",
                            new_l.table_name
                        ),
                    }),
                    _ => {}
                }
            }
            for suffix in old_parts.keys() {
                if !new_parts.contains_key(suffix) {
                    out.push(CompatibilityChange {
                        code: "ledger_partition_removed".to_string(),
                        category: ChangeCategory::Ledger,
                        target: format!("{entity}.{}_{suffix}", old_l.table_name),
                        severity: ChangeSeverity::Breaking,
                        rollback: RollbackCompatibility::DataLossOrBreaking,
                        detail: format!("removed ledger partition `{}_{suffix}`", old_l.table_name),
                    });
                }
            }
        }
    }
}

fn diff_entity_columns(
    entity: &str,
    old_e: &EntityDef,
    new_e: &EntityDef,
    out: &mut Vec<CompatibilityChange>,
) {
    let old_cols: BTreeMap<&str, &ColumnDef> = old_e
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c))
        .collect();
    let new_cols: BTreeMap<&str, &ColumnDef> = new_e
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c))
        .collect();
    let new_sidecar_attrs: BTreeSet<&str> = new_e
        .sidecars
        .iter()
        .map(|s| s.attribute.as_str())
        .collect();

    for (col_name, new_c) in &new_cols {
        match old_cols.get(col_name) {
            None => {
                if new_sidecar_attrs.contains(col_name) {
                    out.push(CompatibilityChange {
                        code: "column_added_via_sidecar".to_string(),
                        category: ChangeCategory::Column,
                        target: format!("{entity}.{col_name}"),
                        severity: ChangeSeverity::ExpandContract,
                        rollback: RollbackCompatibility::Safe,
                        detail: format!(
                            "added NOT NULL column `{entity}.{col_name}` backed by sidecar migration"
                        ),
                    });
                } else if new_c.default.is_some() || new_c.generated_virtual.is_some() {
                    out.push(CompatibilityChange {
                        code: "column_added_with_default".to_string(),
                        category: ChangeCategory::Column,
                        target: format!("{entity}.{col_name}"),
                        severity: ChangeSeverity::NonBreaking,
                        rollback: RollbackCompatibility::Safe,
                        detail: format!(
                            "added NOT NULL column `{entity}.{col_name}` with static default or virtual expression"
                        ),
                    });
                } else {
                    out.push(CompatibilityChange {
                        code: "column_added_without_default_or_sidecar".to_string(),
                        category: ChangeCategory::Column,
                        target: format!("{entity}.{col_name}"),
                        severity: ChangeSeverity::Breaking,
                        rollback: RollbackCompatibility::DataLossOrBreaking,
                        detail: format!(
                            "added NOT NULL column `{entity}.{col_name}` without static default or migration_staging sidecar (A3)"
                        ),
                    });
                }
            }
            Some(old_c) => {
                if old_c.resolved_type_ref().ok() != new_c.resolved_type_ref().ok() {
                    out.push(CompatibilityChange {
                        code: "column_type_changed".to_string(),
                        category: ChangeCategory::Column,
                        target: format!("{entity}.{col_name}"),
                        severity: ChangeSeverity::Breaking,
                        rollback: RollbackCompatibility::DataLossOrBreaking,
                        detail: format!("column `{entity}.{col_name}` type changed"),
                    });
                }
                if old_c.generated_virtual != new_c.generated_virtual {
                    out.push(CompatibilityChange {
                        code: "column_generated_changed".to_string(),
                        category: ChangeCategory::Column,
                        target: format!("{entity}.{col_name}"),
                        severity: ChangeSeverity::Breaking,
                        rollback: RollbackCompatibility::DataLossOrBreaking,
                        detail: format!("column `{entity}.{col_name}` generated expression changed"),
                    });
                }
                if old_c.default != new_c.default {
                    out.push(CompatibilityChange {
                        code: "column_default_changed".to_string(),
                        category: ChangeCategory::Column,
                        target: format!("{entity}.{col_name}"),
                        severity: ChangeSeverity::NonBreaking,
                        rollback: RollbackCompatibility::Safe,
                        detail: format!("changed default on `{entity}.{col_name}`"),
                    });
                }
                if old_c.check != new_c.check {
                    if old_c.check.is_some() && new_c.check.is_none() {
                        out.push(CompatibilityChange {
                            code: "column_check_removed".to_string(),
                            category: ChangeCategory::Column,
                            target: format!("{entity}.{col_name}"),
                            severity: ChangeSeverity::NonBreaking,
                            rollback: RollbackCompatibility::DataLossOrBreaking,
                            detail: format!("removed CHECK constraint on `{entity}.{col_name}`"),
                        });
                    } else {
                        out.push(CompatibilityChange {
                            code: "column_check_changed".to_string(),
                            category: ChangeCategory::Column,
                            target: format!("{entity}.{col_name}"),
                            severity: ChangeSeverity::Breaking,
                            rollback: RollbackCompatibility::Safe,
                            detail: format!("added or modified CHECK constraint on `{entity}.{col_name}`"),
                        });
                    }
                }
            }
        }
    }

    for col_name in old_cols.keys() {
        if !new_cols.contains_key(col_name) {
            out.push(CompatibilityChange {
                code: "column_removed".to_string(),
                category: ChangeCategory::Column,
                target: format!("{entity}.{col_name}"),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed column `{entity}.{col_name}`"),
            });
        }
    }
}

fn diff_entity_sidecars(
    entity: &str,
    old_sidecars: &[SidecarDef],
    new_sidecars: &[SidecarDef],
    old_columns: &[ColumnDef],
    new_columns: &[ColumnDef],
    out: &mut Vec<CompatibilityChange>,
) {
    let old_map: BTreeMap<&str, &SidecarDef> = old_sidecars.iter().map(|s| (s.attribute.as_str(), s)).collect();
    let new_map: BTreeMap<&str, &SidecarDef> = new_sidecars.iter().map(|s| (s.attribute.as_str(), s)).collect();
    let old_col_names: BTreeSet<&str> = old_columns.iter().map(|c| c.name.as_str()).collect();
    let new_col_map: BTreeMap<&str, &ColumnDef> = new_columns.iter().map(|c| (c.name.as_str(), c)).collect();

    for (attr, new_s) in &new_map {
        match old_map.get(attr) {
            None if old_col_names.contains(attr) => out.push(CompatibilityChange {
                code: "sidecar_collides_with_existing_column".to_string(),
                category: ChangeCategory::Sidecar,
                target: format!("{entity}.{attr}"),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("new sidecar `{entity}__{attr}` collides with existing base column `{entity}.{attr}`"),
            }),
            None => out.push(CompatibilityChange {
                code: "sidecar_added".to_string(),
                category: ChangeCategory::Sidecar,
                target: format!("{entity}.{attr}"),
                severity: ChangeSeverity::ExpandContract,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added migration_staging sidecar `{entity}__{attr}` ({:?})", new_s.convergence),
            }),
            Some(old_s) if old_s != new_s => out.push(CompatibilityChange {
                code: "sidecar_changed".to_string(),
                category: ChangeCategory::Sidecar,
                target: format!("{entity}.{attr}"),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("modified existing sidecar `{entity}__{attr}`"),
            }),
            _ => {}
        }
    }

    for (attr, old_s) in &old_map {
        if new_map.contains_key(attr) {
            continue;
        }
        let Some(new_col) = new_col_map.get(attr) else {
            out.push(CompatibilityChange {
                code: "sidecar_removed".to_string(),
                category: ChangeCategory::Sidecar,
                target: format!("{entity}.{attr}"),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed sidecar `{entity}__{attr}` without base column"),
            });
            continue;
        };
        let (code, severity, rollback, detail) = if old_s.convergence != crate::ir::SidecarConvergence::ShadowSwap {
            (
                "vertical_extension_contraction_unsupported",
                ChangeSeverity::Breaking,
                RollbackCompatibility::DataLossOrBreaking,
                format!("contracting VerticalExtension sidecar `{entity}__{attr}` into a base column requires explicit data transfer"),
            )
        } else if new_col.generated_virtual.is_none()
            && new_col.resolved_pg_type().ok() == Some(old_s.pg_type.as_str())
            && new_col.default.as_deref() == Some(old_s.default.as_str())
            && new_col.check == old_s.check
        {
            (
                "sidecar_contracted",
                ChangeSeverity::NonBreaking,
                RollbackCompatibility::Safe,
                format!("contracted sidecar `{entity}__{attr}` after converging into base table"),
            )
        } else {
            (
                "sidecar_contraction_mismatch",
                ChangeSeverity::Breaking,
                RollbackCompatibility::DataLossOrBreaking,
                format!("contracted column `{entity}.{attr}` does not match baseline ShadowSwap sidecar type/default/check"),
            )
        };
        out.push(CompatibilityChange {
            code: code.to_string(),
            category: ChangeCategory::Sidecar,
            target: format!("{entity}.{attr}"),
            severity,
            rollback,
            detail,
        });
    }
}

fn diff_entity_extensions(
    entity: &str,
    old_e: &EntityDef,
    new_e: &EntityDef,
    out: &mut Vec<CompatibilityChange>,
) {
    let old_map: BTreeMap<&str, _> = old_e
        .extensions
        .iter()
        .map(|e| (e.table_name.as_str(), e))
        .collect();
    let new_map: BTreeMap<&str, _> = new_e
        .extensions
        .iter()
        .map(|e| (e.table_name.as_str(), e))
        .collect();

    for (tbl, new_ext) in &new_map {
        match old_map.get(tbl) {
            None => out.push(CompatibilityChange {
                code: "extension_added".to_string(),
                category: ChangeCategory::Extension,
                target: format!("{entity}.{tbl}"),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added optional 0..1 extension table `{tbl}` on `{entity}`"),
            }),
            Some(old_ext) if old_ext != new_ext => out.push(CompatibilityChange {
                code: "extension_changed".to_string(),
                category: ChangeCategory::Extension,
                target: format!("{entity}.{tbl}"),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("modified optional extension table `{tbl}` on `{entity}`"),
            }),
            _ => {}
        }
    }
    for tbl in old_map.keys() {
        if !new_map.contains_key(tbl) {
            out.push(CompatibilityChange {
                code: "extension_removed".to_string(),
                category: ChangeCategory::Extension,
                target: format!("{entity}.{tbl}"),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed optional extension table `{tbl}` from `{entity}`"),
            });
        }
    }
}

fn diff_entity_constraints_and_indexes(
    entity: &str,
    old_e: &EntityDef,
    new_e: &EntityDef,
    out: &mut Vec<CompatibilityChange>,
) {
    // Foreign keys
    for fk in &new_e.foreign_keys {
        if !old_e.foreign_keys.contains(fk) {
            out.push(CompatibilityChange {
                code: "foreign_key_added".to_string(),
                category: ChangeCategory::Constraint,
                target: format!("{entity} -> {}", fk.references_entity),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!(
                    "added foreign key on `{entity}({})` referencing `{}`",
                    fk.columns.join(", "),
                    fk.references_entity
                ),
            });
        }
    }
    for fk in &old_e.foreign_keys {
        if !new_e.foreign_keys.contains(fk) {
            out.push(CompatibilityChange {
                code: "foreign_key_removed".to_string(),
                category: ChangeCategory::Constraint,
                target: format!("{entity} -> {}", fk.references_entity),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!(
                    "removed foreign key on `{entity}({})` referencing `{}`",
                    fk.columns.join(", "),
                    fk.references_entity
                ),
            });
        }
    }

    // Temporal foreign keys
    for fk in &new_e.temporal_foreign_keys {
        if !old_e.temporal_foreign_keys.contains(fk) {
            out.push(CompatibilityChange {
                code: "temporal_foreign_key_added".to_string(),
                category: ChangeCategory::Constraint,
                target: format!("{entity} -> {}", fk.references_entity),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!(
                    "added PERIOD foreign key on `{entity}` referencing `{}`",
                    fk.references_entity
                ),
            });
        }
    }
    for fk in &old_e.temporal_foreign_keys {
        if !new_e.temporal_foreign_keys.contains(fk) {
            out.push(CompatibilityChange {
                code: "temporal_foreign_key_removed".to_string(),
                category: ChangeCategory::Constraint,
                target: format!("{entity} -> {}", fk.references_entity),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!(
                    "removed PERIOD foreign key on `{entity}` referencing `{}`",
                    fk.references_entity
                ),
            });
        }
    }

    // Unique constraints
    for uq in &new_e.unique_constraints {
        if !old_e.unique_constraints.contains(uq) {
            out.push(CompatibilityChange {
                code: "unique_constraint_added".to_string(),
                category: ChangeCategory::Constraint,
                target: format!("{entity}({})", uq.columns.join(",")),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!(
                    "added UNIQUE constraint on `{entity}({})`",
                    uq.columns.join(", ")
                ),
            });
        }
    }
    for uq in &old_e.unique_constraints {
        if !new_e.unique_constraints.contains(uq) {
            out.push(CompatibilityChange {
                code: "unique_constraint_removed".to_string(),
                category: ChangeCategory::Constraint,
                target: format!("{entity}({})", uq.columns.join(",")),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!(
                    "removed UNIQUE constraint on `{entity}({})`",
                    uq.columns.join(", ")
                ),
            });
        }
    }

    // Check constraints
    for ck in &new_e.check_constraints {
        if !old_e.check_constraints.contains(ck) {
            out.push(CompatibilityChange {
                code: "check_constraint_added".to_string(),
                category: ChangeCategory::Constraint,
                target: format!("{entity}.{}", ck.name),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added CHECK constraint `{}` on `{entity}`", ck.name),
            });
        }
    }
    for ck in &old_e.check_constraints {
        if !new_e.check_constraints.contains(ck) {
            out.push(CompatibilityChange {
                code: "check_constraint_removed".to_string(),
                category: ChangeCategory::Constraint,
                target: format!("{entity}.{}", ck.name),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed CHECK constraint `{}` on `{entity}`", ck.name),
            });
        }
    }

    // Indexes
    let old_idx: BTreeMap<&str, _> = old_e.indexes.iter().map(|i| (i.name.as_str(), i)).collect();
    let new_idx: BTreeMap<&str, _> = new_e.indexes.iter().map(|i| (i.name.as_str(), i)).collect();
    for (idx_name, new_i) in &new_idx {
        match old_idx.get(idx_name) {
            None => out.push(CompatibilityChange {
                code: "index_added".to_string(),
                category: ChangeCategory::Index,
                target: format!("{entity}.{idx_name}"),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added index `{idx_name}` on `{entity}`"),
            }),
            Some(old_i) if old_i != new_i => out.push(CompatibilityChange {
                code: "index_changed".to_string(),
                category: ChangeCategory::Index,
                target: format!("{entity}.{idx_name}"),
                severity: ChangeSeverity::ExpandContract,
                rollback: RollbackCompatibility::Safe,
                detail: format!("modified index definition `{idx_name}` on `{entity}`"),
            }),
            _ => {}
        }
    }
    for idx_name in old_idx.keys() {
        if !new_idx.contains_key(idx_name) {
            out.push(CompatibilityChange {
                code: "index_removed".to_string(),
                category: ChangeCategory::Index,
                target: format!("{entity}.{idx_name}"),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("removed index `{idx_name}` from `{entity}`"),
            });
        }
    }
}

fn collect_set_expr_branches(
    set_expr: &SetExpr,
    out: &mut Vec<Vec<(String, String)>>,
) -> Option<()> {
    match set_expr {
        SetExpr::SetOperation { left, right, .. } => {
            collect_set_expr_branches(left, out)?;
            collect_set_expr_branches(right, out)
        }
        SetExpr::Select(sel) => {
            let mut cols = Vec::with_capacity(sel.projection.len());
            for item in &sel.projection {
                let (name, expr_str) = match item {
                    SelectItem::ExprWithAlias { expr, alias } => (alias.value.to_ascii_lowercase(), expr.to_string().to_ascii_lowercase()),
                    SelectItem::UnnamedExpr(expr @ Expr::Identifier(id)) => (id.value.to_ascii_lowercase(), expr.to_string().to_ascii_lowercase()),
                    SelectItem::UnnamedExpr(expr @ Expr::CompoundIdentifier(ids)) => (ids.last()?.value.to_ascii_lowercase(), expr.to_string().to_ascii_lowercase()),
                    _ => return None,
                };
                cols.push((name, expr_str));
            }
            out.push(cols);
            Some(())
        }
        _ => None,
    }
}

fn extract_view_branches(sql_body: &str) -> Option<Vec<Vec<(String, String)>>> {
    let stmts = Parser::parse_sql(&PostgreSqlDialect {}, sql_body).ok()?;
    if stmts.len() != 1 {
        return None;
    }
    let Statement::Query(query) = &stmts[0] else {
        return None;
    };
    let mut branches = Vec::new();
    collect_set_expr_branches(query.body.as_ref(), &mut branches)?;
    Some(branches)
}

fn diff_views(from: &FormaIR, to: &FormaIR, out: &mut Vec<CompatibilityChange>) {
    for name in to.views.keys() {
        if !from.views.contains_key(name) {
            out.push(CompatibilityChange {
                code: "view_added".to_string(),
                category: ChangeCategory::View,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added view `{name}`"),
            });
        }
    }
    for (name, old_v) in &from.views {
        let Some(new_v) = to.views.get(name) else {
            out.push(CompatibilityChange {
                code: "view_removed".to_string(),
                category: ChangeCategory::View,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed view `{name}`"),
            });
            continue;
        };
        if old_v.sql_body.trim() != new_v.sql_body.trim() {
            let compatible_shape = match (
                extract_view_branches(&old_v.sql_body),
                extract_view_branches(&new_v.sql_body),
            ) {
                (Some(old_b), Some(new_b)) if old_b.len() == new_b.len() => {
                    old_b.iter().zip(new_b.iter()).all(|(ob, nb)| {
                        nb.len() >= ob.len() && ob.iter().zip(nb.iter()).all(|(o, n)| o == n)
                    })
                }
                _ => false,
            };
            if compatible_shape {
                out.push(CompatibilityChange {
                    code: "view_body_changed".to_string(),
                    category: ChangeCategory::View,
                    target: name.clone(),
                    severity: ChangeSeverity::NonBreaking,
                    rollback: RollbackCompatibility::Safe,
                    detail: format!("updated SQL definition of view `{name}`"),
                });
            } else {
                out.push(CompatibilityChange {
                    code: "view_output_columns_changed".to_string(),
                    category: ChangeCategory::View,
                    target: name.clone(),
                    severity: ChangeSeverity::Breaking,
                    rollback: RollbackCompatibility::DataLossOrBreaking,
                    detail: format!(
                        "view `{name}` changed, removed, or could not prove preserved output column contract (incompatible with CREATE OR REPLACE VIEW)"
                    ),
                });
            }
        }
    }
}

fn params_are_backward_compatible(old: &[ParamDef], new: &[ParamDef]) -> bool {
    if new.len() < old.len() {
        return false;
    }
    for (o, n) in old.iter().zip(new.iter()) {
        if o.name != n.name
            || o.resolved_type_ref().ok() != n.resolved_type_ref().ok()
            || o.nullable != n.nullable
        {
            return false;
        }
        // Removing a default on an existing parameter breaks callers omitting it.
        if o.default.is_some() && n.default.is_none() {
            return false;
        }
    }
    // Any newly appended trailing parameter must carry a default.
    new[old.len()..].iter().all(|p| p.default.is_some())
}

fn roles_tightened(old_roles: &[String], new_roles: &[String]) -> bool {
    if old_roles.is_empty() {
        return !new_roles.is_empty();
    }
    if new_roles.is_empty() {
        return false;
    }
    let new_set: BTreeSet<&str> = new_roles.iter().map(String::as_str).collect();
    old_roles.iter().any(|r| !new_set.contains(r.as_str()))
}

fn diff_queries(
    from: &BTreeMap<String, QueryDef>,
    to: &BTreeMap<String, QueryDef>,
    out: &mut Vec<CompatibilityChange>,
) {
    for name in to.keys() {
        if !from.contains_key(name) {
            out.push(CompatibilityChange {
                code: "query_added".to_string(),
                category: ChangeCategory::Query,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added query `{name}`"),
            });
        }
    }
    for (name, old_q) in from {
        let Some(new_q) = to.get(name) else {
            out.push(CompatibilityChange {
                code: "query_removed".to_string(),
                category: ChangeCategory::Query,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed query `{name}`"),
            });
            continue;
        };
        if !params_are_backward_compatible(&old_q.params, &new_q.params) {
            out.push(CompatibilityChange {
                code: "query_params_changed".to_string(),
                category: ChangeCategory::Query,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("incompatible parameter signature change on query `{name}`"),
            });
        } else if old_q.params != new_q.params {
            let detail = if new_q.params.len() > old_q.params.len() {
                format!("appended defaulted parameter(s) to query `{name}`")
            } else {
                format!("updated parameter default(s) on query `{name}`")
            };
            out.push(CompatibilityChange {
                code: "query_params_extended".to_string(),
                category: ChangeCategory::Query,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail,
            });
        }
        if !old_q.resource_key_columns.is_empty()
            && old_q.resource_key_columns != new_q.resource_key_columns
        {
            out.push(CompatibilityChange {
                code: "query_resource_keys_changed".to_string(),
                category: ChangeCategory::Query,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed or changed MCP resource_key_columns on query `{name}`"),
            });
        } else if old_q.resource_key_columns.is_empty() && !new_q.resource_key_columns.is_empty() {
            out.push(CompatibilityChange {
                code: "query_resource_keys_added".to_string(),
                category: ChangeCategory::Query,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added MCP resource_key_columns on query `{name}`"),
            });
        }
        if old_q.returns != new_q.returns {
            out.push(CompatibilityChange {
                code: "query_returns_changed".to_string(),
                category: ChangeCategory::Query,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!(
                    "changed RETURNS TABLE signature on query `{name}` (PG SQLSTATE 42P13)"
                ),
            });
        }
        if roles_tightened(&old_q.required_roles, &new_q.required_roles) {
            out.push(CompatibilityChange {
                code: "query_roles_tightened".to_string(),
                category: ChangeCategory::Query,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("tightened required_roles on query `{name}`"),
            });
        }
        if old_q.sql_body.trim() != new_q.sql_body.trim()
            || old_q.summary != new_q.summary
            || old_q.mcp_tier != new_q.mcp_tier
            || old_q.surface_visibility != new_q.surface_visibility
        {
            out.push(CompatibilityChange {
                code: "query_updated".to_string(),
                category: ChangeCategory::Query,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("updated body or contract metadata on query `{name}`"),
            });
        }
    }
}

fn diff_commands(
    from: &BTreeMap<String, CommandDef>,
    to: &BTreeMap<String, CommandDef>,
    out: &mut Vec<CompatibilityChange>,
) {
    for name in to.keys() {
        if !from.contains_key(name) {
            out.push(CompatibilityChange {
                code: "command_added".to_string(),
                category: ChangeCategory::Command,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added command `{name}`"),
            });
        }
    }
    for (name, old_c) in from {
        let Some(new_c) = to.get(name) else {
            out.push(CompatibilityChange {
                code: "command_removed".to_string(),
                category: ChangeCategory::Command,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed command `{name}`"),
            });
            continue;
        };
        if old_c.entity != new_c.entity || old_c.kind != new_c.kind {
            out.push(CompatibilityChange {
                code: "command_target_changed".to_string(),
                category: ChangeCategory::Command,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("changed entity or kind on command `{name}`"),
            });
        }
        if old_c.idempotent && !new_c.idempotent {
            out.push(CompatibilityChange {
                code: "command_idempotency_weakened".to_string(),
                category: ChangeCategory::Command,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("command `{name}` changed idempotent from true to false"),
            });
        }
        if !params_are_backward_compatible(&old_c.params, &new_c.params) {
            out.push(CompatibilityChange {
                code: "command_params_changed".to_string(),
                category: ChangeCategory::Command,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("incompatible parameter signature change on command `{name}`"),
            });
        } else if old_c.params != new_c.params {
            let detail = if new_c.params.len() > old_c.params.len() {
                format!("appended defaulted parameter(s) to command `{name}`")
            } else {
                format!("updated parameter default(s) on command `{name}`")
            };
            out.push(CompatibilityChange {
                code: "command_params_extended".to_string(),
                category: ChangeCategory::Command,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail,
            });
        }
        if roles_tightened(&old_c.required_roles, &new_c.required_roles) {
            out.push(CompatibilityChange {
                code: "command_roles_tightened".to_string(),
                category: ChangeCategory::Command,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("tightened required_roles on command `{name}`"),
            });
        }
        if old_c.summary != new_c.summary
            || old_c.mcp_tier != new_c.mcp_tier
            || old_c.surface_visibility != new_c.surface_visibility
            || old_c.task_event != new_c.task_event
            || old_c.set_columns != new_c.set_columns
            || old_c.extension_mutation != new_c.extension_mutation
            || old_c.dag_guard != new_c.dag_guard
        {
            out.push(CompatibilityChange {
                code: "command_updated".to_string(),
                category: ChangeCategory::Command,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("updated behavior or contract metadata on command `{name}`"),
            });
        }
    }
}

fn diff_events(from: &FormaIR, to: &FormaIR, out: &mut Vec<CompatibilityChange>) {
    for name in to.events.keys() {
        if !from.events.contains_key(name) {
            out.push(CompatibilityChange {
                code: "event_added".to_string(),
                category: ChangeCategory::Event,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added event `{name}`"),
            });
        }
    }
    for (name, old_ev) in &from.events {
        let Some(new_ev) = to.events.get(name) else {
            out.push(CompatibilityChange {
                code: "event_removed".to_string(),
                category: ChangeCategory::Event,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed event `{name}`"),
            });
            continue;
        };
        if old_ev.entity != new_ev.entity {
            out.push(CompatibilityChange {
                code: "event_entity_changed".to_string(),
                category: ChangeCategory::Event,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("changed entity on event `{name}`"),
            });
            continue;
        }
        let tightened = roles_tightened(&old_ev.required_roles, &new_ev.required_roles);
        if tightened {
            out.push(CompatibilityChange {
                code: "event_roles_tightened".to_string(),
                category: ChangeCategory::Event,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("tightened required_roles on event `{name}`"),
            });
        }
        if old_ev.summary != new_ev.summary
            || old_ev.mcp_tier != new_ev.mcp_tier
            || old_ev.surface_visibility != new_ev.surface_visibility
            || (!tightened && old_ev.required_roles != new_ev.required_roles)
        {
            out.push(CompatibilityChange {
                code: "event_updated".to_string(),
                category: ChangeCategory::Event,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("updated metadata on event `{name}`"),
            });
        }
    }
}

fn diff_policies(from: &FormaIR, to: &FormaIR, out: &mut Vec<CompatibilityChange>) {
    for name in to.policies.keys() {
        if !from.policies.contains_key(name) {
            out.push(CompatibilityChange {
                code: "policy_added".to_string(),
                category: ChangeCategory::Policy,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added policy `{name}`"),
            });
        }
    }
    for (name, old_p) in &from.policies {
        let Some(new_p) = to.policies.get(name) else {
            out.push(CompatibilityChange {
                code: "policy_removed".to_string(),
                category: ChangeCategory::Policy,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed policy `{name}`"),
            });
            continue;
        };
        let tightened = roles_tightened(&old_p.required_roles, &new_p.required_roles);
        if tightened {
            out.push(CompatibilityChange {
                code: "policy_roles_tightened".to_string(),
                category: ChangeCategory::Policy,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("tightened required_roles on policy `{name}`"),
            });
        }
        if old_p.summary != new_p.summary
            || old_p.mcp_tier != new_p.mcp_tier
            || old_p.surface_visibility != new_p.surface_visibility
            || (!tightened && old_p.required_roles != new_p.required_roles)
        {
            out.push(CompatibilityChange {
                code: "policy_updated".to_string(),
                category: ChangeCategory::Policy,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("updated policy `{name}`"),
            });
        }
    }
}

fn diff_projection_writers(from: &FormaIR, to: &FormaIR, out: &mut Vec<CompatibilityChange>) {
    for name in to.projection_writers.keys() {
        if !from.projection_writers.contains_key(name) {
            out.push(CompatibilityChange {
                code: "projection_writer_added".to_string(),
                category: ChangeCategory::ProjectionWriter,
                target: name.clone(),
                severity: ChangeSeverity::NonBreaking,
                rollback: RollbackCompatibility::Safe,
                detail: format!("added projection writer `{name}`"),
            });
        }
    }
    for (name, old_w) in &from.projection_writers {
        let Some(new_w) = to.projection_writers.get(name) else {
            out.push(CompatibilityChange {
                code: "projection_writer_removed".to_string(),
                category: ChangeCategory::ProjectionWriter,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("removed projection writer `{name}`"),
            });
            continue;
        };
        if old_w != new_w {
            out.push(CompatibilityChange {
                code: "projection_writer_changed".to_string(),
                category: ChangeCategory::ProjectionWriter,
                target: name.clone(),
                severity: ChangeSeverity::Breaking,
                rollback: RollbackCompatibility::DataLossOrBreaking,
                detail: format!("changed projection writer `{name}` signature or targets"),
            });
        }
    }
}

