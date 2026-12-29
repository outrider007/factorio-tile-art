//! Several tiles at once: finds the main colors of the picture and gives each of them a tile.

use image::RgbaImage;
use serde::{Deserialize, Serialize};

use crate::mask::{Mask, neighbors};
use crate::params::{Cleanup, Colors, Pin, Tone};
use crate::raster::{Area, Gray};
use crate::tone;

/// Colors are counted with 5 bits per channel.
const BINS: usize = 1 << 15;
/// Closer colors (in Oklab) are not worth two groups; mostly they are noise of JPEG.
const SAME: f32 = 0.035;
/// A manual choice stays with a color that moved at most this far.
const PIN_REACH: f32 = 0.15;
/// Weight of the hue against the brightness when choosing a tile.
const HUE: f32 = 4.0;

type Lab = [f32; 3];

fn bin(c: &[u8; 4]) -> usize {
    usize::from(c[0] >> 3) << 10 | usize::from(c[1] >> 3) << 5 | usize::from(c[2] >> 3)
}

/// sRGB (0 to 1) to Oklab, where distances match what people see.
fn lab(rgb: [f32; 3]) -> Lab {
    let [r, g, b] = rgb.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn unit(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| f32::from(v) / 255.0)
}

fn apart(a: Lab, b: Lab) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

/// The entry of `list` closest to `c` and its squared distance.
fn nearest(c: Lab, list: impl Iterator<Item = Lab>) -> Option<(usize, f32)> {
    list.map(|l| apart(c, l)).enumerate().min_by(|a, b| a.1.total_cmp(&b.1))
}

/// How often each color occurs in the subject.
pub struct Histogram(Vec<(u32, [u64; 3])>);

pub fn histogram(p: &RgbaImage, subject: &Gray) -> Histogram {
    let mut bins = vec![(0u32, [0u64; 3]); BINS];
    for (c, cover) in p.pixels().zip(&subject.cover) {
        if *cover >= 0.5 {
            let b = &mut bins[bin(&c.0)];
            b.0 += 1;
            (0..3).for_each(|i| b.1[i] += u64::from(c.0[i]));
        }
    }
    Histogram(bins)
}

/// The main colors, the most common first, and the group of every possible color.
pub struct Palette {
    pub colors: Vec<([u8; 3], f32)>,
    group: Vec<u8>,
}

/// Finds at most `count` colors (k-means). The same picture always gives the same ones.
pub fn palette(h: &Histogram, count: usize) -> Palette {
    struct Point {
        lab: Lab,
        n: f32,
        rgb: [f32; 3],
    }
    let points: Vec<Point> =
        h.0.iter()
            .filter(|(n, _)| *n > 0)
            .map(|(n, sums)| {
                let rgb = sums.map(|s| s as f32 / *n as f32 / 255.0);
                Point { lab: lab(rgb), n: *n as f32, rgb }
            })
            .collect();
    let Some(common) = points.iter().max_by(|a, b| a.n.total_cmp(&b.n)) else {
        return Palette { colors: vec![], group: vec![0; BINS] };
    };
    // start with colors that are common and far from those already chosen, so that small but distinct ones get in
    let mut centers = vec![common.lab];
    let mut far: Vec<f32> = points.iter().map(|p| apart(p.lab, common.lab)).collect();
    while centers.len() < count {
        let score = |i: usize| if far[i] < SAME * SAME { 0.0 } else { far[i] * points[i].n.sqrt() };
        let best = (0..points.len()).max_by(|a, b| score(*a).total_cmp(&score(*b))).expect("not empty");
        if score(best) == 0.0 {
            break;
        }
        let c = points[best].lab;
        centers.push(c);
        far.iter_mut().zip(&points).for_each(|(f, p)| *f = f.min(apart(p.lab, c)));
    }
    let mut sums = vec![];
    for _ in 0..12 {
        // weight, Oklab, sRGB
        sums = vec![(0.0f64, [0.0f64; 3], [0.0f64; 3]); centers.len()];
        for p in &points {
            let (k, _) = nearest(p.lab, centers.iter().copied()).expect("not empty");
            let s = &mut sums[k];
            s.0 += f64::from(p.n);
            (0..3).for_each(|i| {
                s.1[i] += f64::from(p.lab[i] * p.n);
                s.2[i] += f64::from(p.rgb[i] * p.n);
            });
        }
        let next: Vec<Lab> = sums
            .iter()
            .zip(&centers)
            .map(|(s, c)| if s.0 > 0.0 { s.1.map(|v| (v / s.0) as f32) } else { *c })
            .collect();
        if next == centers {
            break;
        }
        centers = next;
    }
    let total: f64 = sums.iter().map(|s| s.0).sum();
    let mut found: Vec<_> = sums.iter().zip(centers).filter(|(s, _)| s.0 > 0.0).collect();
    found.sort_by(|a, b| b.0.0.total_cmp(&a.0.0));
    let group = (0..BINS)
        .map(|b| {
            let rgb = [b >> 10, b >> 5 & 31, b & 31].map(|v| (v * 8 + 4) as f32 / 255.0);
            nearest(lab(rgb), found.iter().map(|f| f.1)).expect("not empty").0 as u8
        })
        .collect();
    let colors =
        found.iter().map(|(s, _)| (s.2.map(|v| (v / s.0 * 255.0).round() as u8), (s.0 / total) as f32)).collect();
    Palette { colors, group }
}

/// The most common group of colors in each tile. Unlike averaging, this makes no new colors along edges.
pub fn vote(p: &RgbaImage, subject: &Gray, palette: &Palette, (x, y, w, h): Area, nw: usize, nh: usize) -> Vec<u8> {
    let raw = p.as_raw();
    let span = |i: usize, from: usize, to: usize| {
        if from <= to {
            let middle = (2 * i + 1) * from / (2 * to);
            middle..middle + 1
        } else {
            i * from / to..((i + 1) * from).div_ceil(to)
        }
    };
    let columns: Vec<_> = (0..nw).map(|i| span(i, w, nw)).collect();
    let mut out = Vec::with_capacity(nw * nh);
    let mut votes = vec![0.0f32; palette.colors.len().max(1)];
    for j in 0..nh {
        let rows = span(j, h, nh);
        for column in &columns {
            if rows.len() == 1 && column.len() == 1 {
                let i = (y + rows.start) * subject.w + x + column.start;
                out.push(palette.group[bin(raw[i * 4..i * 4 + 4].try_into().expect("four bytes"))]);
                continue;
            }
            votes.fill(0.0);
            for r in rows.clone() {
                let start = (y + r) * subject.w + x;
                for i in start + column.start..start + column.end {
                    let color: &[u8; 4] = raw[i * 4..i * 4 + 4].try_into().expect("four bytes");
                    votes[palette.group[bin(color)] as usize] += subject.cover[i] + 1e-3;
                }
            }
            let best = (0..votes.len()).max_by(|a, b| votes[*a].total_cmp(&votes[*b]).then(b.cmp(a)));
            out.push(best.unwrap_or(0) as u8);
        }
    }
    out
}

/// A color found in the picture and its tile, for the list on the page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub color: [u8; 3],
    /// Part of the subject, 0 to 1.
    pub share: f32,
    /// The n-th tile, 0 is no tile.
    pub tile: u8,
    /// The tile it would get without a manual choice.
    pub auto: u8,
    pub pinned: bool,
}

/// Chooses a tile for each color. Expects at least one allowed tile.
pub fn assign(palette: &Palette, c: &Colors, t: &Tone) -> Vec<Found> {
    let allowed: Vec<(usize, Lab)> =
        c.tiles.iter().enumerate().filter(|(_, t)| t.on).map(|(i, t)| (i + 1, lab(unit(t.color)))).collect();
    let curve = tone::curve(t);
    let mut labs: Vec<Lab> = palette.colors.iter().map(|(rgb, _)| lab(unit(*rgb).map(&curve))).collect();
    if c.stretch {
        // tiles cover only a part of all brightnesses; the picture is fitted to it to keep its light and dark places
        let range = |it: &mut dyn Iterator<Item = f32>| it.fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
        let common = |i: usize| palette.colors[i].1 >= 0.005;
        let (a, b) = range(&mut labs.iter().enumerate().filter(|(i, _)| common(*i)).map(|(_, l)| l[0]));
        let (lo, hi) = range(&mut allowed.iter().map(|(_, l)| l[0]));
        if b - a > SAME {
            labs.iter_mut().for_each(|l| l[0] = lo + ((l[0] - a) / (b - a)).clamp(0.0, 1.0) * (hi - lo));
        }
    }
    let mut pins: Vec<Option<(f32, &Pin)>> = vec![None; labs.len()];
    let usable = |p: &&Pin| p.tile == 0 || c.tiles[p.tile as usize - 1].on;
    for pin in c.pins.iter().filter(usable) {
        let near = nearest(lab(unit(pin.color)), palette.colors.iter().map(|(rgb, _)| lab(unit(*rgb))));
        if let Some((k, d)) = near
            && d < PIN_REACH * PIN_REACH
            && pins[k].is_none_or(|(old, _)| d < old)
        {
            pins[k] = Some((d, pin));
        }
    }
    palette
        .colors
        .iter()
        .zip(labs)
        .zip(pins)
        .map(|(((color, share), l), pin)| {
            // a wrong hue is more visible than a wrong brightness: gray must not become pale blue
            let hue = |[l, a, b]: Lab| [l, a * HUE, b * HUE];
            let auto = nearest(hue(l), allowed.iter().map(|a| hue(a.1))).map_or(0, |(k, _)| allowed[k].0 as u8);
            let tile = pin.map_or(auto, |(_, p)| p.tile);
            Found { color: *color, share: *share, tile, auto, pinned: pin.is_some() }
        })
        .collect()
}

/// The repairs for several tiles. The shape is repaired as with one tile, new places take the tile next to them.
pub fn clean(m: &mut Mask, c: &Cleanup) -> Option<f32> {
    let axis = m.shape().mirror(&c.symmetry);
    if axis.is_some() {
        let mut s = c.symmetry.clone();
        s.center = axis;
        m.mirror(&s);
    }
    if c.specks > 0 {
        blend_specks(m, c.specks as usize);
    }
    (0..c.smooth).for_each(|_| majority(m));
    let mut wanted = m.shape();
    wanted.repair(c);
    spread(m, &wanted);
    axis
}

/// Small spots inside of the picture take the tile that surrounds them the most.
fn blend_specks(m: &mut Mask, max: usize) {
    let (w, h) = (m.w, m.h);
    // changes only join spots together, so what is large now stays large
    let small = m.small_pieces(max);
    let mut done = vec![false; w * h];
    let mut spot = Vec::new();
    for start in (0..w * h).filter(|i| small[*i]) {
        let tile = m.cells[start];
        if done[start] {
            continue;
        }
        spot.clear();
        spot.push(start);
        let mut around = [0u32; 256];
        let mut next = 0;
        while next < spot.len() && spot.len() <= max {
            for n in neighbors(spot[next], w, h) {
                if m.cells[n] != tile {
                    around[m.cells[n] as usize] += 1;
                } else if !spot.contains(&n) {
                    spot.push(n);
                }
            }
            next += 1;
        }
        if spot.len() <= max {
            spot.iter().for_each(|i| done[*i] = true);
            let best = (1..256).max_by_key(|t| (around[*t], 256 - t)).expect("not empty");
            if around[best] > 0 {
                spot.iter().for_each(|i| m.cells[*i] = best as u8);
            }
        }
    }
}

/// A tile that most of its 3 x 3 surroundings do not share changes to theirs. Empty places stay empty.
fn majority(m: &mut Mask) {
    let old = m.cells.clone();
    let (w, h) = (m.w, m.h);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if old[i] == 0 {
                continue;
            }
            // most places are inside of an area: five of nine are the same
            let inner = x > 0 && y > 0 && x + 1 < w && y + 1 < h;
            if inner && [i - 1, i + 1, i - w, i + w].iter().all(|n| old[*n] == old[i]) {
                continue;
            }
            // the only possible winner of a majority vote (Boyer-Moore), checked by the second pass
            let around = || {
                (y.saturating_sub(1)..(y + 2).min(h))
                    .flat_map(move |j| (x.saturating_sub(1)..(x + 2).min(w)).map(move |i| j * w + i))
                    .map(|i| old[i])
                    .filter(|v| *v != 0)
            };
            let (mut best, mut lead, mut total) = (0, 0, 0);
            for v in around() {
                total += 1;
                if lead == 0 {
                    best = v;
                }
                lead += if v == best { 1 } else { -1 };
            }
            if around().filter(|v| *v == best).count() * 2 > total {
                m.cells[y * w + x] = best;
            }
        }
    }
}

/// Makes `m` have the shape `wanted`; new places take the closest tile.
fn spread(m: &mut Mask, wanted: &Mask) {
    let mut queue: std::collections::VecDeque<usize> = (0..m.cells.len()).filter(|i| m.cells[*i] != 0).collect();
    while let Some(i) = queue.pop_front() {
        for n in neighbors(i, m.w, m.h) {
            if m.cells[n] == 0 && wanted.cells[n] == 1 {
                m.cells[n] = m.cells[i];
                queue.push_back(n);
            }
        }
    }
    m.cells.iter_mut().zip(&wanted.cells).for_each(|(c, w)| *c *= w);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::TileColor;

    fn grid(rows: &[&str]) -> Mask {
        let cells = rows.concat().bytes().map(|b| if b == b'.' { 0 } else { b - b'0' }).collect();
        Mask { w: rows[0].len(), h: rows.len(), cells }
    }

    fn show(m: &Mask) -> Vec<String> {
        let c = |v: &u8| if *v == 0 { '.' } else { (b'0' + v) as char };
        m.cells.chunks(m.w).map(|r| r.iter().map(c).collect()).collect()
    }

    fn found(rgb: &[[u8; 3]]) -> Palette {
        Palette { colors: rgb.iter().map(|c| (*c, 1.0 / rgb.len() as f32)).collect(), group: vec![] }
    }

    fn tiles(rgb: &[[u8; 3]]) -> Colors {
        Colors { tiles: rgb.iter().map(|c| TileColor { color: *c, on: true }).collect(), ..Colors::default() }
    }

    #[test]
    fn specks_blend_in_and_the_shape_stays() {
        let mut m = grid(&["11111", "12111", "11133", ".1133"]);
        clean(&mut m, &Cleanup { specks: 1, ..Cleanup::default() });
        assert_eq!(show(&m), ["11111", "11111", "11133", ".1133"]);
    }

    #[test]
    fn new_places_take_the_closest_tile() {
        let mut m = grid(&["111222", "1....2", "111222"]);
        clean(&mut m, &Cleanup { holes: 4, ..Cleanup::default() });
        assert_eq!(show(&m), ["111222", "111222", "111222"]);
        clean(&mut m, &Cleanup { outline: 1, ..Cleanup::default() });
        assert_eq!(show(&m), ["111222", "1....2", "111222"]);
    }

    #[test]
    fn symmetry_copies_colors() {
        use crate::params::{Axis, Half, Symmetry};
        let mut m = grid(&["12..", "3..."]);
        let symmetry = Symmetry { axis: Axis::Vertical, source: Half::First, center: Some(0.5) };
        clean(&mut m, &Cleanup { symmetry, ..Cleanup::default() });
        assert_eq!(show(&m), ["1221", "3..3"]);
    }

    #[test]
    fn colors_get_similar_tiles_and_forbidden_ones_are_not_used() {
        let picture = found(&[[250, 20, 10], [20, 60, 240], [240, 240, 240]]);
        let mut c = tiles(&[[90, 90, 90], [150, 40, 30], [40, 70, 160], [180, 180, 180]]);
        let get = |c: &Colors| assign(&picture, c, &Tone::default()).iter().map(|f| f.tile).collect::<Vec<_>>();
        assert_eq!(get(&c), [2, 3, 4]);
        c.tiles[1].on = false;
        assert!(!get(&c).contains(&2));
        c.pins = vec![Pin { color: [250, 20, 10], tile: 4 }, Pin { color: [20, 60, 240], tile: 0 }];
        assert_eq!(get(&c), [4, 0, 4]);
        let gray = found(&[[10, 10, 10], [190, 190, 190], [250, 250, 250]]);
        let pale = tiles(&[[20, 20, 20], [120, 120, 120], [163, 224, 218], [255, 255, 255]]);
        assert!(assign(&gray, &pale, &Tone::default()).iter().all(|f| f.tile != 3));
        // a manual choice of a tile that is forbidden later does not count
        c.tiles[3].on = false;
        assert_eq!(get(&c)[0], 1);
    }

    #[test]
    fn grays_keep_their_order_on_narrow_tiles() {
        let picture = found(&[[0, 0, 0], [128, 128, 128], [255, 255, 255]]);
        let c = tiles(&[[100, 100, 100], [115, 115, 115], [130, 130, 130]]);
        let get = |stretch| {
            let c = Colors { stretch, ..c.clone() };
            assign(&picture, &c, &Tone::default()).iter().map(|f| f.tile).collect::<Vec<_>>()
        };
        assert_eq!(get(true), [1, 2, 3]);
        assert_eq!(get(false), [1, 3, 3]);
    }
}
