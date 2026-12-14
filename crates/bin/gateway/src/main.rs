#![forbid(unsafe_code)]

use pgaaf_decision_ledgerdesk::CreateWorkItem;

fn main() {
    let surfaces = [
        pgaaf_surface_http::surface_id(),
        pgaaf_surface_mcp::surface_id(),
        pgaaf_surface_web::surface_id(),
        pgaaf_surface_a2ui::surface_id(),
        pgaaf_surface_rex::surface_id(),
    ];
    let _pool_cfg = pgaaf_strata::clean_pool_config(16);
    let _handler = std::any::type_name::<CreateWorkItem>();
    println!("pgaaf-bin-gateway ready: surfaces={surfaces:?}");
}
