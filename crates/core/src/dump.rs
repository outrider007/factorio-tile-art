//! Finds the tiles a player can place in `data-raw-dump.json`, which the game writes with `factorio --dump-data`.

use std::collections::{BTreeMap, HashSet};

use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Serialize};

use serde_json::Value;

use crate::Error;

/// A tile a blueprint can hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tile {
    /// Name of the tile in the blueprint.
    pub name: String,
    /// The item that places it.
    pub item: String,
    /// Color on the map.
    pub color: [u8; 3],
    /// The mod it comes from, as far as its icon tells.
    pub source: String,
    /// It lies on ordinary ground, as concrete does. Such tiles can be together in one blueprint.
    #[serde(default)]
    pub ground: bool,
    /// Rough color in the game when it is known; the color on the map is mostly darker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<[u8; 3]>,
}

impl Tile {
    pub fn looks(&self) -> [u8; 3] {
        self.look.unwrap_or(self.color.map(|c| c.saturating_add(40)))
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Color {
    List(Vec<f32>),
    Named {
        #[serde(default)]
        r: f32,
        #[serde(default)]
        g: f32,
        #[serde(default)]
        b: f32,
    },
}

impl Color {
    fn rgb(&self) -> [u8; 3] {
        let c = match self {
            Color::List(v) => [0, 1, 2].map(|i| v.get(i).copied().unwrap_or(0.0)),
            Color::Named { r, g, b } => [*r, *g, *b],
        };
        // the game accepts both 0 to 1 and 0 to 255
        let scale = if c.iter().any(|v| *v > 1.0) { 1.0 } else { 255.0 };
        c.map(|v| (v * scale).round().clamp(0.0, 255.0) as u8)
    }
}

/// The parts of prototypes that matter here; everything else is skipped while reading.
#[derive(Deserialize)]
struct RawTile {
    map_color: Option<Color>,
    minable: Option<IgnoredAny>,
    placeable_by: Option<OneOrMany>,
    next_direction: Option<String>,
    frozen_variant: Option<String>,
}

#[derive(Deserialize)]
struct RawItem {
    place_as_tile: Option<PlaceAsTile>,
    icon: Option<String>,
    icons: Option<Icons>,
}

#[derive(Deserialize)]
struct PlaceAsTile {
    result: String,
    #[serde(default)]
    condition: Value,
    #[serde(default)]
    tile_condition: Value,
    #[serde(default)]
    invert: bool,
}

impl PlaceAsTile {
    /// The only thing in the way is water.
    fn on_ground(&self) -> bool {
        let layer = |name: &str| self.condition["layers"][name] == true;
        let anywhere = self.tile_condition.as_array().is_none_or(Vec::is_empty);
        anywhere && !self.invert && layer("water_tile") && !layer("ground_tile")
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Icons {
    List(Vec<Icon>),
    Other(IgnoredAny),
}

#[derive(Deserialize)]
struct Icon {
    icon: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(ItemToPlace),
    Many(Vec<ItemToPlace>),
    // an empty Lua table is written as {}
    Other(IgnoredAny),
}

#[derive(Deserialize)]
struct ItemToPlace {
    item: String,
}

struct Placed {
    tile: String,
    item: String,
    source: String,
    ground: bool,
}

#[derive(Default)]
struct Raw {
    tiles: BTreeMap<String, RawTile>,
    placed: Vec<Placed>,
}

impl<'de> Deserialize<'de> for Raw {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Categories;
        impl<'de> Visitor<'de> for Categories {
            type Value = Raw;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("the data of the game")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Raw, A::Error> {
                // kinds of items; other kinds cannot place tiles and may be shaped differently
                const ITEMS: &[&str] = &[
                    "item",
                    "item-with-entity-data",
                    "item-with-label",
                    "item-with-tags",
                    "item-with-inventory",
                    "capsule",
                    "tool",
                    "module",
                    "rail-planner",
                    "ammo",
                    "gun",
                    "armor",
                    "repair-tool",
                    "space-platform-starter-pack",
                ];
                let mut raw = Raw::default();
                while let Some(category) = map.next_key::<String>()? {
                    if category == "tile" {
                        raw.tiles = map.next_value()?;
                    } else if ITEMS.contains(&category.as_str()) {
                        let items: BTreeMap<String, RawItem> = map.next_value()?;
                        for (name, item) in items {
                            if let Some(place) = &item.place_as_tile {
                                raw.placed.push(Placed {
                                    tile: place.result.clone(),
                                    source: origin(&item),
                                    ground: place.on_ground(),
                                    item: name,
                                });
                            }
                        }
                    } else {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
                Ok(raw)
            }
        }
        d.deserialize_map(Categories)
    }
}

/// "__Krastorio2Assets__/icons/x.png" comes from Krastorio2Assets.
fn origin(item: &RawItem) -> String {
    let path = match (&item.icon, &item.icons) {
        (Some(path), _) => Some(path.as_str()),
        (None, Some(Icons::List(l))) => l.iter().find_map(|i| i.icon.as_deref()),
        _ => None,
    };
    path.and_then(|p| p.strip_prefix("__")?.split_once("__")).map_or(String::new(), |(m, _)| m.to_string())
}

pub fn tiles(json: &[u8]) -> Result<Vec<Tile>, Error> {
    let raw: Raw = serde_json::from_slice(json).map_err(|e| Error::Dump(e.to_string()))?;
    if raw.tiles.is_empty() {
        return Err(Error::Dump("there are no tiles, is this data-raw-dump.json?".into()));
    }
    let frozen: HashSet<&str> = raw.tiles.values().filter_map(|t| t.frozen_variant.as_deref()).collect();
    let mut found: BTreeMap<&str, Tile> = BTreeMap::new();
    let mut add = |name: &str, item: &str, source: &str, ground: bool| {
        // frozen kinds appear by themselves on Aquilo, nobody places them
        if let Some((name, t)) = raw.tiles.get_key_value(name).filter(|(n, _)| !frozen.contains(n.as_str())) {
            found.entry(name).or_insert_with(|| Tile {
                name: name.clone(),
                item: item.into(),
                color: t.map_color.as_ref().map_or([0; 3], Color::rgb),
                source: source.into(),
                ground,
                look: None,
            });
        }
    };
    for p in &raw.placed {
        // the item places the first direction, the player turns it to the next ones
        let mut next = Some(p.tile.as_str());
        for _ in 0..8 {
            let Some(name) = next else { break };
            add(name, &p.item, &p.source, p.ground);
            next = raw.tiles.get(name).and_then(|t| t.next_direction.as_deref());
        }
    }
    for (name, t) in raw.tiles.iter().filter(|(_, t)| t.minable.is_some()) {
        let item = match &t.placeable_by {
            Some(OneOrMany::One(i)) => Some(&i.item),
            Some(OneOrMany::Many(l)) => l.first().map(|i| &i.item),
            _ => None,
        };
        if let Some(item) = item {
            let p = raw.placed.iter().find(|p| p.item == *item);
            add(name, item, p.map_or("", |p| &p.source), p.is_some_and(|p| p.ground));
        }
    }
    Ok(found.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = r#"{
        "ammo-category": {"x": {"icons": 5}},
        "item": {
            "path": {"place_as_tile": {"result": "path", "condition": {"layers": {"water_tile": true}}}, "icon": "__base__/graphics/path.png"},
            "stripes": {"place_as_tile": {"result": "stripes-left"}, "icons": [{"icon": "__My-Mod__/a.png"}]},
            "fill": {"place_as_tile": {"result": "blue", "condition": {"layers": {"water_tile": true}}, "tile_condition": ["water"]}},
            "plate": {"icon": "__base__/x.png", "icons": {}}
        },
        "tile": {
            "grass": {"map_color": [1, 2, 3]},
            "path": {"map_color": {"r": 86, "g": 82, "b": 74}, "minable": {}, "frozen_variant": "frozen-path"},
            "frozen-path": {"minable": {}, "placeable_by": {"item": "path", "count": 1}},
            "stripes-left": {"map_color": [0.5, 0, 1], "minable": {}, "next_direction": "stripes-right"},
            "stripes-right": {"minable": {}, "next_direction": "stripes-left", "placeable_by": [{"item": "stripes"}]},
            "odd": {"minable": {}, "placeable_by": {}},
            "blue": {"minable": {}, "placeable_by": {"item": "path", "count": 1}}
        }
    }"#;

    #[test]
    fn finds_placeable_tiles() {
        let t = tiles(DUMP.as_bytes()).unwrap();
        let names: Vec<_> = t.iter().map(|t| (t.name.as_str(), t.item.as_str(), t.source.as_str())).collect();
        assert_eq!(
            names,
            [
                ("blue", "fill", ""),
                ("path", "path", "base"),
                ("stripes-left", "stripes", "My-Mod"),
                ("stripes-right", "stripes", "My-Mod"),
            ]
        );
        assert_eq!(t.iter().map(|t| t.ground).collect::<Vec<_>>(), [false, true, false, false]);
        assert_eq!(t[1].color, [86, 82, 74]);
        assert_eq!(t[2].color, [128, 0, 255]);
    }

    #[test]
    fn other_files_are_refused() {
        assert!(tiles(b"{}").is_err());
        assert!(tiles(b"not json").is_err());
    }
}
