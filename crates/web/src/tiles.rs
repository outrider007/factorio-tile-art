//! The tiles to choose from: sets that come with the page and those the user added from their own game.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tile_art_core::Params;
use tile_art_core::dump::Tile;
use tile_art_core::params::{Pin, TileColor};
use tile_art_core::sets::{self, Set};

use crate::app::{Doc, Lang};

/// The core numbers tiles with one byte, two values have a special meaning.
const MOST: usize = 254;

#[derive(Clone, PartialEq)]
pub struct Catalog {
    pub sets: Vec<Set>,
    /// Sets from the user's game or from a blueprint.
    pub own: Vec<Set>,
    tints: Vec<Tile>,
    names: BTreeMap<String, [String; 2]>,
}

/// The file `local/se.json`, see build.rs.
#[derive(Default, Deserialize)]
struct Private {
    tiles: Vec<Tile>,
    names: BTreeMap<String, [String; 2]>,
}

/// A color of the picture with the tile that the user chose for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NamedPin {
    pub color: [u8; 3],
    /// None leaves the place empty.
    pub tile: Option<String>,
}

pub fn distance(a: [u8; 3], b: [u8; 3]) -> u32 {
    (0..3).map(|i| u32::from(a[i].abs_diff(b[i])).pow(2)).sum()
}

impl Catalog {
    pub fn new(own: Vec<Set>) -> Self {
        let se: Private = serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/se.json"))).unwrap_or_default();
        let mut names = sets::names();
        names.extend(se.names);
        Self { sets: sets::all(&se.tiles), own, tints: sets::color_coding(), names }
    }

    pub fn all(&self) -> impl Iterator<Item = &Set> {
        self.sets.iter().chain(&self.own)
    }

    pub fn set(&self, id: &str) -> &Set {
        self.all().find(|s| s.id == id).unwrap_or(&self.sets[0])
    }

    pub fn is_tint(&self, name: &str) -> bool {
        self.tints.iter().any(|t| t.name == name)
    }

    /// All tiles of the chosen set.
    pub fn tiles(&self, d: &Doc) -> Vec<Tile> {
        let mut tiles = self.set(&d.set).tiles.clone();
        if d.tint {
            let more: Vec<Tile> =
                self.tints.iter().filter(|t| !tiles.iter().any(|o| o.name == t.name)).cloned().collect();
            tiles.extend(more);
        }
        tiles
    }

    /// The tiles that the numbers in the grid mean: one, or all that can lie together.
    pub fn list(&self, d: &Doc) -> Vec<Tile> {
        let mut tiles = self.tiles(d);
        if d.multi {
            if tiles.iter().any(|t| t.ground) {
                tiles.retain(|t| t.ground);
            }
            tiles.truncate(MOST);
        } else {
            let first = &self.set(&d.set).first;
            let i = tiles.iter().position(|t| t.name == d.tile).or_else(|| tiles.iter().position(|t| t.name == *first));
            tiles = vec![tiles.swap_remove(i.unwrap_or(0))];
        }
        tiles
    }

    pub fn label(&self, lang: Lang, name: &str) -> String {
        if let Some([en, cs]) = self.names.get(name) {
            return if lang == Lang::Cs { cs } else { en }.clone();
        }
        // a tile of another mod: "my-red-floor" reads as "My red floor"
        let text = name.replace(['-', '_'], " ");
        let mut rest = text.chars();
        rest.next().map_or_else(String::new, |c| c.to_uppercase().chain(rest).collect())
    }

    /// How a tile looks that is maybe not in the chosen set.
    pub fn looks(&self, name: &str) -> [u8; 3] {
        let known = self.all().flat_map(|s| &s.tiles).chain(&self.tints).find(|t| t.name == name);
        known.map_or([128; 3], Tile::looks)
    }

    /// Adds a set, replacing the one with the same id.
    pub fn add(&mut self, set: Set) {
        self.own.retain(|s| s.id != set.id);
        self.own.push(set);
    }

    /// Finds or makes a set with these tiles and returns its id and whether Color Coding is needed.
    pub fn set_with(&mut self, current: &str, names: &[String]) -> (String, bool) {
        let alone = names.len() < 2;
        let mut order: Vec<&Set> = self.all().collect();
        order.sort_by_key(|s| s.id != current);
        for tint in [false, true] {
            for set in &order {
                let more = if tint { &self.tints[..] } else { &[] };
                if names.iter().all(|n| set.tiles.iter().chain(more).any(|t| t.name == *n && (alone || t.ground))) {
                    return (set.id.clone(), tint);
                }
            }
        }
        // the tiles were in one blueprint, so they can lie together
        let tiles = names.iter().map(|n| Tile {
            name: n.clone(),
            item: self.all().flat_map(|s| &s.tiles).find(|t| t.name == *n).map_or(n, |t| &t.item).clone(),
            color: self.looks(n),
            source: String::new(),
            ground: true,
            look: Some(self.looks(n)),
        });
        let set = Set {
            id: "blueprint".into(),
            name_en: "Tiles of the blueprint".into(),
            name_cs: "Dlaždice z plánu".into(),
            first: names[0].clone(),
            tiles: tiles.collect(),
        };
        self.add(set);
        ("blueprint".into(), false)
    }
}

/// The settings for the core, with the tiles and the manual choices of colors.
pub fn compose(params: &Params, d: &Doc, list: &[Tile]) -> Params {
    let mut p = params.clone();
    if let Some(c) = &mut p.colors {
        c.tiles = list.iter().map(|t| TileColor { color: t.looks(), on: !d.off.contains(&t.name) }).collect();
        c.pins = d
            .pins
            .iter()
            .filter_map(|pin| {
                let tile = match &pin.tile {
                    None => 0,
                    Some(name) => list.iter().position(|t| t.name == *name)? as u8 + 1,
                };
                Some(Pin { color: pin.color, tile })
            })
            .collect();
    }
    p
}

/// Families for the swatches: "concrete" with "concrete-red", hazard stripes together and so on.
pub fn families(list: &[Tile], lang: Lang) -> Vec<(String, Vec<Tile>)> {
    let family = |t: &Tile| -> String {
        let two = |cs: &str, en: &str| if lang == Lang::Cs { cs } else { en }.to_string();
        match t.name.as_str() {
            n if n.contains("hazard") => two("Výstražné", "Hazard"),
            n if n.starts_with("stone-path") => two("Kámen", "Stone"),
            n if n.starts_with("refined-concrete") => two("Vyztužený", "Refined"),
            n if n.starts_with("concrete") => two("Beton", "Concrete"),
            n if n.starts_with("kr-") => two("Pláty K2", "K2 plates"),
            _ if t.source.is_empty() => two("Ostatní", "Other"),
            _ => t.source.clone(),
        }
    };
    let mut rows: Vec<(String, Vec<Tile>)> = vec![];
    for t in list {
        let name = family(t);
        match rows.iter_mut().find(|r| r.0 == name) {
            Some(row) => row.1.push(t.clone()),
            None => rows.push((name, vec![t.clone()])),
        }
    }
    rows.sort_by_key(|r| r.1.len());
    rows
}
