//! Manual drawing. It is a layer over the generated grid, so sliders can still change what lies under it.
//! Every change is a `Command`: plain data, the same for the mouse and later for MCP.

use serde::{Deserialize, Serialize};

use crate::engine::Grid;
use crate::raster::Area;
use crate::{Error, MAX_SIDE};

/// A cell of the layer where nothing was drawn and the generated tile shows through.
pub const KEEP: u8 = 255;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layer {
    pub w: usize,
    pub h: usize,
    /// The tiles that the numbers in `cells` mean, from 1.
    pub names: Vec<String>,
    /// Row by row: `KEEP`, 0 for an erased place, or a tile.
    #[serde(with = "packed")]
    pub cells: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pen {
    /// `KEEP` brings the generated tile back, 0 erases.
    pub tile: u8,
    pub size: u32,
    pub mirror_x: bool,
    pub mirror_y: bool,
}

pub type Point = (i32, i32);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    Line {
        from: Point,
        to: Point,
        pen: Pen,
    },
    Rect {
        from: Point,
        to: Point,
        full: bool,
        pen: Pen,
    },
    Ellipse {
        from: Point,
        to: Point,
        full: bool,
        pen: Pen,
    },
    /// Changes the connected place of equal tiles.
    Fill {
        at: Point,
        tile: u8,
    },
    Paint {
        area: Area,
        tile: u8,
    },
    /// Mirrors left and right, or top and bottom when `vertical`.
    Flip {
        area: Area,
        vertical: bool,
    },
    /// Turns clockwise by 90 degrees around the middle.
    Turn {
        area: Area,
    },
    /// Empty places of the area do not erase what lies under the new position.
    Move {
        area: Area,
        to: Point,
        copy: bool,
    },
}

impl Layer {
    pub fn new(w: usize, h: usize, names: &[String]) -> Self {
        Self { w, h, names: names.to_vec(), cells: vec![KEEP; w * h] }
    }

    /// Checks a layer that comes from a file.
    pub fn check(&self) -> Result<(), Error> {
        let side = 1..=MAX_SIDE as usize;
        let known = |c: &u8| *c == KEEP || *c as usize <= self.names.len();
        if side.contains(&self.w)
            && side.contains(&self.h)
            && self.cells.len() == self.w * self.h
            && self.names.len() < KEEP as usize
            && self.cells.iter().all(known)
        {
            Ok(())
        } else {
            Err(Error::Params("the drawing is damaged".into()))
        }
    }

    pub fn is_empty(&self) -> bool {
        self.cells.iter().all(|c| *c == KEEP)
    }

    /// The same drawing for another size and list of tiles. Tiles that are not in the list stay behind it.
    pub fn fit(&self, w: usize, h: usize, names: &[String]) -> Self {
        let mut all = names.to_vec();
        let mut to = [KEEP; 256];
        to[0] = 0;
        for (i, name) in self.names.iter().enumerate() {
            let at = all.iter().position(|n| n == name).or_else(|| {
                (all.len() + 1 < KEEP as usize).then(|| {
                    all.push(name.clone());
                    all.len() - 1
                })
            });
            to[i + 1] = at.map_or(KEEP, |a| a as u8 + 1);
        }
        let mut cells = Vec::with_capacity(w * h);
        self.each_scaled(w, h, |c| cells.push(to[c as usize]));
        Self { w, h, names: all, cells }
    }

    fn each_scaled(&self, w: usize, h: usize, mut f: impl FnMut(u8)) {
        if (w, h) == (self.w, self.h) {
            return self.cells.iter().for_each(|c| f(*c));
        }
        let columns: Vec<usize> = (0..w).map(|x| (2 * x + 1) * self.w / (2 * w)).collect();
        for y in 0..h {
            let row = &self.cells[(2 * y + 1) * self.h / (2 * h) * self.w..][..self.w];
            columns.iter().for_each(|x| f(row[*x]));
        }
    }

    /// The drawing over the generated grid. `map[n]` is the tile that is shown for the tile n of the layer.
    pub fn over(&self, generated: &Grid, map: &[u8]) -> Grid {
        let mut cells = generated.cells.clone();
        let mut at = cells.iter_mut();
        self.each_scaled(generated.w, generated.h, |c| {
            if let Some(cell) = at.next()
                && c != KEEP
            {
                *cell = map.get(c as usize).copied().unwrap_or(0);
            }
        });
        Grid { w: generated.w, h: generated.h, cells }
    }

    /// Draws. `shown` is the whole picture as it looks now, with the same size and numbers of tiles as the layer.
    /// Returns where the area is after `Turn` and `Move`.
    pub fn apply(&mut self, shown: &Grid, command: &Command) -> Option<Area> {
        debug_assert_eq!((self.w, self.h), (shown.w, shown.h));
        match command {
            Command::Line { from, to, pen } => self.line(near(*from), near(*to), pen),
            Command::Rect { from, to, full, pen } => self.shape(near(*from), near(*to), *full, pen, false),
            Command::Ellipse { from, to, full, pen } => self.shape(near(*from), near(*to), *full, pen, true),
            Command::Fill { at, tile } => self.fill(shown, *at, *tile),
            Command::Paint { area, tile } => {
                let (x, y, w, h) = self.inside(*area)?;
                (y..y + h).for_each(|r| self.cells[r * self.w + x..][..w].fill(*tile));
            }
            Command::Flip { area, vertical } => {
                let (x, y, w, h) = self.inside(*area)?;
                for j in 0..h {
                    for i in 0..w {
                        let (a, b) = if *vertical { (i, h - 1 - j) } else { (w - 1 - i, j) };
                        self.cells[(y + j) * self.w + x + i] = shown.cells[(y + b) * self.w + x + a];
                    }
                }
            }
            Command::Turn { area } => {
                let from = self.inside(*area)?;
                let (x, y, w, h) = from;
                let left = (x as i32 + (w as i32 - h as i32) / 2, y as i32 + (h as i32 - w as i32) / 2);
                let to = self.place(left, h.min(self.w), w.min(self.h));
                self.erase(from);
                for j in 0..to.3 {
                    for i in 0..to.2 {
                        let tile = shown.cells[(y + h - 1 - i) * self.w + x + j];
                        if tile != 0 {
                            self.cells[(to.1 + j) * self.w + to.0 + i] = tile;
                        }
                    }
                }
                return Some(to);
            }
            Command::Move { area, to, copy } => {
                let from = self.inside(*area)?;
                let to = self.place(*to, from.2, from.3);
                if !copy {
                    self.erase(from);
                }
                for j in 0..from.3 {
                    for i in 0..from.2 {
                        let tile = shown.cells[(from.1 + j) * self.w + from.0 + i];
                        if tile != 0 {
                            self.cells[(to.1 + j) * self.w + to.0 + i] = tile;
                        }
                    }
                }
                return Some(to);
            }
        }
        None
    }

    fn inside(&self, (x, y, w, h): Area) -> Option<Area> {
        let (x, y) = (x.min(self.w), y.min(self.h));
        let (w, h) = (w.min(self.w - x), h.min(self.h - y));
        (w > 0 && h > 0).then_some((x, y, w, h))
    }

    /// Keeps an area of this size in the grid.
    fn place(&self, (x, y): Point, w: usize, h: usize) -> Area {
        let fit = |v: i32, room: usize| (v.max(0) as usize).min(room);
        (fit(x, self.w - w), fit(y, self.h - h), w, h)
    }

    fn erase(&mut self, (x, y, w, h): Area) {
        (y..y + h).for_each(|r| self.cells[r * self.w + x..][..w].fill(0));
    }

    fn dot(&mut self, x: i32, y: i32, p: &Pen) {
        let size = p.size.clamp(1, 200) as i32;
        let (w, h) = (self.w as i32, self.h as i32);
        let start = (size - 1) / 2;
        for j in 0..size {
            for i in 0..size {
                // larger brushes are round
                let (dx, dy) = (2 * i - size + 1, 2 * j - size + 1);
                if size > 2 && dx * dx + dy * dy > size * size {
                    continue;
                }
                let (a, b) = (x - start + i, y - start + j);
                for (a, b, on) in [
                    (a, b, true),
                    (w - 1 - a, b, p.mirror_x),
                    (a, h - 1 - b, p.mirror_y),
                    (w - 1 - a, h - 1 - b, p.mirror_x && p.mirror_y),
                ] {
                    if on && (0..w).contains(&a) && (0..h).contains(&b) {
                        self.cells[(b * w + a) as usize] = p.tile;
                    }
                }
            }
        }
    }

    fn line(&mut self, (mut x, mut y): Point, to: Point, p: &Pen) {
        let (dx, dy) = ((to.0 - x).abs(), -(to.1 - y).abs());
        let (sx, sy) = ((to.0 - x).signum(), (to.1 - y).signum());
        let mut error = dx + dy;
        loop {
            self.dot(x, y, p);
            if (x, y) == to {
                return;
            }
            let twice = 2 * error;
            if twice >= dy {
                error += dy;
                x += sx;
            }
            if twice <= dx {
                error += dx;
                y += sy;
            }
        }
    }

    fn shape(&mut self, a: Point, b: Point, full: bool, p: &Pen, round: bool) {
        let (x0, x1, y0, y1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        let (rx, ry) = (f64::from(x1 - x0 + 1), f64::from(y1 - y0 + 1));
        let inside = |x: i32, y: i32| {
            (x0..=x1).contains(&x)
                && (y0..=y1).contains(&y)
                && (!round
                    || (f64::from(2 * x - x0 - x1) / rx).powi(2) + (f64::from(2 * y - y0 - y1) / ry).powi(2) <= 1.0)
        };
        // nothing outside of the grid can reach it from further than the brush
        let reach = p.size.min(200) as i32;
        for y in y0.max(-reach)..=y1.min(self.h as i32 + reach) {
            for x in x0.max(-reach)..=x1.min(self.w as i32 + reach) {
                let edge = || !(inside(x - 1, y) && inside(x + 1, y) && inside(x, y - 1) && inside(x, y + 1));
                if inside(x, y) && (full || edge()) {
                    self.dot(x, y, p);
                }
            }
        }
    }

    fn fill(&mut self, shown: &Grid, (x, y): Point, tile: u8) {
        let (w, h) = (self.w, self.h);
        if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
            return;
        }
        let start = y as usize * w + x as usize;
        let was = shown.cells[start];
        let mut seen = vec![false; w * h];
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(i) = stack.pop() {
            self.cells[i] = tile;
            for n in crate::mask::neighbors(i, w, h) {
                if !seen[n] && shown.cells[n] == was {
                    seen[n] = true;
                    stack.push(n);
                }
            }
        }
    }
}

/// Points far away from any grid would only waste time.
fn near((x, y): Point) -> Point {
    let far = 2 * MAX_SIDE as i32;
    (x.clamp(-far, far), y.clamp(-far, far))
}

/// Cells in a project file: base64 of zlib, long runs take almost no space.
mod packed {
    use std::io::{Read, Write};

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(cells: &[u8], s: S) -> Result<S::Ok, S::Error> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(cells)
            .and_then(|()| z.finish())
            .map_or_else(|e| Err(serde::ser::Error::custom(e)), |bytes| s.serialize_str(&STANDARD.encode(bytes)))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let bytes = STANDARD.decode(String::deserialize(d)?).map_err(D::Error::custom)?;
        let mut cells = Vec::new();
        let most = u64::from(crate::MAX_SIDE).pow(2);
        flate2::read::ZlibDecoder::new(&bytes[..]).take(most).read_to_end(&mut cells).map_err(D::Error::custom)?;
        Ok(cells)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PEN: Pen = Pen { tile: 1, size: 1, mirror_x: false, mirror_y: false };

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    fn grid(rows: &[&str]) -> Grid {
        let cells = rows.concat().bytes().map(|b| if b == b'.' { 0 } else { b - b'0' }).collect();
        Grid { w: rows[0].len(), h: rows.len(), cells }
    }

    fn show(g: &Grid) -> Vec<String> {
        let c = |v: &u8| if *v == 0 { '.' } else { (b'0' + v) as char };
        g.cells.chunks(g.w).map(|r| r.iter().map(c).collect()).collect()
    }

    /// Draws on the grid and returns the result with the new area.
    fn draw(rows: &[&str], commands: &[Command]) -> (Vec<String>, Option<Area>) {
        let base = grid(rows);
        let mut layer = Layer::new(base.w, base.h, &names(&["a", "b", "c"]));
        let map = [0, 1, 2, 3];
        let mut area = None;
        for c in commands {
            let shown = layer.over(&base, &map);
            area = layer.apply(&shown, c);
        }
        (show(&layer.over(&base, &map)), area)
    }

    #[test]
    fn lines_shapes_and_mirrors() {
        let line = Command::Line { from: (0, 0), to: (2, 1), pen: Pen { mirror_x: true, ..PEN } };
        assert_eq!(draw(&["......", "......"], &[line]).0, ["1....1", ".1111."]);
        let rect = |full| Command::Rect { from: (3, 2), to: (0, 0), full, pen: Pen { tile: 2, ..PEN } };
        assert_eq!(draw(&["1....", ".....", "....."], &[rect(false)]).0, ["2222.", "2..2.", "2222."]);
        assert_eq!(draw(&["1....", ".....", "....."], &[rect(true)]).0, ["2222.", "2222.", "2222."]);
        let round = Command::Ellipse { from: (0, 0), to: (4, 4), full: true, pen: PEN };
        assert_eq!(draw(&["....."; 5], &[round]).0, [".111.", "11111", "11111", "11111", ".111."]);
        let far = Command::Ellipse { from: (i32::MIN, 0), to: (i32::MAX, 0), full: false, pen: PEN };
        assert_eq!(draw(&["..", ".."], &[far]).0, ["11", ".."]);
    }

    #[test]
    fn fill_changes_one_connected_place() {
        let fill = |at, tile| Command::Fill { at, tile };
        assert_eq!(draw(&["1.1", "1.1", "111"], &[fill((1, 0), 2)]).0, ["121", "121", "111"]);
        assert_eq!(draw(&["1.1", "2.1"], &[fill((0, 0), 0), fill((9, 9), 1)]).0, ["..1", "2.1"]);
    }

    #[test]
    fn areas_move_turn_and_flip() {
        let area = (0, 0, 2, 1);
        let go = |copy| Command::Move { area, to: (2, 1), copy };
        assert_eq!(draw(&["12..", "...."], &[go(false)]), (vec!["....".into(), "..12".into()], Some((2, 1, 2, 1))));
        assert_eq!(draw(&["12..", "...."], &[go(true)]).0, ["12..", "..12"]);
        assert_eq!(draw(&["12.", "3.."], &[Command::Flip { area: (0, 0, 3, 2), vertical: false }]).0, [".21", "..3"]);
        assert_eq!(draw(&["12.", "3.."], &[Command::Flip { area: (0, 0, 3, 2), vertical: true }]).0, ["3..", "12."]);
        let (rows, to) = draw(&["....", "123.", "...."], &[Command::Turn { area: (0, 1, 3, 1) }]);
        assert_eq!((rows, to), (vec![".1..".into(), ".2..".into(), ".3..".into()], Some((1, 0, 1, 3))));
        assert_eq!(draw(&["12"], &[Command::Paint { area: (1, 0, 50, 50), tile: 3 }]).0, ["13"]);
    }

    #[test]
    fn restoring_shows_the_generated_tile() {
        let pen = |tile| Command::Line { from: (0, 0), to: (3, 0), pen: Pen { tile, ..PEN } };
        assert_eq!(draw(&["1.2."], &[pen(3), pen(KEEP)]).0, ["1.2."]);
    }

    #[test]
    fn another_size_and_list_keep_the_tiles() {
        let mut layer = Layer::new(2, 1, &names(&["a", "b"]));
        layer.cells = vec![2, KEEP];
        let other = layer.fit(4, 2, &names(&["c", "b"]));
        assert_eq!(other.names, names(&["c", "b", "a"]));
        assert_eq!(other.cells, [2, 2, KEEP, KEEP, 2, 2, KEEP, KEEP]);
        // without refitting, with a map
        assert_eq!(show(&layer.over(&grid(&["1111"]), &[0, 5, 6])), ["6611"]);
    }

    #[test]
    fn files_keep_the_layer_and_damage_is_found() {
        let mut layer = Layer::new(300, 200, &names(&["a"]));
        layer.cells[5] = 1;
        let text = serde_json::to_string(&layer).unwrap();
        assert!(text.len() < 1000, "{}", text.len());
        let mut back: Layer = serde_json::from_str(&text).unwrap();
        assert_eq!(back, layer);
        back.check().unwrap();
        back.cells[0] = 2;
        assert!(back.check().is_err());
        back.cells.clear();
        assert!(back.check().is_err());
    }
}
