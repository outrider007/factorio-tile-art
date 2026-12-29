//! Ready-made settings. A preset only fills in the sliders, everything can be changed afterwards.

use serde::Serialize;

use crate::params::*;

#[derive(Debug, Clone, Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub name_en: &'static str,
    pub name_cs: &'static str,
    pub params: Params,
}

pub fn all() -> Vec<Preset> {
    let removed = |keep_largest| Background { mode: BackgroundMode::Auto, keep_largest, ..Background::default() };
    let width = |width| Size { width, ..Size::default() };
    let fill = |what, threshold| Fill { what, threshold, ..Fill::default() };
    let local = |radius, offset| Threshold::Local { radius, offset };
    let colors = |count| Some(Colors { count, ..Colors::default() });
    let photo = Tone { contrast: 0.15, sharpen: 0.5, ..Tone::default() };
    // noses of ships in top views mostly point to the side
    let mirror = || Symmetry { axis: Axis::Horizontal, source: Half::First, center: None };
    let make = |id, name_en, name_cs, params| Preset { id, name_en, name_cs, params };
    vec![
        make(
            "logo",
            "Logo, sharp",
            "Logo ostré",
            Params {
                background: removed(false),
                size: width(150),
                cleanup: Cleanup { specks: 2, holes: 1, ..Cleanup::default() },
                ..Params::default()
            },
        ),
        make(
            "logo-detail",
            "Logo with fine details",
            "Logo s jemnými detaily",
            Params {
                background: removed(false),
                size: width(250),
                tone: Tone { sharpen: 1.0, ..Tone::default() },
                ..Params::default()
            },
        ),
        make(
            "logo-light",
            "Light logo on a dark ground",
            "Světlé logo na tmavém pozadí",
            Params {
                background: Background { from_edges: false, ..removed(false) },
                size: width(150),
                fill: fill(What::Light, Threshold::Auto),
                cleanup: Cleanup { specks: 2, holes: 1, ..Cleanup::default() },
                ..Params::default()
            },
        ),
        make(
            "logo-cutout",
            "Logo cut out",
            "Vyříznuté logo",
            Params {
                size: Size { trim: false, ..width(150) },
                fill: fill(What::Light, Threshold::Auto),
                cleanup: Cleanup { specks: 4, holes: 2, ..Cleanup::default() },
                ..Params::default()
            },
        ),
        make(
            "outline",
            "Outline only",
            "Jen obrys",
            Params {
                background: removed(true),
                size: width(150),
                fill: fill(What::Silhouette, Threshold::Auto),
                cleanup: Cleanup { holes: 50, smooth: 1, outline: 2, ..Cleanup::default() },
                ..Params::default()
            },
        ),
        make(
            "lettering",
            "Lettering",
            "Nápis",
            Params {
                background: removed(false),
                size: width(200),
                tone: Tone { sharpen: 0.5, ..Tone::default() },
                cleanup: Cleanup { specks: 3, min_thickness: 2, ..Cleanup::default() },
                ..Params::default()
            },
        ),
        make(
            "ship",
            "Ship silhouette",
            "Silueta lodi",
            Params {
                background: removed(true),
                size: width(150),
                fill: fill(What::Silhouette, Threshold::Auto),
                cleanup: Cleanup { holes: 30, smooth: 1, connect: 3, ..Cleanup::default() },
                ..Params::default()
            },
        ),
        make(
            "ship-detail",
            "Ship with inner details",
            "Loď s vnitřními detaily",
            Params {
                background: removed(true),
                size: width(250),
                tone: Tone { gamma: 2.0, ..Tone::default() },
                fill: Fill { rim: 2, ..fill(What::Light, local(5, 0.08)) },
                cleanup: Cleanup { specks: 3, holes: 1, ..Cleanup::default() },
                ..Params::default()
            },
        ),
        make(
            "ship-mirror",
            "Symmetrical ship",
            "Souměrná loď",
            Params {
                background: removed(true),
                size: width(250),
                tone: Tone { gamma: 2.0, ..Tone::default() },
                fill: Fill { rim: 2, ..fill(What::Light, local(5, 0.08)) },
                cleanup: Cleanup { symmetry: mirror(), specks: 3, holes: 1, ..Cleanup::default() },
                ..Params::default()
            },
        ),
        make(
            "ship-lines",
            "Ship, lines only",
            "Loď, jen čáry",
            Params {
                background: removed(true),
                size: width(250),
                tone: Tone { sharpen: 0.5, ..Tone::default() },
                fill: Fill { rim: 2, ..fill(What::Dark, local(4, 0.05)) },
                cleanup: Cleanup { specks: 8, ..Cleanup::default() },
                ..Params::default()
            },
        ),
        make(
            "ship-floor",
            "Ship to build on",
            "Loď na stavění",
            Params {
                background: removed(true),
                size: width(200),
                fill: fill(What::Silhouette, Threshold::Auto),
                cleanup: Cleanup { holes: 200, smooth: 2, min_thickness: 4, connect: 4, ..Cleanup::default() },
                ..Params::default()
            },
        ),
        make(
            "drawing",
            "Technical drawing",
            "Technický výkres",
            Params {
                size: width(300),
                fill: fill(What::Dark, local(12, 0.08)),
                cleanup: Cleanup { specks: 3, ..Cleanup::default() },
                ..Params::default()
            },
        ),
        make(
            "pixel-art",
            "Pixel art 1:1",
            "Pixel art 1:1",
            Params {
                // the page sets the width to the width of the picture
                size: Size { trim: false, ..width(64) },
                ..Params::default()
            },
        ),
        make(
            "sketch",
            "Pencil sketch",
            "Kresba tužkou",
            Params {
                size: width(250),
                tone: Tone { contrast: 0.2, sharpen: 0.5, ..Tone::default() },
                fill: fill(What::Dark, local(20, 0.05)),
                cleanup: Cleanup { specks: 4, ..Cleanup::default() },
                ..Params::default()
            },
        ),
        make(
            "photo",
            "Photo, dithered",
            "Fotka s ditheringem",
            Params {
                size: width(250),
                tone: photo.clone(),
                fill: Fill { dither: Dither::Atkinson, ..fill(What::Dark, Threshold::Fixed(0.5)) },
                ..Params::default()
            },
        ),
        make(
            "photo-pattern",
            "Photo as a pattern",
            "Fotka se vzorem",
            Params {
                size: width(200),
                tone: photo.clone(),
                fill: Fill { dither: Dither::Bayer4, ..fill(What::Dark, Threshold::Fixed(0.5)) },
                ..Params::default()
            },
        ),
        make(
            "poster",
            "Photo as a poster",
            "Fotka jako plakát",
            Params {
                size: width(200),
                tone: photo,
                cleanup: Cleanup { specks: 20, holes: 20, smooth: 2, ..Cleanup::default() },
                ..Params::default()
            },
        ),
        // several tiles; the page adds the tiles
        make(
            "color-logo",
            "Logo in colors",
            "Logo v barvách",
            Params {
                background: removed(false),
                size: width(150),
                cleanup: Cleanup { specks: 4, ..Cleanup::default() },
                colors: colors(6),
                ..Params::default()
            },
        ),
        make(
            "color-ship",
            "Ship in colors",
            "Loď v barvách",
            Params {
                background: removed(true),
                size: width(250),
                cleanup: Cleanup { specks: 3, holes: 1, ..Cleanup::default() },
                colors: colors(8),
                ..Params::default()
            },
        ),
        make(
            "color-mirror",
            "Symmetrical ship in colors",
            "Souměrná loď v barvách",
            Params {
                background: removed(true),
                size: width(250),
                cleanup: Cleanup { symmetry: mirror(), specks: 3, holes: 1, ..Cleanup::default() },
                colors: colors(8),
                ..Params::default()
            },
        ),
        make(
            "color-icon",
            "Small icon in colors",
            "Malá barevná ikona",
            Params {
                background: removed(false),
                size: width(64),
                cleanup: Cleanup { specks: 4, holes: 2, ..Cleanup::default() },
                colors: colors(6),
                ..Params::default()
            },
        ),
        make(
            "color-detail",
            "Many colors, all details",
            "Hodně barev a detailů",
            Params { background: removed(false), size: width(300), colors: colors(16), ..Params::default() },
        ),
        make(
            "color-poster",
            "Poster, large areas",
            "Plakát, velké plochy",
            Params {
                size: width(200),
                cleanup: Cleanup { specks: 20, holes: 20, smooth: 2, ..Cleanup::default() },
                colors: colors(5),
                ..Params::default()
            },
        ),
        make(
            "color-photo",
            "Photo in colors",
            "Fotka v barvách",
            Params {
                size: width(250),
                cleanup: Cleanup { specks: 2, ..Cleanup::default() },
                colors: colors(20),
                ..Params::default()
            },
        ),
        make(
            "color-pixel-art",
            "Color pixel art 1:1",
            "Barevný pixel art 1:1",
            Params { size: Size { trim: false, ..width(64) }, colors: colors(32), ..Params::default() },
        ),
    ]
}

pub fn find(id: &str) -> Option<Preset> {
    all().into_iter().find(|p| p.id == id)
}
