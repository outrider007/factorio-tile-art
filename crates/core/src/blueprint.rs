//! Writes the blueprint string: "0", then base64 of zlib of JSON.
//! The JSON is written straight into the compressor, a million tiles would otherwise take tens of megabytes.

use std::io::{Read, Write};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use base64::write::EncoderStringWriter;
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::dump::Tile;
use crate::engine::Grid;
use crate::{Error, MAX_SIDE};

/// Factorio 2.0.0. Newer versions of the game, 2.1 included, accept it.
const VERSION: u64 = 2 << 48;

/// Limits for blueprints that are read, so that a strange string cannot take all memory.
const MAX_JSON: u64 = 400_000_000;
const MAX_AREA: i64 = 25_000_000;

#[derive(Debug, Clone)]
pub struct BlueprintOptions {
    pub label: String,
    /// Longest side of one blueprint. A larger picture becomes a book of parts that snap to a common grid.
    pub part: u32,
    /// 0 (fast) to 9 (small)
    pub level: u32,
}

impl Default for BlueprintOptions {
    fn default() -> Self {
        Self { label: "Tile art".into(), part: MAX_SIDE, level: 6 }
    }
}

/// `tiles[n - 1]` is the tile for the cells with the value n.
pub fn encode(grid: &Grid, tiles: &[Tile], o: &BlueprintOptions) -> Result<String, Error> {
    if o.part == 0 || o.part > MAX_SIDE {
        return Err(Error::Blueprint(format!("a part must have 1 to {MAX_SIDE} tiles")));
    }
    if grid.cells.iter().all(|c| *c == 0) {
        return Err(Error::Blueprint("there are no tiles".into()));
    }
    if grid.cells.iter().any(|c| *c as usize > tiles.len()) {
        return Err(Error::Blueprint("a tile is missing in the selection".into()));
    }
    let mut out = ZlibEncoder::new(EncoderStringWriter::new(&STANDARD), Compression::new(o.level.min(9)));
    let write = |out: &mut dyn Write| -> std::io::Result<()> {
        let part = o.part as usize;
        if grid.w <= part && grid.h <= part {
            return one(out, grid, tiles, (0, 0, grid.w, grid.h), &o.label, None);
        }
        write!(out, r#"{{"blueprint_book":{{"item":"blueprint-book","label":{},"blueprints":["#, quote(&o.label))?;
        let mut index = 0;
        for (r, y) in (0..grid.h).step_by(part).enumerate() {
            for (c, x) in (0..grid.w).step_by(part).enumerate() {
                let area = (x, y, part.min(grid.w - x), part.min(grid.h - y));
                if rows(grid, area).all(|(_, row)| row.iter().all(|c| *c == 0)) {
                    continue;
                }
                if index > 0 {
                    out.write_all(b",")?;
                }
                write!(out, r#"{{"index":{index},"#)?;
                one(out, grid, tiles, area, &format!("r{} c{}", r + 1, c + 1), Some(part))?;
                index += 1;
            }
        }
        write!(out, r#"],"active_index":0,"version":{VERSION}}}}}"#)
    };
    let fail = |e: std::io::Error| Error::Blueprint(e.to_string());
    write(&mut out).map_err(fail)?;
    Ok(format!("0{}", out.finish().map_err(fail)?.into_inner()))
}

fn rows(grid: &Grid, (x, y, w, h): (usize, usize, usize, usize)) -> impl Iterator<Item = (usize, &[u8])> {
    (0..h).map(move |r| (r, &grid.cells[(y + r) * grid.w + x..(y + r) * grid.w + x + w]))
}

fn quote(s: &str) -> String {
    serde_json::Value::from(s).to_string()
}

/// One blueprint. In a book (`snap`) the opening brace is already written.
fn one(
    out: &mut dyn Write,
    grid: &Grid,
    tiles: &[Tile],
    area: (usize, usize, usize, usize),
    label: &str,
    snap: Option<usize>,
) -> std::io::Result<()> {
    if snap.is_none() {
        out.write_all(b"{")?;
    }
    let icon = rows(grid, area).flat_map(|(_, r)| r).find(|c| **c != 0).map_or(0, |c| *c as usize - 1);
    write!(
        out,
        r#""blueprint":{{"item":"blueprint","label":{},"icons":[{{"signal":{{"name":{}}},"index":1}}],"#,
        quote(label),
        quote(&tiles[icon].item)
    )?;
    if let Some(n) = snap {
        write!(out, r#""snap-to-grid":{{"x":{n},"y":{n}}},"absolute-snapping":true,"#)?;
    }
    out.write_all(br#""tiles":["#)?;
    let names: Vec<String> = tiles.iter().map(|t| format!(r#"}},"name":{}}}"#, quote(&t.name))).collect();
    // one buffer per row, writing small pieces into the compressor is slow
    let mut line = Vec::new();
    let mut first = true;
    for (y, row) in rows(grid, area) {
        line.clear();
        for (x, c) in row.iter().enumerate().filter(|(_, c)| **c != 0) {
            if !first {
                line.push(b',');
            }
            first = false;
            line.extend_from_slice(br#"{"position":{"x":"#);
            number(&mut line, x);
            line.extend_from_slice(br#","y":"#);
            number(&mut line, y);
            line.extend_from_slice(names[*c as usize - 1].as_bytes());
        }
        out.write_all(&line)?;
    }
    write!(out, r#"],"version":{VERSION}}}}}"#)
}

fn number(out: &mut Vec<u8>, n: usize) {
    if n >= 10 {
        number(out, n / 10);
    }
    out.push(b'0' + (n % 10) as u8);
}

/// Tiles read from a blueprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub grid: Grid,
    /// `names[n - 1]` is the tile of the cells with the value n.
    pub names: Vec<String>,
    /// Buildings in the blueprint, which are left out.
    pub buildings: usize,
}

#[derive(Deserialize)]
struct Text {
    blueprint: Option<Part>,
    blueprint_book: Option<Book>,
}

#[derive(Deserialize)]
struct Book {
    #[serde(default)]
    blueprints: Vec<Text>,
}

#[derive(Deserialize)]
struct Part {
    #[serde(default)]
    label: String,
    #[serde(default)]
    tiles: Vec<Placed>,
    #[serde(default)]
    entities: Vec<IgnoredAny>,
    #[serde(rename = "snap-to-grid")]
    snap: Option<Position>,
}

#[derive(Deserialize)]
struct Placed {
    name: String,
    position: Position,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
struct Position {
    x: f64,
    y: f64,
}

impl Part {
    /// Where a part of our own books lies, from its label "r1 c2" and the size of the grid.
    fn corner(&self) -> Option<(i64, i64)> {
        let (r, c) = self.label.strip_prefix('r')?.split_once(" c")?;
        let (r, c): (i64, i64) = (r.parse().ok()?, c.parse().ok()?);
        let n = self.snap.filter(|s| s.x == s.y && s.x >= 1.0)?.x as i64;
        let limit = 1..=i64::from(MAX_SIDE);
        (limit.contains(&r) && limit.contains(&c) && limit.contains(&n)).then_some(((c - 1) * n, (r - 1) * n))
    }
}

/// Reads the tiles of a blueprint. Of a book it reads all parts of one picture, or the first blueprint with tiles.
pub fn decode(text: &str) -> Result<Decoded, Error> {
    let fail = |e: &str| Error::Blueprint(e.into());
    let packed = text.trim().strip_prefix('0').ok_or_else(|| fail("this is not a blueprint string"))?;
    let packed = STANDARD.decode(packed).map_err(|_| fail("the string is damaged or incomplete"))?;
    // a small string can unpack to gigabytes
    let mut json = Vec::new();
    ZlibDecoder::new(&packed[..])
        .take(MAX_JSON)
        .read_to_end(&mut json)
        .map_err(|_| fail("the string is damaged or incomplete"))?;
    let text: Text = serde_json::from_slice(&json).map_err(|e| Error::Blueprint(e.to_string()))?;
    let parts: Vec<Part> = match (text.blueprint, text.blueprint_book) {
        (Some(b), _) => vec![b],
        (None, Some(book)) => {
            let mut parts: Vec<Part> =
                book.blueprints.into_iter().filter_map(|b| b.blueprint).filter(|b| !b.tiles.is_empty()).collect();
            if !parts.iter().all(|p| p.corner().is_some() && p.snap == parts[0].snap) {
                parts.truncate(1);
            }
            parts
        }
        _ => return Err(fail("there is no blueprint in the string")),
    };
    let whole = parts.len() > 1;
    let mut names: Vec<String> = Vec::new();
    let mut found: Vec<(i64, i64, u8)> = Vec::new();
    for p in &parts {
        let (dx, dy) = if whole { p.corner().unwrap_or_default() } else { (0, 0) };
        for t in &p.tiles {
            let n = match names.iter().position(|n| *n == t.name) {
                Some(n) => n,
                None if names.len() < 254 => {
                    names.push(t.name.clone());
                    names.len() - 1
                }
                None => return Err(fail("there are too many kinds of tiles")),
            };
            found.push((
                (t.position.x.floor() as i64).saturating_add(dx),
                (t.position.y.floor() as i64).saturating_add(dy),
                n as u8 + 1,
            ));
        }
    }
    if found.is_empty() {
        return Err(fail("there are no tiles in the blueprint"));
    }
    let range = |pick: fn(&(i64, i64, u8)) -> i64| {
        let (a, b) = found.iter().map(pick).fold((i64::MAX, i64::MIN), |(a, b), v| (a.min(v), b.max(v)));
        (a, b.saturating_sub(a).saturating_add(1))
    };
    let ((x0, w), (y0, h)) = (range(|t| t.0), range(|t| t.1));
    let side = i64::from(MAX_SIDE);
    if w > side || h > side || w * h > MAX_AREA {
        return Err(fail("the blueprint is too large"));
    }
    let (w, h) = (w as usize, h as usize);
    let mut cells = vec![0; w * h];
    for (x, y, n) in found {
        cells[(y - y0) as usize * w + (x - x0) as usize] = n;
    }
    let buildings = parts.iter().map(|p| p.entities.len()).sum();
    Ok(Decoded { grid: Grid { w, h, cells }, names, buildings })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile() -> Tile {
        Tile {
            name: "stone-path".into(),
            item: "stone-brick".into(),
            color: [86, 82, 74],
            source: "base".into(),
            ground: true,
            look: None,
        }
    }

    fn json(s: &str) -> serde_json::Value {
        let packed = STANDARD.decode(s.strip_prefix('0').unwrap()).unwrap();
        let mut text = String::new();
        ZlibDecoder::new(&packed[..]).read_to_string(&mut text).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn single_blueprint() {
        let g = Grid { w: 12, h: 2, cells: (0..24).map(|i| u8::from(i == 1 || i == 23)).collect() };
        let o = BlueprintOptions { label: "a \"b\" ř".into(), ..Default::default() };
        let v = json(&encode(&g, &[tile()], &o).unwrap());
        let b = &v["blueprint"];
        assert_eq!(b["label"], "a \"b\" ř");
        assert_eq!(b["icons"][0]["signal"]["name"], "stone-brick");
        assert_eq!(
            b["tiles"],
            serde_json::json!([
                {"position": {"x": 1, "y": 0}, "name": "stone-path"},
                {"position": {"x": 11, "y": 1}, "name": "stone-path"}
            ])
        );
        assert!(b.get("snap-to-grid").is_none());
    }

    #[test]
    fn book_skips_empty_parts() {
        let mut g = Grid { w: 5, h: 3, cells: vec![0; 15] };
        g.cells[0] = 1;
        g.cells[14] = 1;
        let v = json(&encode(&g, &[tile()], &BlueprintOptions { part: 2, ..Default::default() }).unwrap());
        let parts = v["blueprint_book"]["blueprints"].as_array().unwrap();
        let labels: Vec<_> = parts.iter().map(|p| p["blueprint"]["label"].as_str().unwrap()).collect();
        assert_eq!(labels, ["r1 c1", "r2 c3"]);
        assert_eq!(parts[1]["index"], 1);
        assert_eq!(parts[1]["blueprint"]["absolute-snapping"], true);
        assert_eq!(parts[1]["blueprint"]["tiles"][0]["position"], serde_json::json!({"x": 0, "y": 0}));
    }

    #[test]
    fn refuses_nonsense() {
        let empty = Grid { w: 2, h: 1, cells: vec![0, 0] };
        assert!(encode(&empty, &[tile()], &Default::default()).is_err());
        let unknown = Grid { w: 1, h: 1, cells: vec![2] };
        assert!(encode(&unknown, &[tile()], &Default::default()).is_err());
    }

    #[test]
    fn reads_its_own_blueprints_and_books() {
        let other = Tile { name: "concrete".into(), ..tile() };
        let mut g = Grid { w: 7, h: 5, cells: (0..35).map(|i| (i * 7 % 5 % 3) as u8).collect() };
        // the first cell decides the order of the names
        g.cells[0] = 1;
        for part in [100, 3] {
            let o = BlueprintOptions { part, ..Default::default() };
            let d = decode(&encode(&g, &[tile(), other.clone()], &o).unwrap()).unwrap();
            assert_eq!((d.grid, d.names, d.buildings), (g.clone(), vec!["stone-path".into(), "concrete".into()], 0));
        }
    }

    fn pack(json: &str) -> String {
        let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
        z.write_all(json.as_bytes()).unwrap();
        format!("0{}\n", STANDARD.encode(z.finish().unwrap()))
    }

    #[test]
    fn reads_foreign_blueprints() {
        let d = decode(&pack(
            r#"{"blueprint":{"entities":[{"name":"x"}],"tiles":[{"name":"b","position":{"x":-3,"y":2}},
                {"name":"a","position":{"x":-1.5,"y":3}}],"version":1}}"#,
        ))
        .unwrap();
        assert_eq!((d.grid.w, d.grid.h, d.grid.cells, d.buildings), (2, 2, vec![1, 0, 0, 2], 1));
        for bad in [
            "",
            "0",
            "0abc",
            "hello",
            &pack("{}"),
            &pack(r#"{"blueprint":{}}"#),
            &pack(r#"{"blueprint_book":{"blueprints":[]}}"#),
            &pack(
                r#"{"blueprint":{"tiles":[{"name":"a","position":{"x":0,"y":0}},{"name":"a","position":{"x":1e300,"y":-1e300}}]}}"#,
            ),
        ] {
            assert!(decode(bad).is_err(), "{bad}");
        }
    }
}
