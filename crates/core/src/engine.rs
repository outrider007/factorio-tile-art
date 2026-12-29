//! Runs the steps in order and repeats only those whose settings changed, so that moving a slider stays quick.

use image::RgbaImage;
use serde::{Deserialize, Serialize};

use crate::colors::{self, Found, Histogram, Palette};
use crate::mask::Mask;
use crate::params::{Background, Geometry, Params, Size, What};
use crate::raster::{self, Area, Gray};
use crate::{Error, MAX_SIDE, tone};

/// The result: which tile lies where.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    /// Row by row. 0 is empty, n is the n-th chosen tile.
    pub cells: Vec<u8>,
}

impl Grid {
    /// How many times each chosen tile is used.
    pub fn counts(&self) -> Vec<usize> {
        let mut counts = [0usize; 256];
        self.cells.iter().for_each(|c| counts[*c as usize] += 1);
        let used = counts.iter().rposition(|n| *n > 0).unwrap_or(0);
        counts[1..=used].to_vec()
    }

    pub fn total(&self) -> usize {
        self.cells.iter().filter(|c| **c != 0).count()
    }
}

/// What the page shows next to the picture.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub width: usize,
    pub height: usize,
    pub tiles: usize,
    /// Pieces that do not touch by an edge.
    pub pieces: usize,
    /// The threshold that was used, when there is a single one.
    pub threshold: Option<f32>,
    /// The mirror axis that was used, as a fraction of the size.
    pub axis: Option<f32>,
    /// With several tiles: the colors of the picture and their tiles.
    pub colors: Vec<Found>,
}

/// The value of a step with the settings it was made from.
struct Step<K, V> {
    made: Option<(K, V)>,
    /// Grows with every new value; steps that do not always run use it as their key.
    version: u32,
}

impl<K: PartialEq, V> Step<K, V> {
    const EMPTY: Self = Self { made: None, version: 0 };

    /// Returns true when the value had to be made again.
    fn update(&mut self, stale: bool, key: K, make: impl FnOnce() -> V) -> bool {
        if !stale && self.made.as_ref().is_some_and(|(k, _)| *k == key) {
            return false;
        }
        self.made = Some((key, make()));
        self.version += 1;
        true
    }

    fn value(&self) -> &V {
        &self.made.as_ref().expect("update() runs first").1
    }
}

pub struct Engine {
    source: RgbaImage,
    turned: Step<(Geometry, u32), RgbaImage>,
    subject: Step<Background, Gray>,
    scaled: Step<Size, Gray>,
    histogram: Step<u32, Histogram>,
    palette: Step<(u32, u32), Palette>,
    votes: Step<(u32, u32), Vec<u8>>,
    grid: Grid,
    info: Info,
    area: Area,
}

impl Engine {
    pub fn new(picture: &[u8]) -> Result<Self, Error> {
        Ok(Self::from_picture(raster::decode(picture)?))
    }

    pub fn from_picture(source: RgbaImage) -> Self {
        Self {
            source,
            turned: Step::EMPTY,
            subject: Step::EMPTY,
            scaled: Step::EMPTY,
            histogram: Step::EMPTY,
            palette: Step::EMPTY,
            votes: Step::EMPTY,
            grid: Grid::default(),
            info: Info::default(),
            area: (0, 0, 0, 0),
        }
    }

    /// The cropped and turned picture and the part of it that became tiles (left, top, width, height),
    /// for showing the original under the tiles. None before the first `render`.
    pub fn original(&self) -> Option<(&RgbaImage, Area)> {
        self.turned.made.as_ref().map(|(_, picture)| (picture, self.area))
    }

    /// Size of the picture in pixels.
    pub fn picture_size(&self) -> (u32, u32) {
        self.source.dimensions()
    }

    /// A small copy of the picture, for thumbnails.
    pub fn small(&self, side: u32) -> Self {
        Self::from_picture(raster::geometry(&self.source, &Geometry::default(), side))
    }

    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    pub fn info(&self) -> &Info {
        &self.info
    }

    pub fn render(&mut self, p: &Params) -> Result<&Grid, Error> {
        p.check()?;
        // work with about twice as many pixels as tiles, but not less than is good for clean edges
        let target = p.size.width.max(p.size.height.unwrap_or(0));
        let limit = if target > 2048 {
            MAX_SIDE
        } else if target > 1024 {
            4096
        } else {
            2048
        };

        let stale = self
            .turned
            .update(false, (p.geometry.clone(), limit), || raster::geometry(&self.source, &p.geometry, limit));
        let stale =
            self.subject.update(stale, p.background.clone(), || raster::separate(self.turned.value(), &p.background));
        let subject = self.subject.value();
        let area = if p.size.trim { raster::bounds(subject) } else { None }.unwrap_or((0, 0, subject.w, subject.h));
        self.area = area;
        let height = match p.size.height {
            Some(h) => h,
            None => {
                let h = (f64::from(p.size.width) * area.3 as f64 / area.2 as f64).round().max(1.0);
                if h > f64::from(MAX_SIDE) {
                    return Err(Error::Params(format!("the height would be {h} tiles, at most {MAX_SIDE} work")));
                }
                h as u32
            }
        };
        self.scaled
            .update(stale, p.size.clone(), || raster::scale(subject, area, p.size.width as usize, height as usize));
        let g = self.scaled.value();

        let mut found = vec![];
        let (mask, threshold, axis) = if let Some(c) = &p.colors {
            let picture = self.turned.value();
            self.histogram.update(false, self.subject.version, || colors::histogram(picture, subject));
            self.palette.update(false, (self.histogram.version, c.count), || {
                colors::palette(self.histogram.value(), c.count as usize)
            });
            self.votes.update(false, (self.palette.version, self.scaled.version), || {
                colors::vote(picture, subject, self.palette.value(), area, g.w, g.h)
            });
            found = colors::assign(self.palette.value(), c, &p.tone);
            let tile = |v: &u8| found.get(*v as usize).map_or(0, |f| f.tile);
            let cells = self.votes.value().iter().zip(&g.cover).map(|(v, c)| if *c >= 0.5 { tile(v) } else { 0 });
            let mut mask = Mask { w: g.w, h: g.h, cells: cells.collect() };
            let axis = colors::clean(&mut mask, &p.cleanup);
            (mask, None, axis)
        } else {
            let (mut mask, threshold) = if p.fill.what == What::Silhouette {
                tone::decide(&[], g, &p.fill)
            } else {
                tone::decide(&tone::adjust(g, &p.tone), g, &p.fill)
            };
            let axis = mask.mirror(&p.cleanup.symmetry);
            mask.repair(&p.cleanup);
            (mask, threshold, axis)
        };
        self.info = Info {
            width: mask.w,
            height: mask.h,
            tiles: mask.cells.iter().filter(|c| **c != 0).count(),
            pieces: mask.shape().piece_count(),
            threshold,
            axis,
            colors: found,
        };
        self.grid = Grid { w: mask.w, h: mask.h, cells: mask.cells };
        Ok(&self.grid)
    }
}
