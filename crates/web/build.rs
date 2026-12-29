//! The tiles of Space Exploration come from the private folder `local/`, because the license of the mod does not
//! allow to share parts of it. Without the file, or with TILE_ART_PUBLIC=1, the page is built without them.

use std::path::Path;

fn main() {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/se.json");
    println!("cargo::rerun-if-changed={}", from.display());
    println!("cargo::rerun-if-env-changed=TILE_ART_PUBLIC");
    let public = std::env::var_os("TILE_ART_PUBLIC").is_some();
    let tiles = if public { None } else { std::fs::read_to_string(from).ok() };
    let to = Path::new(&std::env::var_os("OUT_DIR").expect("set by Cargo")).join("se.json");
    std::fs::write(to, tiles.as_deref().unwrap_or("{\"tiles\":[],\"names\":{}}")).expect("OUT_DIR can be written");
}
