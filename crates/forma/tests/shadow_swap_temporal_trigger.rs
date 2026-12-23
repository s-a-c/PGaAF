use pgaaf_forma::ir::{SidecarConvergence, SidecarDef};
use pgaaf_forma::{FormaIR, plan_upgrade};
use std::path::Path;

#[test]
fn shadow_swap_on_temporal_entity_reinstalls_maintain_and_quota_trigger() {
    let manifest_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../forma/ledgerdesk/forma.toml");
    let from_ir = FormaIR::load_from_manifest(&manifest_path).expect("load ledgerdesk forma IR");
    let mut to_ir = from_ir.clone();
    let entity = to_ir
        .entities
        .get_mut("resource_reservation")
        .expect("ledgerdesk has temporal entity resource_reservation");
    assert!(entity.temporal_key.is_some());
    entity.sidecars.push(SidecarDef {
        attribute: "notes".to_string(),
        pg_type: "text".to_string(),
        default: "''".to_string(),
        check: None,
        convergence: SidecarConvergence::ShadowSwap,
        live_in_base: false,
    });

    let plan = plan_upgrade(&from_ir, &to_ir).expect("plan temporal ShadowSwap upgrade");
    let combined_sql: String = plan
        .tx2_forward_units
        .iter()
        .map(|u| u.sql.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    assert!(
        combined_sql.contains("GRANT MAINTAIN ON TABLE desk.resource_reservation__next_"),
        "ShadowSwap must restore table-level MAINTAIN grant:\n{combined_sql}"
    );
    assert!(
        combined_sql.contains("CREATE TRIGGER trg_resource_reservation_enforce_quota"),
        "ShadowSwap must reinstall temporal quota trigger:\n{combined_sql}"
    );
    assert!(
        combined_sql.contains("EXECUTE FUNCTION runtime.trg_enforce_temporal_insert_quota()"),
        "ShadowSwap trigger must call runtime.trg_enforce_temporal_insert_quota():\n{combined_sql}"
    );
}
