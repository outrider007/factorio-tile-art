//! Brightness and the decision which places get a tile.

use crate::mask::Mask;
use crate::params::{Dither, Fill, Threshold, Tone, What};
use crate::raster::Gray;

/// Brightness, contrast and gamma of one value.
pub fn curve(t: &Tone) -> impl Fn(f32) -> f32 {
    let slope =
        if t.contrast >= 0.0 { 1.0 + t.contrast * t.contrast * 9.0 + t.contrast * 2.0 } else { 1.0 + t.contrast };
    let (inverse, brightness, same) = (1.0 / t.gamma, t.brightness, t.brightness == 0.0 && t.contrast == 0.0);
    let straight = t.gamma == 1.0;
    move |l| {
        let l = if straight { l } else { l.powf(inverse) };
        if same { l } else { ((l - 0.5) * slope + 0.5 + brightness).clamp(0.0, 1.0) }
    }
}

/// Applies brightness, contrast, gamma and sharpening.
pub fn adjust(g: &Gray, t: &Tone) -> Vec<f32> {
    let mut v: Vec<f32> = g.luma.iter().copied().map(curve(t)).collect();
    if t.sharpen > 0.0 {
        let soft = mean(&v, &g.cover, g.w, g.h, 1);
        for (a, b) in v.iter_mut().zip(soft) {
            *a = (*a + (*a - b) * t.sharpen).clamp(0.0, 1.0);
        }
    }
    v
}

/// Mean of the square around each place, without the background.
fn mean(v: &[f32], cover: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    let weighted: Vec<f32> = v.iter().zip(cover).map(|(v, c)| v * c).collect();
    let mut sums = box_sum(&weighted, w, h, radius);
    for (s, c) in sums.iter_mut().zip(box_sum(cover, w, h, radius)) {
        *s = if c > 1e-3 { *s / c } else { 0.0 };
    }
    sums
}

fn box_sum(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut rows = vec![0.0f32; w * h];
    let mut prefix = vec![0.0f64; w + 1];
    for (out, src) in rows.chunks_exact_mut(w).zip(v.chunks_exact(w)) {
        for (x, s) in src.iter().enumerate() {
            prefix[x + 1] = prefix[x] + f64::from(*s);
        }
        for (x, o) in out.iter_mut().enumerate() {
            *o = (prefix[(x + r + 1).min(w)] - prefix[x.saturating_sub(r)]) as f32;
        }
    }
    let mut out = Vec::with_capacity(w * h);
    let mut sum = vec![0.0f64; w];
    for y in 0..r.min(h) {
        sum.iter_mut().zip(&rows[y * w..]).for_each(|(s, v)| *s += f64::from(*v));
    }
    for y in 0..h {
        if y + r < h {
            sum.iter_mut().zip(&rows[(y + r) * w..]).for_each(|(s, v)| *s += f64::from(*v));
        }
        out.extend(sum.iter().map(|s| *s as f32));
        if y >= r {
            sum.iter_mut().zip(&rows[(y - r) * w..]).for_each(|(s, v)| *s -= f64::from(*v));
        }
    }
    out
}

/// The brightness that best splits the subject into a dark and a light group (Otsu).
fn otsu(v: &[f32], cover: &[f32]) -> f32 {
    let mut bins = [0.0f64; 256];
    for (v, c) in v.iter().zip(cover) {
        if *c >= 0.5 {
            bins[(v * 255.0 + 0.5) as usize] += 1.0;
        }
    }
    let total: f64 = bins.iter().sum();
    let all: f64 = bins.iter().enumerate().map(|(i, n)| i as f64 * n).sum();
    let (mut below, mut sum) = (0.0, 0.0);
    let (mut best, mut first, mut last) = (0.0, 127, 127);
    for (i, n) in bins.iter().enumerate() {
        below += n;
        sum += i as f64 * n;
        if below == 0.0 || below == total {
            continue;
        }
        let split = (all * below / total - sum).powi(2) / (below * (total - below));
        if split > best * (1.0 + 1e-9) {
            (best, first, last) = (split, i, i);
        } else if split >= best * (1.0 - 1e-9) {
            last = i;
        }
    }
    // the middle of an empty gap between both groups
    ((first + last) as f32 / 2.0 + 0.5) / 255.0
}

/// Returns the tiles and the threshold that was used, if there is a single one.
pub fn decide(v: &[f32], g: &Gray, f: &Fill) -> (Mask, Option<f32>) {
    let (w, h) = (g.w, g.h);
    if f.what == What::Silhouette {
        return (Mask { w, h, cells: g.cover.iter().map(|c| u8::from(*c >= 0.5)).collect() }, None);
    }
    let dark = f.what == What::Dark;
    let (limits, single) = match f.threshold {
        Threshold::Local { radius, offset } => {
            let mut m = mean(v, &g.cover, w, h, radius as usize);
            m.iter_mut().for_each(|m| *m -= offset);
            (m, None)
        }
        Threshold::Auto => {
            let t = otsu(v, &g.cover);
            (Vec::new(), Some(t))
        }
        Threshold::Fixed(t) => (Vec::new(), Some(t)),
    };
    let limit = |i: usize| single.unwrap_or_else(|| limits[i]);

    let light = match f.dither {
        Dither::FloydSteinberg | Dither::Atkinson => diffuse(v, g, f, &limit),
        _ => {
            let s = f.dither_strength;
            let wave: fn(usize, usize) -> f32 = match f.dither {
                Dither::Bayer4 => |x, y| bayer(x, y, 2),
                Dither::Bayer8 => |x, y| bayer(x, y, 3),
                Dither::Noise => noise,
                _ => |_, _| 0.0,
            };
            let mut out = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    out.push(v[i] + s * wave(x, y) > limit(i));
                }
            }
            out
        }
    };
    let cells = light.iter().zip(&g.cover).map(|(l, c)| u8::from(*c >= 0.5 && *l != dark)).collect();
    let mut mask = Mask { w, h, cells };
    if f.rim > 0 {
        let mut rim = Mask { w, h, cells: g.cover.iter().map(|c| u8::from(*c >= 0.5)).collect() };
        rim.outline(f.rim);
        mask.cells.iter_mut().zip(&rim.cells).for_each(|(m, r)| *m |= r);
    }
    (mask, single)
}

/// Passes the rounding error on to the neighbors, so that the average brightness stays.
fn diffuse(v: &[f32], g: &Gray, f: &Fill, limit: &dyn Fn(usize) -> f32) -> Vec<bool> {
    const FLOYD: &[(isize, usize, f32)] =
        &[(1, 0, 7.0 / 16.0), (-1, 1, 3.0 / 16.0), (0, 1, 5.0 / 16.0), (1, 1, 1.0 / 16.0)];
    const ATKINSON: &[(isize, usize, f32)] =
        &[(1, 0, 0.125), (2, 0, 0.125), (-1, 1, 0.125), (0, 1, 0.125), (1, 1, 0.125), (0, 2, 0.125)];
    let spread = if f.dither == Dither::Atkinson { ATKINSON } else { FLOYD };
    let (w, h) = (g.w, g.h);
    let mut error = vec![0.0f32; w * h];
    let mut out = vec![false; w * h];
    for y in 0..h {
        // every other row runs backwards, which avoids diagonal streaks
        let back = y % 2 == 1;
        for k in 0..w {
            let x = if back { w - 1 - k } else { k };
            let i = y * w + x;
            if g.cover[i] < 0.5 {
                continue;
            }
            let value = v[i] + error[i];
            let light = value > limit(i);
            out[i] = light;
            let rest = (value - f32::from(u8::from(light))) * f.dither_strength;
            for (dx, dy, part) in spread {
                let nx = x as isize + if back { -dx } else { *dx };
                if nx >= 0 && (nx as usize) < w && y + dy < h {
                    error[(y + dy) * w + nx as usize] += rest * part;
                }
            }
        }
    }
    out
}

/// Ordered pattern of 2^bits x 2^bits places, -0.5 to 0.5.
fn bayer(x: usize, y: usize, bits: u32) -> f32 {
    let mut v = 0;
    for b in 0..bits {
        let (xb, yb) = ((x >> b) & 1, (y >> b) & 1);
        v = (v << 2) | (((xb ^ yb) << 1) | yb);
    }
    let n = (1usize << (2 * bits)) as f32;
    (v as f32 + 0.5) / n - 0.5
}

/// Evenly spread noise (interleaved gradient noise), always the same for the same place.
fn noise(x: usize, y: usize) -> f32 {
    let f = 0.067_110_56 * x as f64 + 0.005_837_15 * y as f64;
    ((52.982_918_9 * f.fract()).fract() - 0.5) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(w: usize, h: usize, f: impl Fn(usize, usize) -> f32) -> Gray {
        let luma = (0..w * h).map(|i| f(i % w, i / w)).collect();
        Gray { w, h, luma, cover: vec![1.0; w * h] }
    }

    #[test]
    fn otsu_lands_between_two_groups() {
        let g = gray(10, 10, |x, _| if x < 3 { 0.2 } else { 0.8 });
        let t = otsu(&g.luma, &g.cover);
        assert!((0.4..0.6).contains(&t), "{t}");
    }

    #[test]
    fn dithering_keeps_the_average() {
        for dither in [Dither::FloydSteinberg, Dither::Bayer4, Dither::Bayer8, Dither::Noise] {
            for level in [0.25, 0.5, 0.7] {
                let g = gray(64, 64, |_, _| level);
                let f = Fill { what: What::Light, threshold: Threshold::Fixed(0.5), dither, ..Fill::default() };
                let share = decide(&g.luma, &g, &f).0.count() as f32 / 4096.0;
                assert!((share - level).abs() < 0.04, "{dither:?} {level}: {share}");
            }
        }
    }

    #[test]
    fn local_threshold_finds_a_line_in_the_shadow() {
        // brightness falls to the right, a dark line crosses everything
        let g = gray(60, 20, |x, y| (0.9 - x as f32 * 0.012) * if y == 10 { 0.6 } else { 1.0 });
        let f = Fill { what: What::Dark, threshold: Threshold::Local { radius: 5, offset: 0.03 }, ..Fill::default() };
        let m = decide(&g.luma, &g, &f).0;
        assert_eq!(m.count(), 60);
        assert!(m.cells[600..660].iter().all(|c| *c == 1));
    }

    #[test]
    fn dark_and_light_are_opposite() {
        let g = gray(16, 16, |x, y| ((x * 7 + y * 13) % 17) as f32 / 17.0);
        let with = |what| decide(&g.luma, &g, &Fill { what, ..Fill::default() }).0.count();
        assert_eq!(with(What::Dark) + with(What::Light), 256);
    }
}
