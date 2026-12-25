use crate::ir::FormaIR;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AstEntityRow {
    pub entity_name: String,
    pub aggregate_head: bool,
    pub has_temporal_key: bool,
    pub has_ledger: bool,
    pub column_count: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AstColumnRow {
    pub entity_name: String,
    pub column_name: String,
    pub type_kind: String,
    pub type_ref: String,
    pub has_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AstTypeRow {
    pub type_name: String,
    pub type_kind: String,
    pub base_type: String,
    pub detail_summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AstOperationRow {
    pub operation_name: String,
    pub operation_kind: String,
    pub target_entity: String,
    pub mcp_tier: String,
}

/// Deterministic, zero-null derived AST projection snapshot extracted from a validated `FormaIR` (`0547` q1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AstProjectionBundle {
    pub entities: Vec<AstEntityRow>,
    pub columns: Vec<AstColumnRow>,
    pub types: Vec<AstTypeRow>,
    pub operations: Vec<AstOperationRow>,
}

/// Extracts flat, deterministic, zero-null SQL AST projection rows from a validated `FormaIR`.
pub fn extract_ast_projection(ir: &FormaIR) -> AstProjectionBundle {
    let mut entities = Vec::with_capacity(ir.entities.len());
    let mut columns = Vec::new();

    for (entity_name, entity) in &ir.entities {
        entities.push(AstEntityRow {
            entity_name: entity_name.clone(),
            aggregate_head: entity.aggregate_head,
            has_temporal_key: entity.temporal_key.is_some(),
            has_ledger: entity.ledger.is_some(),
            column_count: i32::try_from(entity.columns.len()).unwrap_or(i32::MAX),
        });
        for col in &entity.columns {
            let (type_kind, type_ref) = match col.resolved_type_ref() {
                Ok(crate::ir::FormaTypeRef::Builtin(t)) => ("builtin".to_string(), t),
                Ok(crate::ir::FormaTypeRef::Domain(d)) => ("domain".to_string(), d),
                Ok(crate::ir::FormaTypeRef::Enum(e)) => ("enum".to_string(), e),
                Err(_) => ("builtin".to_string(), "text".to_string()),
            };
            columns.push(AstColumnRow {
                entity_name: entity_name.clone(),
                column_name: col.name.clone(),
                type_kind,
                type_ref,
                has_default: col.default.is_some(),
            });
        }
    }

    let mut types = Vec::with_capacity(ir.domains.len() + ir.enums.len());
    for (domain_name, domain) in &ir.domains {
        types.push(AstTypeRow {
            type_name: domain_name.clone(),
            type_kind: "domain".to_string(),
            base_type: domain.resolved_base_type().to_string(),
            detail_summary: domain.synthesized_check_sql(),
        });
    }
    for (enum_name, enum_def) in &ir.enums {
        types.push(AstTypeRow {
            type_name: enum_name.clone(),
            type_kind: "enum".to_string(),
            base_type: "enum".to_string(),
            detail_summary: enum_def.labels.join(", "),
        });
    }

    let mut operations =
        Vec::with_capacity(ir.queries.len() + ir.commands.len() + ir.events.len() + ir.policies.len());
    for (name, q) in &ir.queries {
        operations.push(AstOperationRow {
            operation_name: name.clone(),
            operation_kind: "query".to_string(),
            target_entity: ir.package.schema.clone(),
            mcp_tier: q.mcp_tier.clone(),
        });
    }
    for (name, c) in &ir.commands {
        operations.push(AstOperationRow {
            operation_name: name.clone(),
            operation_kind: "command".to_string(),
            target_entity: c.entity.clone(),
            mcp_tier: c.mcp_tier.clone(),
        });
    }
    for (name, ev) in &ir.events {
        operations.push(AstOperationRow {
            operation_name: name.clone(),
            operation_kind: "event".to_string(),
            target_entity: ev.entity.clone(),
            mcp_tier: ev.mcp_tier.clone(),
        });
    }
    for (name, p) in &ir.policies {
        operations.push(AstOperationRow {
            operation_name: name.clone(),
            operation_kind: "policy".to_string(),
            target_entity: ir.package.schema.clone(),
            mcp_tier: p.mcp_tier.clone(),
        });
    }

    AstProjectionBundle {
        entities,
        columns,
        types,
        operations,
    }
}
