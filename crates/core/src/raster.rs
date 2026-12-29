//! The picture before it becomes tiles: decoding, geometry, background, scaling.

use image::{ImageDecoder, ImageReader, RgbaImage};
use std::io::Cursor;

use crate::Error;
use crate::mask::Mask;
use crate::params::{Background, BackgroundMode, Geometry};

/// Pictures with more pixels are refused, they would not fit in the memory of a browser tab.
const MAX_PIXELS: u64 = 100_000_000;

pub fn decode(bytes: &[u8]) -> Result<RgbaImage, Error> {
    let fail = |e: image::ImageError| Error::Image(e.to_string());
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| Error::Image(e.to_string()))?;
    let mut decoder = reader.into_decoder().map_err(fail)?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(Error::Image(format!("{w} x {h} pixels is not supported")));
    }
    // photos from phones are stored sideways with a note how to turn them
    let orientation = decoder.orientation().map_err(fail)?;
    let mut picture = image::DynamicImage::from_decoder(decoder).map_err(fail)?;
    picture.apply_orientation(orientation);
    Ok(picture.into_rgba8())
}

/// A rectangle in pixels: left, top, width, height.
pub type Area = (usize, usize, usize, usize);

/// A gray picture with a coverage: 1 is the subject, 0 is background.
#[derive(Debug, Clone, Default)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub luma: Vec<f32>,
    pub cover: Vec<f32>,
}

/// Crops, turns and flips. The result is at most `limit` pixels on the longer side.
pub fn geometry(src: &RgbaImage, g: &Geometry, limit: u32) -> RgbaImage {
    use image::imageops;
    let (sw, sh) = src.dimensions();
    let mut picture = match g.crop {
        Some([x, y, w, h]) => {
            let x0 = ((x * sw as f32) as u32).min(sw - 1);
            let y0 = ((y * sh as f32) as u32).min(sh - 1);
            let cw = ((w * sw as f32).round() as u32).clamp(1, sw - x0);
            let ch = ((h * sh as f32).round() as u32).clamp(1, sh - y0);
            imageops::crop_imm(src, x0, y0, cw, ch).to_image()
        }
        None => src.clone(),
    };
    let longest = picture.width().max(picture.height());
    if longest > limit {
        let f = f64::from(limit) / f64::from(longest);
        let nw = ((f64::from(picture.width()) * f).round() as u32).max(1);
        let nh = ((f64::from(picture.height()) * f).round() as u32).max(1);
        picture = shrink(&picture, nw, nh);
    }
    picture = match g.quarter_turns % 4 {
        1 => imageops::rotate90(&picture),
        2 => imageops::rotate180(&picture),
        3 => imageops::rotate270(&picture),
        _ => picture,
    };
    if g.angle != 0.0 {
        picture = rotate(&picture, g.angle);
    }
    if g.flip_x {
        imageops::flip_horizontal_in_place(&mut picture);
    }
    if g.flip_y {
        imageops::flip_vertical_in_place(&mut picture);
    }
    picture
}

fn shrink(p: &RgbaImage, nw: u32, nh: u32) -> RgbaImage {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let alpha: Vec<f32> = p.pixels().map(|c| f32::from(c.0[3])).collect();
    let a = resize(&alpha, w, h, nw as usize, nh as usize);
    let mut out = RgbaImage::new(nw, nh);
    for ch in 0..3 {
        let plane: Vec<f32> = p.pixels().map(|c| f32::from(c.0[ch]) * f32::from(c.0[3])).collect();
        let r = resize(&plane, w, h, nw as usize, nh as usize);
        for ((o, v), a) in out.pixels_mut().zip(&r).zip(&a) {
            o.0[ch] = if *a > 0.0 { (v / a).round().clamp(0.0, 255.0) as u8 } else { 0 };
        }
    }
    for (o, a) in out.pixels_mut().zip(&a) {
        o.0[3] = a.round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// Fine rotation around the middle. The canvas grows; new corners take the color of the nearest edge,
/// so that a plain background stays plain.
fn rotate(p: &RgbaImage, degrees: f32) -> RgbaImage {
    let (w, h) = (p.width() as f32, p.height() as f32);
    let (sin, cos) = degrees.to_radians().sin_cos();
    let nw = (w * cos.abs() + h * sin.abs()).ceil().max(1.0);
    let nh = (w * sin.abs() + h * cos.abs()).ceil().max(1.0);
    RgbaImage::from_fn(nw as u32, nh as u32, |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - nw / 2.0, y as f32 + 0.5 - nh / 2.0);
        let sx = (dx * cos + dy * sin + w / 2.0 - 0.5).clamp(0.0, w - 1.0);
        let sy = (-dx * sin + dy * cos + h / 2.0 - 0.5).clamp(0.0, h - 1.0);
        let (x0, y0) = (sx as u32, sy as u32);
        let (x1, y1) = ((x0 + 1).min(p.width() - 1), (y0 + 1).min(p.height() - 1));
        let (fx, fy) = (sx.fract(), sy.fract());
        let (a, b, c, d) = (p.get_pixel(x0, y0), p.get_pixel(x1, y0), p.get_pixel(x0, y1), p.get_pixel(x1, y1));
        image::Rgba(std::array::from_fn(|i| {
            let top = f32::from(a.0[i]) * (1.0 - fx) + f32::from(b.0[i]) * fx;
            let bottom = f32::from(c.0[i]) * (1.0 - fx) + f32::from(d.0[i]) * fx;
            (top * (1.0 - fy) + bottom * fy).round() as u8
        }))
    })
}

/// Splits the picture into subject and background.
pub fn separate(p: &RgbaImage, b: &Background) -> Gray {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let luma: Vec<f32> = p
        .pixels()
        .map(|c| (0.2126 * f32::from(c.0[0]) + 0.7152 * f32::from(c.0[1]) + 0.0722 * f32::from(c.0[2])) / 255.0)
        .collect();
    let mut cover: Vec<f32> = p.pixels().map(|c| f32::from(c.0[3]) / 255.0).collect();

    let color = match b.mode {
        BackgroundMode::Keep => None,
        BackgroundMode::Color(c) => Some(c),
        BackgroundMode::Auto => edge_color(p),
    };
    if let Some(bg) = color {
        let limit = (b.tolerance * 255.0).round() as u8;
        let mut similar = Mask::new(w, h);
        for (m, c) in similar.cells.iter_mut().zip(p.pixels()) {
            let far = (0..3).any(|i| c.0[i].abs_diff(bg[i]) > limit);
            *m = u8::from(c.0[3] < 128 || !far);
        }
        if b.from_edges {
            similar.keep_touching_edge();
        }
        for (v, m) in cover.iter_mut().zip(&similar.cells) {
            if *m == 1 {
                *v = 0.0;
            }
        }
    }
    if b.keep_largest {
        let mut subject = Mask { w, h, cells: cover.iter().map(|v| u8::from(*v >= 0.5)).collect() };
        subject.keep_largest();
        // keep the soft edge around the largest piece
        subject.grow(1);
        for (v, m) in cover.iter_mut().zip(&subject.cells) {
            if *m == 0 {
                *v = 0.0;
            }
        }
    }
    Gray { w, h, luma, cover }
}

/// The usual color along the edges, or None when the edges are transparent and there is nothing to remove.
fn edge_color(p: &RgbaImage) -> Option<[u8; 3]> {
    let (w, h) = p.dimensions();
    let mut counts = [[0u32; 256]; 3];
    let (mut solid, mut total) = (0u32, 0u32);
    let mut add = |x, y| {
        let c = p.get_pixel(x, y).0;
        total += 1;
        if c[3] >= 128 {
            solid += 1;
            for i in 0..3 {
                counts[i][c[i] as usize] += 1;
            }
        }
    };
    (0..w).for_each(|x| {
        add(x, 0);
        add(x, h - 1);
    });
    (0..h).for_each(|y| {
        add(0, y);
        add(w - 1, y);
    });
    if solid * 2 < total {
        return None;
    }
    Some(counts.map(|channel| {
        let mut seen = 0;
        channel
            .iter()
            .position(|n| {
                seen += n;
                seen * 2 >= solid
            })
            .unwrap_or(0) as u8
    }))
}

/// The smallest rectangle with the whole subject.
pub fn bounds(g: &Gray) -> Option<Area> {
    let (mut x0, mut y0, mut x1, mut y1) = (g.w, g.h, 0, 0);
    for (y, row) in g.cover.chunks_exact(g.w).enumerate() {
        if let Some(first) = row.iter().position(|v| *v >= 0.5) {
            let last = row.iter().rposition(|v| *v >= 0.5).unwrap_or(first);
            x0 = x0.min(first);
            x1 = x1.max(last + 1);
            y0 = y0.min(y);
            y1 = y + 1;
        }
    }
    (x1 > x0).then(|| (x0, y0, x1 - x0, y1 - y0))
}

/// Scales a cut-out of the picture to tiles. Background does not bleed into the brightness of the subject.
pub fn scale(g: &Gray, (x, y, w, h): Area, nw: usize, nh: usize) -> Gray {
    let cut = |f: &dyn Fn(usize) -> f32| -> Vec<f32> {
        (y..y + h).flat_map(|r| (r * g.w + x)..(r * g.w + x + w)).map(f).collect()
    };
    let cover = resize(&cut(&|i| g.cover[i]), w, h, nw, nh);
    let mut luma = resize(&cut(&|i| g.luma[i] * g.cover[i]), w, h, nw, nh);
    for (l, c) in luma.iter_mut().zip(&cover) {
        *l = if *c > 1e-4 { *l / *c } else { 0.0 };
    }
    Gray { w: nw, h: nh, luma, cover }
}

/// Averages areas when shrinking and interpolates when enlarging.
pub fn resize(src: &[f32], w: usize, h: usize, nw: usize, nh: usize) -> Vec<f32> {
    let columns = weights(w, nw);
    let mut narrow = vec![0.0f32; nw * h];
    for (out, row) in narrow.chunks_exact_mut(nw).zip(src.chunks_exact(w)) {
        for (o, (start, ws)) in out.iter_mut().zip(&columns) {
            *o = ws.iter().zip(&row[*start..]).map(|(a, b)| a * b).sum();
        }
    }
    let mut out = vec![0.0f32; nw * nh];
    for (o, (start, ws)) in out.chunks_exact_mut(nw).zip(weights(h, nh)) {
        for (k, weight) in ws.iter().enumerate() {
            let row = &narrow[(start + k) * nw..(start + k + 1) * nw];
            for (a, b) in o.iter_mut().zip(row) {
                *a += weight * b;
            }
        }
    }
    out
}

fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let ratio = from as f64 / to as f64;
    (0..to)
        .map(|i| {
            if ratio > 1.0 {
                let (a, b) = (i as f64 * ratio, ((i + 1) as f64 * ratio).min(from as f64));
                let first = (a as usize).min(from - 1);
                let last = (b.ceil() as usize).clamp(first + 1, from);
                let ws = (first..last)
                    .map(|p| (((p + 1) as f64).min(b) - (p as f64).max(a)).max(0.0) / (b - a))
                    .map(|v| v as f32)
                    .collect();
                (first, ws)
            } else {
                let c = ((i as f64 + 0.5) * ratio - 0.5).clamp(0.0, (from - 1) as f64);
                let first = c as usize;
                if first + 1 < from {
                    let f = c.fract() as f32;
                    (first, vec![1.0 - f, f])
                } else {
                    (first, vec![1.0])
                }
            }
        })
        .collect()
}
