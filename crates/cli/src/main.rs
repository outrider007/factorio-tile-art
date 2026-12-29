//! Command line for development: pictures to blueprints, tile lists from game data, timing.

use std::time::Instant;

use tile_art_core::params::{Threshold, TileColor, What};
use tile_art_core::{BlueprintOptions, Engine, Grid, Params, blueprint, dump, presets, sets};

const HELP: &str = "\
tile-art make PICTURE [--preset ID] [--params FILE.json] [--width N] [--tile NAME] [--tiles LIST.json]
              [--use NAME,NAME... (color presets)]
              [--part N] [--label TEXT] [--out FILE] [--preview FILE.png] [--rows FILE]
tile-art presets             list of the presets with their settings
tile-art tiles DUMP.json     placeable tiles from data-raw-dump.json
tile-art bench PICTURE       timing of the steps";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("make") if args.len() > 1 => make(&args[1], &args[2..]),
        Some("presets") => presets_list(),
        Some("tiles") if args.len() == 2 => tiles(&args[1]),
        Some("bench") if args.len() == 2 => bench(&args[1]),
        _ => Err(HELP.into()),
    };
    if let Err(e) = done {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn make(picture: &str, options: &[String]) -> Result<()> {
    let mut params = presets::find("logo").expect("exists").params;
    let mut o = BlueprintOptions::default();
    let mut tile = "concrete".to_string();
    let mut tiles = sets::base();
    let mut only: Option<Vec<String>> = None;
    let (mut out, mut preview, mut rows, mut width) = (None, None, None, None);
    for pair in options.chunks(2) {
        let [key, value] = pair else { return Err(format!("{} needs a value", pair[0]).into()) };
        match key.as_str() {
            "--preset" => params = presets::find(value).ok_or("unknown preset, see `tile-art presets`")?.params,
            "--params" => params = serde_json::from_slice(&std::fs::read(value)?)?,
            "--width" => width = Some(value.parse()?),
            "--tile" => tile = value.clone(),
            "--tiles" => tiles = serde_json::from_slice(&std::fs::read(value)?)?,
            "--use" => only = Some(value.split(',').map(String::from).collect()),
            "--part" => o.part = value.parse()?,
            "--label" => o.label = value.clone(),
            "--out" => out = Some(value),
            "--preview" => preview = Some(value),
            "--rows" => rows = Some(value),
            _ => return Err(format!("unknown option {key}\n{HELP}").into()),
        }
    }
    if let Some(w) = width {
        params.size.width = w;
    }
    if let Some(c) = &mut params.colors {
        if let Some(names) = &only {
            tiles.retain(|t| names.contains(&t.name));
        }
        tiles.retain(|t| t.ground);
        c.tiles = tiles.iter().map(|t| TileColor { color: t.color, on: true }).collect();
    } else {
        tiles.retain(|t| t.name == tile);
    }
    if tiles.is_empty() {
        return Err("unknown tile".into());
    }
    let mut engine = Engine::new(&std::fs::read(picture)?)?;
    let grid = engine.render(&params)?.clone();
    if let Some(path) = preview {
        save_preview(&grid, &tiles, path)?;
    }
    if let Some(path) = rows {
        // one letter per kind of tile, see tools/game_test.sh
        const LETTERS: &[u8] = b".#abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let names: Vec<&str> = tiles.iter().map(|t| t.name.as_str()).collect();
        let mut text = format!("{}\n", names.join(","));
        for row in grid.cells.chunks(grid.w) {
            text.extend(row.iter().map(|c| char::from(*LETTERS.get(*c as usize).unwrap_or(&b'?'))));
            text.push('\n');
        }
        std::fs::write(path, text)?;
    }
    let text = blueprint::encode(&grid, &tiles, &o)?;
    eprintln!("{} blueprint_chars={}", serde_json::to_string(engine.info())?, text.len());
    match out {
        Some(path) => std::fs::write(path, text)?,
        None => println!("{text}"),
    }
    Ok(())
}

fn save_preview(g: &Grid, tiles: &[dump::Tile], path: &str) -> Result<()> {
    let zoom = (1200 / g.w.max(g.h)).max(1) as u32;
    // map colors are dark, so the ground of the preview is light
    image::RgbImage::from_fn(g.w as u32 * zoom, g.h as u32 * zoom, |x, y| {
        let cell = g.cells[(y / zoom) as usize * g.w + (x / zoom) as usize];
        image::Rgb(if cell == 0 { [225, 222, 214] } else { tiles[cell as usize - 1].color })
    })
    .save(path)?;
    Ok(())
}

fn presets_list() -> Result<()> {
    println!("{}", serde_json::to_string_pretty(&presets::all())?);
    Ok(())
}

fn tiles(path: &str) -> Result<()> {
    let list = dump::tiles(&std::fs::read(path)?)?;
    let lines: Vec<String> =
        list.iter().map(|t| Ok(format!("  {}", serde_json::to_string(t)?))).collect::<Result<_>>()?;
    println!("[\n{}\n]", lines.join(",\n"));
    Ok(())
}

/// Median time of a few runs in milliseconds.
fn time(mut run: impl FnMut(usize)) -> f64 {
    let mut times: Vec<f64> = (0..7)
        .map(|i| {
            let t = Instant::now();
            run(i);
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[3]
}

fn bench(path: &str) -> Result<()> {
    let bytes = std::fs::read(path)?;
    println!("open the picture {:9.2} ms", time(|_| drop(Engine::new(&bytes))));
    let mut engine = Engine::new(&bytes)?;
    for width in [256u32, 1000] {
        for id in ["ship", "ship-detail", "logo", "photo", "color-ship", "color-photo"] {
            let mut p: Params = presets::find(id).expect("exists").params;
            if let Some(c) = &mut p.colors {
                c.tiles = sets::base().iter().map(|t| TileColor { color: t.color, on: true }).collect();
            }
            p.size.width = width;
            p.size.height = Some(width);
            let base = p.clone();
            let mut step = |change: &dyn Fn(&mut Params, f32)| {
                time(|i| {
                    let mut p = base.clone();
                    change(&mut p, i as f32 * 0.01 + 0.01);
                    engine.render(&p).expect("settings are valid");
                })
            };
            let tone = step(&|p, d| {
                p.tone.brightness += d;
                if p.fill.what != What::Silhouette && p.fill.threshold == Threshold::Auto {
                    p.tone.contrast += d;
                }
            });
            let size = step(&|p, d| p.size.width += (d * 100.0) as u32);
            let background = step(&|p, d| p.background.tolerance += d);
            println!(
                "{width:4} x {width:<4} {id:12} brightness {tone:8.2} ms   size {size:8.2} ms   background {background:8.2} ms"
            );
        }
        let grid = engine.grid().clone();
        let o = BlueprintOptions::default();
        let tiles = sets::base();
        let ms = time(|_| drop(blueprint::encode(&grid, &tiles, &o).expect("all tiles are known")));
        println!("{width:4} x {width:<4} blueprint of {} tiles {ms:.2} ms", grid.total());
    }
    Ok(())
}
