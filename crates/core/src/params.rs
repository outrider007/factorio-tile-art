//! All settings of the conversion. They are plain data, so presets, the web page and later MCP use the same ones.

use serde::{Deserialize, Serialize};

use crate::{Error, MAX_SIDE};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Params {
    pub geometry: Geometry,
    pub background: Background,
    pub size: Size,
    pub tone: Tone,
    pub fill: Fill,
    pub cleanup: Cleanup,
    /// Several tiles at once. `fill` is not used then.
    pub colors: Option<Colors>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Geometry {
    /// Left, top, width, height as fractions of the picture, before rotation.
    pub crop: Option<[f32; 4]>,
    /// Clockwise turns by 90 degrees.
    pub quarter_turns: u8,
    /// Fine clockwise rotation in degrees, -45 to 45.
    pub angle: f32,
    pub flip_x: bool,
    pub flip_y: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Background {
    pub mode: BackgroundMode,
    /// How far from the background color still counts as background, 0 to 1.
    pub tolerance: f32,
    /// Only background connected to the edge of the picture. Off: the color is removed everywhere.
    pub from_edges: bool,
    /// Drop everything but the largest piece, for example captions.
    pub keep_largest: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundMode {
    /// Only transparent places are background.
    #[default]
    Keep,
    /// The color is taken from the edges of the picture.
    Auto,
    Color([u8; 3]),
}

impl Default for Background {
    fn default() -> Self {
        Self { mode: BackgroundMode::Keep, tolerance: 0.055, from_edges: true, keep_largest: false }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Size {
    pub width: u32,
    /// None keeps the proportions.
    pub height: Option<u32>,
    /// Cut empty margins first, so the size is the size of the subject.
    pub trim: bool,
}

impl Default for Size {
    fn default() -> Self {
        Self { width: 150, height: None, trim: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tone {
    /// -1 to 1
    pub brightness: f32,
    /// -1 to 1
    pub contrast: f32,
    /// 0.1 to 10, 1 changes nothing
    pub gamma: f32,
    /// 0 to 5
    pub sharpen: f32,
}

impl Default for Tone {
    fn default() -> Self {
        Self { brightness: 0.0, contrast: 0.0, gamma: 1.0, sharpen: 0.0 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fill {
    pub what: What,
    pub threshold: Threshold,
    pub dither: Dither,
    /// 0 to 1
    pub dither_strength: f32,
    /// Always fill this many tiles along the edge of the subject, so that its shape stays closed.
    pub rim: u32,
}

/// Which places get a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// Dark places, for dark drawings on a light ground.
    #[default]
    Dark,
    /// Light places.
    Light,
    /// Everything that is not background.
    Silhouette,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Threshold {
    /// Computed from the picture (Otsu).
    #[default]
    Auto,
    /// 0 to 1
    Fixed(f32),
    /// Darker than the surroundings by `offset` counts as dark. Finds lines in shadows as well.
    Local { radius: u32, offset: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dither {
    #[default]
    None,
    FloydSteinberg,
    Atkinson,
    Bayer4,
    Bayer8,
    Noise,
}

impl Default for Fill {
    fn default() -> Self {
        Self { what: What::Dark, threshold: Threshold::Auto, dither: Dither::None, dither_strength: 1.0, rim: 0 }
    }
}

/// Repairs on the tile grid, applied in the order of the fields.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cleanup {
    pub symmetry: Symmetry,
    /// Remove pieces of at most this many tiles.
    pub specks: u32,
    /// Fill enclosed holes of at most this many tiles.
    pub holes: u32,
    /// Rounds of edge smoothing.
    pub smooth: u32,
    /// Widen lines thinner than this.
    pub min_thickness: u32,
    /// Grow (positive) or shrink (negative) the shape by this many tiles.
    pub grow: i32,
    pub keep_largest: bool,
    /// Join separate pieces with bridges of this width, 0 is off.
    pub connect: u32,
    /// Keep only an outline of this thickness, 0 is off.
    pub outline: u32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Symmetry {
    pub axis: Axis,
    pub source: Half,
    /// Position of the axis as a fraction of the size, None finds it.
    pub center: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    #[default]
    None,
    /// The axis is a horizontal line: top and bottom are mirrored.
    Horizontal,
    /// The axis is a vertical line: left and right are mirrored.
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Half {
    /// A tile on either side counts for both.
    #[default]
    Both,
    /// Copy the top or left half.
    First,
    /// Copy the bottom or right half.
    Second,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Colors {
    /// How many colors to look for in the picture, at most.
    pub count: u32,
    /// Fit the brightness of the picture to the range that the tiles have.
    pub stretch: bool,
    /// All tiles of the set. The numbers in the grid are positions in this list, from 1.
    pub tiles: Vec<TileColor>,
    /// Manual choices.
    pub pins: Vec<Pin>,
}

impl Default for Colors {
    fn default() -> Self {
        Self { count: 6, stretch: true, tiles: vec![], pins: vec![] }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TileColor {
    pub color: [u8; 3],
    /// Off: the tile must not be used.
    pub on: bool,
}

/// This color of the picture always gets this tile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub color: [u8; 3],
    /// The n-th tile, 0 leaves the place empty.
    pub tile: u8,
}

impl Params {
    /// Checks ranges, so that nothing later can overflow or run for minutes.
    pub fn check(&self) -> Result<(), Error> {
        fn range(name: &str, v: f32, lo: f32, hi: f32) -> Result<(), Error> {
            if v.is_finite() && (lo..=hi).contains(&v) {
                Ok(())
            } else {
                Err(Error::Params(format!("{name} must be between {lo} and {hi}")))
            }
        }
        let max = MAX_SIDE as f32;
        range("width", self.size.width as f32, 1.0, max)?;
        range("height", self.size.height.unwrap_or(1) as f32, 1.0, max)?;
        if let Some([x, y, w, h]) = self.geometry.crop {
            range("crop left", x, 0.0, 1.0)?;
            range("crop top", y, 0.0, 1.0)?;
            range("crop width", w, 0.0, 1.0)?;
            range("crop height", h, 0.0, 1.0)?;
        }
        range("angle", self.geometry.angle, -45.0, 45.0)?;
        range("background tolerance", self.background.tolerance, 0.0, 1.0)?;
        range("brightness", self.tone.brightness, -1.0, 1.0)?;
        range("contrast", self.tone.contrast, -1.0, 1.0)?;
        range("gamma", self.tone.gamma, 0.1, 10.0)?;
        range("sharpen", self.tone.sharpen, 0.0, 5.0)?;
        range("dither strength", self.fill.dither_strength, 0.0, 1.0)?;
        match self.fill.threshold {
            Threshold::Auto => {}
            Threshold::Fixed(t) => range("threshold", t, 0.0, 1.0)?,
            Threshold::Local { radius, offset } => {
                range("local radius", radius as f32, 1.0, 1000.0)?;
                range("local offset", offset, -1.0, 1.0)?;
            }
        }
        range("rim", self.fill.rim as f32, 0.0, 50.0)?;
        if let Some(c) = &self.colors {
            range("number of colors", c.count as f32, 1.0, 32.0)?;
            range("number of tiles", c.tiles.len() as f32, 1.0, 254.0)?;
            range(
                "tile of a color",
                c.pins.iter().map(|p| p.tile).max().unwrap_or(0).into(),
                0.0,
                c.tiles.len() as f32,
            )?;
            if !c.tiles.iter().any(|t| t.on) {
                return Err(Error::Params("at least one tile must be allowed".into()));
            }
        }
        let c = &self.cleanup;
        range("smooth", c.smooth as f32, 0.0, 20.0)?;
        range("min thickness", c.min_thickness as f32, 0.0, 50.0)?;
        range("grow", c.grow as f32, -50.0, 50.0)?;
        range("connect", c.connect as f32, 0.0, 50.0)?;
        range("outline", c.outline as f32, 0.0, 50.0)?;
        range("symmetry center", c.symmetry.center.unwrap_or(0.5), 0.0, 1.0)
    }
}
