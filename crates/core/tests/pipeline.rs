//! The whole way from a picture to tiles, on drawn pictures.

use image::{Rgba, RgbaImage};
use tile_art_core::params::*;
use tile_art_core::{Engine, Params, presets};

const BLACK: Rgba<u8> = Rgba([0, 0, 0, 255]);

/// A dim ship on black, lit from above, with a caption in the corner.
fn ship() -> RgbaImage {
    RgbaImage::from_fn(400, 200, |x, y| {
        let (dx, dy) = ((x as f32 - 200.0) / 150.0, (y as f32 - 90.0) / 60.0);
        if dx * dx + dy * dy < 1.0 {
            let v = if y < 90 { 200 } else { 30 };
            Rgba([v, v, v, 255])
        } else if y > 185 && x > 300 && x % 4 < 2 {
            Rgba([180, 180, 180, 255])
        } else {
            BLACK
        }
    })
}

fn preset(id: &str) -> Params {
    presets::find(id).unwrap().params
}

/// A black, a gray, a red and a blue tile.
fn colors(count: u32) -> Colors {
    let tile = |color| TileColor { color, on: true };
    let tiles = vec![tile([20; 3]), tile([128; 3]), tile([160, 40, 30]), tile([40, 60, 160])];
    Colors { count, tiles, ..Colors::default() }
}

fn png(p: &RgbaImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    p.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn silhouette_keeps_the_dark_half_and_drops_the_caption() {
    let mut e = Engine::new(&png(&ship())).unwrap();
    let mut p = preset("ship");
    p.size.width = 100;
    e.render(&p).unwrap();
    let i = e.info();
    assert_eq!((i.width, i.height, i.pieces), (100, 40, 1));
    let ellipse = std::f32::consts::PI * 50.0 * 20.0;
    assert!((i.tiles as f32 - ellipse).abs() < ellipse * 0.03, "{} tiles, expected {ellipse}", i.tiles);
}

#[test]
fn repeated_steps_give_the_same_as_a_fresh_start() {
    let picture = ship();
    let mut kept = Engine::from_picture(picture.clone());
    let changes: [fn(&mut Params); 19] = [
        |_| {},
        |p| p.tone.gamma = 1.4,
        |p| p.size.width = 77,
        |p| p.background.tolerance = 0.2,
        |p| p.background.keep_largest = false,
        |p| p.geometry.quarter_turns = 1,
        |p| p.geometry.angle = 7.5,
        |p| p.size.trim = false,
        |p| p.geometry.crop = Some([0.1, 0.1, 0.6, 0.7]),
        |p| p.fill.what = What::Dark,
        |p| p.size.height = Some(33),
        |p| p.background.mode = BackgroundMode::Color([30, 30, 30]),
        |p| p.colors = Some(colors(4)),
        |p| p.size.width = 60,
        |p| p.colors.as_mut().unwrap().count = 2,
        |p| p.colors = None,
        // the steps for colors do not run here and must notice it afterwards
        |p| p.background.mode = BackgroundMode::Keep,
        |p| p.geometry.flip_x = true,
        |p| p.colors = Some(colors(2)),
    ];
    let mut p = preset("ship-detail");
    for (i, change) in changes.iter().enumerate() {
        change(&mut p);
        let fresh = Engine::from_picture(picture.clone()).render(&p).unwrap().clone();
        assert_eq!(*kept.render(&p).unwrap(), fresh, "after change {i}");
    }
}

#[test]
fn all_presets_work_and_survive_json() {
    for mut preset in presets::all() {
        if let Some(c) = &mut preset.params.colors {
            c.tiles = colors(0).tiles;
        }
        let text = serde_json::to_string(&preset.params).unwrap();
        assert_eq!(serde_json::from_str::<Params>(&text).unwrap(), preset.params, "{}", preset.id);
        for picture in [ship(), RgbaImage::from_pixel(1, 1, BLACK), RgbaImage::new(5, 3)] {
            Engine::from_picture(picture).render(&preset.params).unwrap();
        }
    }
}

#[test]
fn pixel_art_is_exact() {
    let art =
        RgbaImage::from_fn(16, 9, |x, y| if (x * 5 + y * 3) % 7 < 3 { BLACK } else { Rgba([250, 250, 250, 255]) });
    let mut p = preset("pixel-art");
    p.size.width = 16;
    let mut e = Engine::from_picture(art.clone());
    let grid = e.render(&p).unwrap();
    let expected: Vec<u8> = art.pixels().map(|c| u8::from(*c == BLACK)).collect();
    assert_eq!((grid.w, grid.h, &grid.cells), (16, 9, &expected));
}

#[test]
fn colored_areas_get_their_tiles_without_wrong_ones_on_edges() {
    // red and blue halves on white with a small gray square; the edges fall between tiles
    let flag = RgbaImage::from_fn(600, 400, |x, y| match (x, y) {
        (280..320, 180..220) => Rgba([128, 128, 128, 255]),
        (53..547, 41..203) => Rgba([220, 20, 20, 255]),
        (53..547, 203..361) => Rgba([20, 40, 220, 255]),
        _ => Rgba([255; 4]),
    });
    let mut p = Params { colors: Some(colors(8)), ..Params::default() };
    p.background.mode = BackgroundMode::Auto;
    p.size.width = 97;
    let mut e = Engine::new(&png(&flag)).unwrap();
    let grid = e.render(&p).unwrap().clone();
    let i = e.info();
    assert_eq!((i.colors.len(), i.pieces, i.tiles), (3, 1, grid.w * grid.h), "{:?}", i.colors);
    let share = |n: usize| grid.counts()[n] as f32 / i.tiles as f32;
    assert_eq!(grid.counts()[0], 0);
    assert!((share(1) - 0.0101).abs() < 0.002 && (share(2) - 0.5).abs() < 0.01 && (share(3) - 0.49).abs() < 0.01);
    // a color without a tile leaves a hole
    p.colors.as_mut().unwrap().pins = vec![Pin { color: [128; 3], tile: 0 }];
    let hole = e.render(&p).unwrap().counts();
    assert_eq!((hole[1], hole[2], hole[3]), (0, grid.counts()[2], grid.counts()[3]));
}

#[test]
fn transparent_places_stay_empty() {
    let disc = RgbaImage::from_fn(60, 60, |x, y| {
        let inside = (x as f32 - 29.5).hypot(y as f32 - 29.5) < 25.0;
        if inside { BLACK } else { Rgba([0, 0, 0, 0]) }
    });
    for mode in [BackgroundMode::Keep, BackgroundMode::Auto] {
        let mut p = Params::default();
        p.background.mode = mode;
        p.size.width = 50;
        p.fill.threshold = Threshold::Fixed(0.5);
        let mut e = Engine::from_picture(disc.clone());
        assert_eq!(e.render(&p).unwrap().cells[0], 0);
        assert!((1900..2030).contains(&e.info().tiles), "{:?}", e.info());
    }
}

#[test]
fn turning_and_flipping() {
    let corner = RgbaImage::from_fn(20, 10, |x, y| if x < 5 && y < 5 { BLACK } else { Rgba([255; 4]) });
    let filled = |g: Geometry| {
        let turned = g.quarter_turns % 2 == 1;
        let p = Params {
            geometry: g,
            size: Size { width: if turned { 10 } else { 20 }, height: None, trim: false },
            ..Params::default()
        };
        let mut e = Engine::from_picture(corner.clone());
        let g = e.render(&p).unwrap();
        let first = g.cells.iter().position(|c| *c == 1).unwrap();
        (first % g.w, first / g.w, g.total())
    };
    assert_eq!(filled(Geometry::default()), (0, 0, 25));
    assert_eq!(filled(Geometry { quarter_turns: 1, ..Default::default() }), (5, 0, 25));
    assert_eq!(filled(Geometry { flip_x: true, ..Default::default() }), (15, 0, 25));
    assert_eq!(filled(Geometry { flip_y: true, ..Default::default() }), (0, 5, 25));
}

#[test]
fn bad_input_is_an_error_not_a_crash() {
    assert!(Engine::new(b"this is not a picture").is_err());
    let mut e = Engine::from_picture(ship());
    let changes: [fn(&mut Params); 8] = [
        |p| p.size.width = 0,
        |p| p.size.width = 10_001,
        |p| p.tone.gamma = f32::NAN,
        |p| p.cleanup.grow = i32::MIN,
        |p| p.colors = Some(Colors::default()),
        |p| p.colors = Some(colors(0)),
        |p| p.colors = Some(Colors { pins: vec![Pin { color: [0; 3], tile: 5 }], ..colors(3) }),
        |p| p.geometry.crop = Some([0.0, 0.0, 0.01, 1.0]).inspect(|_| p.size.width = 10_000),
    ];
    for change in changes {
        let mut p = Params { size: Size { trim: false, ..Size::default() }, ..Params::default() };
        change(&mut p);
        assert!(e.render(&p).is_err());
    }
}
