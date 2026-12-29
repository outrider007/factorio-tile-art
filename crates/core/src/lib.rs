//! Turns pictures into Factorio tile blueprints. No I/O: the web page and the command line share this crate.

pub mod blueprint;
pub mod colors;
pub mod dump;
pub mod edit;
pub mod engine;
pub mod mask;
pub mod params;
pub mod presets;
pub mod raster;
pub mod sets;
mod tone;

pub use blueprint::BlueprintOptions;
pub use engine::{Engine, Grid, Info};
pub use params::Params;

/// Longest side of one blueprint the game accepts, in tiles.
pub const MAX_SIDE: u32 = 10_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The file is not a picture we can read.
    Image(String),
    /// A setting is out of range.
    Params(String),
    /// The game data dump cannot be read.
    Dump(String),
    /// The blueprint cannot be written.
    Blueprint(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Image(m) => write!(f, "picture: {m}"),
            Error::Params(m) => write!(f, "settings: {m}"),
            Error::Dump(m) => write!(f, "game data: {m}"),
            Error::Blueprint(m) => write!(f, "blueprint: {m}"),
        }
    }
}

impl std::error::Error for Error {}
