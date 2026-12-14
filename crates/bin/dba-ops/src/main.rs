#![forbid(unsafe_code)]

fn main() {
    let artifact = pgaaf_forma::SchemaArtifact::pg19_tenant_schema("desk");
    let _recycle = pgaaf_strata::clean_recycling_method();
    println!("pgaaf-bin-dba-ops ready: schema={}", artifact.schema_name);
}
