//! The tiles that come with the program. Tiles of other mods are read from a dump of the game (`dump`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::dump::Tile;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Set {
    pub id: String,
    pub name_en: String,
    pub name_cs: String,
    /// The tile that suits the best for one-tile pictures.
    pub first: String,
    pub tiles: Vec<Tile>,
}

fn read(json: &str) -> Vec<Tile> {
    serde_json::from_str(json).expect("checked by a test")
}

pub fn base() -> Vec<Tile> {
    read(include_str!("../../../data/tiles/base.json"))
}

/// Colored tiles of the mod Color Coding, they can be added to any set.
pub fn color_coding() -> Vec<Tile> {
    read(include_str!("../../../data/tiles/color-coding.json"))
}

fn set(id: &str, [en, cs]: [&str; 2], first: &str, parts: &[&[Tile]]) -> Set {
    Set { id: id.into(), name_en: en.into(), name_cs: cs.into(), first: first.into(), tiles: parts.concat() }
}

/// `se` are the tiles of Space Exploration. The license of the mod does not allow to share parts of it, so they are
/// not in the repository and public builds pass an empty list. The first one suits ships the best.
pub fn all(se: &[Tile]) -> Vec<Set> {
    let age = read(include_str!("../../../data/tiles/space-age.json"));
    let k2 = read(include_str!("../../../data/tiles/krastorio2.json"));
    let base = base();
    let (platform, plate) = ("space-platform-foundation", "kr-black-reinforced-plate");
    let mut sets = vec![
        set("base", ["Base game", "Základní hra"], "concrete", &[&base]),
        set("space-age", ["Space Age"; 2], platform, &[&age, &base]),
        set("k2", ["Krastorio 2"; 2], plate, &[&k2, &base]),
        set("k2-space-age", ["Krastorio 2 + Space Age"; 2], platform, &[&k2, &age, &base]),
    ];
    if let Some(floor) = se.first().map(|t| t.name.as_str()) {
        sets.push(set("se", ["Space Exploration"; 2], floor, &[se, &base]));
        sets.push(set("k2-se", ["Krastorio 2 + Space Exploration"; 2], floor, &[se, &k2, &base]));
    }
    sets
}

/// English and Czech names of the tiles that come with the program.
pub fn names() -> BTreeMap<String, [String; 2]> {
    serde_json::from_str(include_str!("../../../data/tiles/names.json")).expect("checked by a test")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_tiles_are_complete() {
        assert_eq!((base().len(), color_coding().len()), (8, 36));
        let names = names();
        for set in all(&[]) {
            assert!(set.tiles.iter().any(|t| t.name == set.first), "{}", set.id);
            assert!(set.tiles.iter().filter(|t| t.ground).count() >= 7, "{}", set.id);
            for (i, t) in set.tiles.iter().enumerate() {
                assert!(names.contains_key(&t.name), "{} has no name", t.name);
                assert!(!set.tiles[..i].iter().any(|o| o.name == t.name), "{} is twice in {}", t.name, set.id);
            }
        }
        assert!(color_coding().iter().all(|t| t.ground && t.look.is_some() && names.contains_key(&t.name)));
        assert!(!base().iter().find(|t| t.name == "landfill").unwrap().ground);
    }
}
