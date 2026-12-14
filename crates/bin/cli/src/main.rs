#![forbid(unsafe_code)]

fn main() {
    let surfaces = [
        pgaaf_surface_cli::surface_id(),
        pgaaf_surface_tui::surface_id(),
    ];
    println!("pgaaf-bin-cli ready: surfaces={surfaces:?}");
}
