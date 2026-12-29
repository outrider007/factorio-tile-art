//! A black and white tile grid and the repairs on it. Every operation is linear in the number of tiles.

use crate::params::{Axis, Cleanup, Half, Symmetry};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mask {
    pub w: usize,
    pub h: usize,
    /// Row by row, 0 or 1.
    pub cells: Vec<u8>,
}

/// Pieces of equal cells. Label 0 means "not in any piece", sizes[0] is unused.
struct Pieces {
    labels: Vec<u32>,
    sizes: Vec<u32>,
    touches_edge: Vec<bool>,
}

/// The cells that touch the cell `i` by an edge.
pub(crate) fn neighbors(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)]
        .into_iter()
        .flatten()
}

impl Mask {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, cells: vec![0; w * h] }
    }

    pub fn count(&self) -> usize {
        self.cells.iter().map(|c| usize::from(*c)).sum()
    }

    /// Every tile as 1, for grids with several kinds.
    pub fn shape(&self) -> Self {
        Self { w: self.w, h: self.h, cells: self.cells.iter().map(|v| u8::from(*v != 0)).collect() }
    }

    /// All repairs but the symmetry, which comes first.
    pub fn repair(&mut self, c: &Cleanup) {
        if c.specks > 0 {
            self.remove_specks(c.specks);
        }
        if c.holes > 0 {
            self.fill_holes(c.holes);
        }
        (0..c.smooth).for_each(|_| self.smooth());
        self.thicken(c.min_thickness);
        if c.grow >= 0 {
            self.grow(c.grow.unsigned_abs())
        } else {
            self.shrink(c.grow.unsigned_abs())
        }
        if c.keep_largest {
            self.keep_largest();
        }
        if c.connect > 0 {
            self.connect(c.connect);
        }
        if c.outline > 0 {
            self.outline(c.outline);
        }
    }

    /// Number of separate pieces; tiles that touch only by a corner are separate, as in the game.
    pub fn piece_count(&self) -> usize {
        self.pieces(1, false).sizes.len() - 1
    }

    /// Labels connected cells of the given value. `corners`: diagonal neighbors belong together.
    fn pieces(&self, value: u8, corners: bool) -> Pieces {
        let (w, h) = (self.w, self.h);
        let mut p = Pieces { labels: vec![0; w * h], sizes: vec![0], touches_edge: vec![false] };
        let mut stack: Vec<(usize, usize)> = Vec::new();
        let reach = usize::from(corners);
        for start in 0..w * h {
            if self.cells[start] != value || p.labels[start] != 0 {
                continue;
            }
            let label = p.sizes.len() as u32;
            let (mut size, mut edge) = (0, false);
            stack.push((start % w, start / w));
            // whole horizontal runs at once
            while let Some((x, y)) = stack.pop() {
                let row = y * w;
                if p.labels[row + x] != 0 {
                    continue;
                }
                let mut a = x;
                while a > 0 && self.cells[row + a - 1] == value && p.labels[row + a - 1] == 0 {
                    a -= 1;
                }
                let mut b = x;
                while b + 1 < w && self.cells[row + b + 1] == value && p.labels[row + b + 1] == 0 {
                    b += 1;
                }
                p.labels[row + a..=row + b].fill(label);
                size += (b - a + 1) as u32;
                edge |= a == 0 || b + 1 == w || y == 0 || y + 1 == h;
                let (from, to) = (a.saturating_sub(reach), (b + reach).min(w - 1));
                for ny in [y.wrapping_sub(1), y + 1] {
                    if ny >= h {
                        continue;
                    }
                    let mut inside = false;
                    for nx in from..=to {
                        let open = self.cells[ny * w + nx] == value && p.labels[ny * w + nx] == 0;
                        if open && !inside {
                            stack.push((nx, ny));
                        }
                        inside = open;
                    }
                }
            }
            p.sizes.push(size);
            p.touches_edge.push(edge);
        }
        p
    }

    /// Marks the cells in pieces of one tile that have at most `max` cells.
    pub(crate) fn small_pieces(&self, max: usize) -> Vec<bool> {
        let (w, h) = (self.w, self.h);
        // joins horizontal runs of the same tile with those above them (union-find)
        fn root(up: &mut [u32], mut i: u32) -> u32 {
            while up[i as usize] != i {
                up[i as usize] = up[up[i as usize] as usize];
                i = up[i as usize];
            }
            i
        }
        let (mut run, mut up, mut sizes) = (vec![0u32; w * h], Vec::new(), Vec::new());
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if x == 0 || self.cells[i - 1] != self.cells[i] {
                    up.push(up.len() as u32);
                    sizes.push(0);
                }
                let mine = up.len() as u32 - 1;
                run[i] = mine;
                sizes[mine as usize] += 1usize;
                let known =
                    x > 0 && self.cells[i - 1] == self.cells[i] && y > 0 && self.cells[i - w - 1] == self.cells[i];
                if y > 0 && self.cells[i - w] == self.cells[i] && !known {
                    let (a, b) = (root(&mut up, mine), root(&mut up, run[i - w]));
                    up[a.max(b) as usize] = a.min(b);
                }
            }
        }
        for i in (0..up.len()).rev() {
            let above = up[i] as usize;
            if above != i {
                sizes[above] += sizes[i];
            }
        }
        // parents come before their children, so one pass gives everyone the size of the whole piece
        for i in 0..up.len() {
            sizes[i] = sizes[up[i] as usize];
        }
        run.iter().zip(&self.cells).map(|(r, c)| *c != 0 && sizes[*r as usize] <= max).collect()
    }

    /// Clears set cells that are not connected to the edge of the grid.
    pub fn keep_touching_edge(&mut self) {
        let p = self.pieces(1, false);
        for (c, l) in self.cells.iter_mut().zip(&p.labels) {
            *c = u8::from(*l != 0 && p.touches_edge[*l as usize]);
        }
    }

    pub fn keep_largest(&mut self) {
        let p = self.pieces(1, true);
        // the first of equally large pieces, so that the result is always the same
        let mut best = 0;
        for i in 1..p.sizes.len() {
            if p.sizes[i] > p.sizes[best] {
                best = i;
            }
        }
        for (c, l) in self.cells.iter_mut().zip(&p.labels) {
            *c = u8::from(*l != 0 && *l as usize == best);
        }
    }

    pub fn remove_specks(&mut self, max: u32) {
        let p = self.pieces(1, true);
        for (c, l) in self.cells.iter_mut().zip(&p.labels) {
            if *l != 0 && p.sizes[*l as usize] <= max {
                *c = 0;
            }
        }
    }

    pub fn fill_holes(&mut self, max: u32) {
        let p = self.pieces(0, false);
        for (c, l) in self.cells.iter_mut().zip(&p.labels) {
            if *l != 0 && !p.touches_edge[*l as usize] && p.sizes[*l as usize] <= max {
                *c = 1;
            }
        }
    }

    /// One round of the majority of the 3 x 3 neighborhood. Along the edge only cells inside of the grid vote.
    pub fn smooth(&mut self) {
        let sums = self.windowed(1, 1);
        let (w, h) = (self.w, self.h);
        let span = |i: usize, n: usize| 1 + u16::from(i > 0) + u16::from(i + 1 < n);
        for (y, row) in self.cells.chunks_exact_mut(w).enumerate() {
            for (x, c) in row.iter_mut().enumerate() {
                *c = u8::from(sums[y * w + x] * 2 > span(x, w) * span(y, h));
            }
        }
    }

    /// Counts set cells from `before` cells back to `after` cells ahead, in both directions.
    /// Cells outside the grid count as empty.
    fn windowed(&self, before: usize, after: usize) -> Vec<u16> {
        let (w, h) = (self.w, self.h);
        let mut rows = vec![0u16; w * h];
        for (r, src) in rows.chunks_exact_mut(w).zip(self.cells.chunks_exact(w)) {
            let at = |x: isize| if x < 0 || x >= w as isize { 0 } else { u16::from(src[x as usize]) };
            let mut sum: u16 = (-(before as isize)..=after as isize).map(at).sum();
            for (x, v) in r.iter_mut().enumerate() {
                *v = sum;
                sum = sum + at((x + after + 1) as isize) - at(x as isize - before as isize);
            }
        }
        let outside_row = vec![0; w];
        let row = |y: isize| {
            if y < 0 || y >= h as isize { &outside_row[..] } else { &rows[y as usize * w..(y as usize + 1) * w] }
        };
        let mut sum = vec![0u16; w];
        for y in -(before as isize)..=after as isize {
            sum.iter_mut().zip(row(y)).for_each(|(s, v)| *s += v);
        }
        let mut result = Vec::with_capacity(w * h);
        for y in 0..h as isize {
            result.extend_from_slice(&sum);
            let (add, drop) = (row(y + after as isize + 1), row(y - before as isize));
            for ((s, a), d) in sum.iter_mut().zip(add).zip(drop) {
                *s = *s + a - d;
            }
        }
        result
    }

    /// Grows the shape by `n` tiles in a roughly round way.
    pub fn grow(&mut self, n: u32) {
        for i in 0..n {
            self.step(1, i % 2 == 1);
        }
    }

    /// Shrinks the shape by `n` tiles. Outside of the grid counts as empty.
    pub fn shrink(&mut self, n: u32) {
        for i in 0..n {
            self.step(0, i % 2 == 1);
        }
    }

    /// Cells next to a cell of `value` take that value. Alternating with and without corners gives an octagon.
    fn step(&mut self, value: u8, corners: bool) {
        let (w, h) = (self.w, self.h);
        let empty = vec![0u8; w];
        let old = self.cells.clone();
        for y in 0..h {
            let up = if y > 0 { &old[(y - 1) * w..y * w] } else { &empty };
            let mid = &old[y * w..(y + 1) * w];
            let down = if y + 1 < h { &old[(y + 1) * w..(y + 2) * w] } else { &empty };
            let out = &mut self.cells[y * w..(y + 1) * w];
            for x in 0..w {
                let (l, r) = (x.checked_sub(1), Some(x + 1).filter(|r| *r < w));
                let get = |row: &[u8], i: Option<usize>| i.map_or(0, |i| row[i]);
                let mut any = up[x] == value || down[x] == value || get(mid, l) == value || get(mid, r) == value;
                if corners {
                    any |= [up, down].iter().any(|row| get(row, l) == value || get(row, r) == value);
                }
                if any {
                    out[x] = value;
                }
            }
        }
    }

    /// Widens only the parts thinner than `n` tiles.
    pub fn thicken(&mut self, n: u32) {
        if n < 2 {
            return;
        }
        let n = n as usize;
        let full = (n * n) as u16;
        // cells where a whole n x n square starts, then everything such squares cover
        let starts = Mask { w: self.w, h: self.h, cells: to_cells(&self.windowed(0, n - 1), full) };
        let wide = starts.windowed(n - 1, 0);
        let thin = Mask {
            w: self.w,
            h: self.h,
            cells: self.cells.iter().zip(&wide).map(|(c, s)| u8::from(*c == 1 && *s == 0)).collect(),
        };
        let grown = thin.windowed(n / 2, n - 1 - n / 2);
        for (c, s) in self.cells.iter_mut().zip(grown) {
            *c |= u8::from(s > 0);
        }
    }

    pub fn outline(&mut self, n: u32) {
        let mut inside = self.clone();
        inside.shrink(n);
        for (c, i) in self.cells.iter_mut().zip(&inside.cells) {
            *c &= 1 - i;
        }
    }

    /// Mirrors the shape and returns the position of the axis as a fraction of the size.
    pub fn mirror(&mut self, s: &Symmetry) -> Option<f32> {
        if s.axis == Axis::None || self.cells.is_empty() {
            return None;
        }
        if s.axis == Axis::Vertical {
            self.transpose();
        }
        // twice the axis position: row y mirrors to `twice - 1 - y`
        let twice = match s.center {
            Some(c) => (c * 2.0 * self.h as f32).round() as isize,
            None => self.find_axis(),
        };
        let (w, h) = (self.w, self.h as isize);
        for y in 0..h {
            let other = twice - 1 - y;
            if y > other {
                break;
            }
            let get = |m: &Mask, r: isize| -> Vec<u8> {
                if (0..h).contains(&r) { m.cells[r as usize * w..(r as usize + 1) * w].to_vec() } else { vec![0; w] }
            };
            let (a, b) = (get(self, y), get(self, other));
            let row: Vec<u8> = match s.source {
                Half::Both => a.iter().zip(&b).map(|(a, b)| if *a != 0 { *a } else { *b }).collect(),
                Half::First => a,
                Half::Second => b,
            };
            for r in [y, other] {
                if (0..h).contains(&r) {
                    self.cells[r as usize * w..(r as usize + 1) * w].copy_from_slice(&row);
                }
            }
        }
        // rows whose partner lies outside of the grid (above it), when the axis is in the upper half
        for y in twice.max(0)..h {
            if s.source == Half::First {
                self.cells[y as usize * w..(y as usize + 1) * w].fill(0);
            }
        }
        if s.axis == Axis::Vertical {
            self.transpose();
        }
        Some(twice as f32 / 2.0 / h as f32)
    }

    /// The horizontal axis with the best match of both sides.
    fn find_axis(&self) -> isize {
        let (w, h) = (self.w, self.h as isize);
        let rows: Vec<&[u8]> = self.cells.chunks_exact(w).collect();
        let sums: Vec<i64> = rows.iter().map(|r| r.iter().map(|c| i64::from(*c)).sum()).collect();
        // rough: compare only the row sums, in the middle half of the grid
        let rough = |t: isize| -> i64 {
            (0..h).map(|y| (sums[y as usize] - sums.get((t - 1 - y) as usize).unwrap_or(&0)).abs()).sum()
        };
        let mut candidates: Vec<(i64, isize)> = (h / 2..=h + h / 2).map(|t| (rough(t), t)).collect();
        candidates.sort_unstable_by_key(|(d, t)| (*d, (t - h).abs()));
        // exact: compare tiles for the best few
        let exact = |t: isize| -> i64 {
            (0..h)
                .map(|y| match rows.get((t - 1 - y) as usize) {
                    Some(o) => rows[y as usize].iter().zip(*o).map(|(a, b)| i64::from(a ^ b)).sum(),
                    None => sums[y as usize],
                })
                .sum()
        };
        candidates.iter().take(16).map(|(_, t)| *t).min_by_key(|t| (exact(*t), (t - h).abs())).unwrap_or(h)
    }

    fn transpose(&mut self) {
        let (w, h) = (self.w, self.h);
        let mut out = vec![0; w * h];
        for (y, row) in self.cells.chunks_exact(w).enumerate() {
            for (x, c) in row.iter().enumerate() {
                out[x * h + y] = *c;
            }
        }
        *self = Mask { w: h, h: w, cells: out };
    }

    /// Joins all pieces with the shortest bridges, `width` tiles wide.
    pub fn connect(&mut self, width: u32) {
        let (w, h) = (self.w, self.h);
        let p = self.pieces(1, false);
        let n = p.sizes.len();
        if n <= 2 {
            return;
        }
        // Grow all pieces at once; where two of them meet is a possible bridge.
        const NONE: u32 = u32::MAX;
        let mut owner = p.labels;
        let mut from = vec![NONE; w * h];
        let mut distance = vec![0u32; w * h];
        let mut queue: std::collections::VecDeque<u32> =
            (0..(w * h) as u32).filter(|i| owner[*i as usize] != 0).collect();
        let near = |i: usize| {
            let (x, y) = (i % w, i / w);
            [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)]
        };
        while let Some(i) = queue.pop_front() {
            let i = i as usize;
            for j in near(i).into_iter().flatten() {
                if owner[j] == 0 {
                    owner[j] = owner[i];
                    from[j] = i as u32;
                    distance[j] = distance[i] + 1;
                    queue.push_back(j as u32);
                }
            }
        }
        let mut bridges: Vec<(u32, u32, u32)> = Vec::new();
        for i in 0..w * h {
            for j in [near(i)[1], near(i)[3]].into_iter().flatten() {
                if owner[i] != owner[j] {
                    bridges.push((distance[i] + distance[j], i as u32, j as u32));
                }
            }
        }
        bridges.sort_unstable();
        let mut parent: Vec<u32> = (0..n as u32).collect();
        fn root(parent: &mut [u32], mut a: u32) -> u32 {
            while parent[a as usize] != a {
                parent[a as usize] = parent[parent[a as usize] as usize];
                a = parent[a as usize];
            }
            a
        }
        let mut path = Mask::new(w, h);
        for (_, i, j) in bridges {
            let (a, b) = (root(&mut parent, owner[i as usize]), root(&mut parent, owner[j as usize]));
            if a == b {
                continue;
            }
            parent[a as usize] = b;
            for mut c in [i, j] {
                while c != NONE {
                    path.cells[c as usize] = 1;
                    c = from[c as usize];
                }
            }
        }
        let n = width.max(1) as usize;
        for (c, s) in self.cells.iter_mut().zip(path.windowed(n / 2, n - 1 - n / 2)) {
            *c |= u8::from(s > 0);
        }
    }
}

fn to_cells(counts: &[u16], full: u16) -> Vec<u8> {
    counts.iter().map(|c| u8::from(*c == full)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(rows: &[&str]) -> Mask {
        let cells = rows.iter().flat_map(|r| r.bytes()).map(|b| u8::from(b == b'#')).collect();
        Mask { w: rows[0].len(), h: rows.len(), cells }
    }

    fn show(m: &Mask) -> Vec<String> {
        m.cells.chunks(m.w).map(|r| r.iter().map(|c| if *c == 1 { '#' } else { '.' }).collect()).collect()
    }

    #[test]
    fn specks_and_holes() {
        let mut m = mask(&["#....", "..###", "..#.#", "..###"]);
        m.remove_specks(1);
        m.fill_holes(1);
        assert_eq!(show(&m), [".....", "..###", "..###", "..###"]);
    }

    #[test]
    fn a_hole_open_to_the_edge_stays() {
        let mut m = mask(&["#.#", "#.#", "###"]);
        m.fill_holes(100);
        assert_eq!(show(&m), ["#.#", "#.#", "###"]);
    }

    #[test]
    fn largest_piece() {
        let mut m = mask(&["##...", "##..#", "....#"]);
        m.keep_largest();
        assert_eq!(show(&m), ["##...", "##...", "....."]);
        let mut none = Mask::new(3, 2);
        none.keep_largest();
        assert_eq!(none.count(), 0);
    }

    #[test]
    fn thicken_widens_only_thin_lines() {
        let mut m = mask(&["......", ".####.", "......", "##....", "##...."]);
        m.thicken(2);
        assert_eq!(show(&m)[3..], ["##....", "##...."]);
        assert!(show(&m)[0].contains("####") || show(&m)[2].contains("####"));
        // afterwards nothing is thinner than 2
        let again = m.clone();
        m.thicken(2);
        assert_eq!(m, again);
    }

    #[test]
    fn grow_and_outline() {
        let mut m = mask(&[".....", ".....", "..#..", ".....", "....."]);
        m.grow(1);
        assert_eq!(show(&m), [".....", "..#..", ".###.", "..#..", "....."]);
        let mut o = mask(&["#####", "#####", "#####", "#####"]);
        o.outline(1);
        assert_eq!(show(&o), ["#####", "#...#", "#...#", "#####"]);
    }

    #[test]
    fn smoothing_keeps_straight_edges_and_corners() {
        let mut m = mask(&["######", "######", "###.##", "######"]);
        m.smooth();
        assert_eq!(m.count(), 24);
        let mut m = mask(&["......", "..#...", "......"]);
        m.smooth();
        assert_eq!(m.count(), 0);
    }

    #[test]
    fn connect_makes_one_piece() {
        let mut m = mask(&["#......#", "........", "........", "...#....", "........", "#......#"]);
        assert_eq!(m.piece_count(), 5);
        m.connect(1);
        assert_eq!(m.piece_count(), 1);
        // diagonal neighbors do not count as connected
        let mut d = mask(&["#.", ".#"]);
        d.connect(1);
        assert_eq!((d.piece_count(), d.count()), (1, 3));
    }

    #[test]
    fn mirror_finds_the_axis() {
        let mut m = mask(&["......", ".####.", ".#....", ".####.", "......", "......"]);
        m.cells[6 + 4] = 0; // a missing tile at the top right
        let at = m.mirror(&Symmetry { axis: Axis::Horizontal, source: Half::Both, center: None });
        assert_eq!(at, Some(2.5 / 6.0));
        assert_eq!(show(&m), ["......", ".####.", ".#....", ".####.", "......", "......"]);
    }

    #[test]
    fn mirror_copies_one_half() {
        let s = |source| Symmetry { axis: Axis::Vertical, source, center: Some(0.5) };
        let mut m = mask(&["##..", "#..#"]);
        m.mirror(&s(Half::First));
        assert_eq!(show(&m), ["####", "#..#"]);
        let mut m = mask(&["##..", "#.##"]);
        m.mirror(&s(Half::Second));
        assert_eq!(show(&m), ["....", "####"]);
        // axis off the middle, both ways round
        for (center, source) in [(0.25, Half::First), (0.75, Half::Second), (0.25, Half::Both), (0.75, Half::Both)] {
            let mut m = mask(&["#.##", ".#.#"]);
            m.mirror(&Symmetry { axis: Axis::Vertical, source, center: Some(center) });
        }
    }
}
