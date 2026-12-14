#![forbid(unsafe_code)]

use pgaaf_core_axioms::TenantId;

/// Minimal Forma IR contract descriptor anchored to `pgaaf-core-axioms`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaArtifact {
    pub schema_name: String,
    pub target_pg_major: u16,
    pub tenant_scoped: bool,
    pub sample_tenant: Option<TenantId>,
}

impl SchemaArtifact {
    pub fn pg19_tenant_schema(name: impl Into<String>) -> Self {
        Self {
            schema_name: name.into(),
            target_pg_major: 19,
            tenant_scoped: true,
            sample_tenant: None,
        }
    }
}
