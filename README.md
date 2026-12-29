# factorio-tile-art

**English** · [Česky](README.cs.md)

Turns a picture into a Factorio blueprint made of floor tiles. Made mainly for logos and top views of spaceships.

It is a web page that runs in your browser, pictures are never uploaded. It has no public address yet, so for now you
[build it yourself](#build-it-yourself) with two commands.

![The page: a ship made of blue, white, gray and black concrete, drawing tools on the left, presets below, settings on the right](docs/page.png)

| Picture | Tiles |
| --- | --- |
| ![A drawn spaceship on a dark ground](examples/ship.png) | ![The same ship as tiles, with inner details](examples/ship-tiles.png) |

Status: early. The blueprints are tested in the real game, Factorio 2.0 and 2.1; the page in Chrome and Firefox, not yet in Safari.

- Removes a plain background, also when half of the ship is in the shadow, and drops captions around it.
- Settings for size, crop, rotation, brightness, contrast, gamma, threshold, dithering, symmetry, outlines, line thickness and joining of
  separate pieces, and presets to start from. The result changes while you move a slider.
- One tile, or several colors: choose which tiles may be used and which tile each color of the picture gets. With the mod Color Coding
  there are 36 more colors.
- An editor for corrections: pencil, lines, shapes, fill, selection, mirrored drawing. Your drawing stays when you change the settings.
- Opens blueprints with tiles from the game, saves projects to a file and continues where the page was closed.
- Works without the internet after the first visit and can be installed as an app from the menu of the browser.
- Large pictures can be split into a blueprint book whose parts snap to a common grid.

## Tiles

| Set | Tested in the game |
| --- | --- |
| Base game | 2.0 and 2.1 |
| Color Coding (36 colored tiles, a checkbox) | 2.0 and 2.1 |
| Krastorio 2 | 2.1 |
| Space Age | 2.0 and 2.1 |

**Any other mod, for example Space Exploration:** the page reads the tiles from your own game. Run the game once with the option
`--dump-data` (in Steam: Properties, Launch Options), remove the option again, then drop `script-output/data-raw-dump.json` from the
[user data folder](https://wiki.factorio.com/Application_directory#User_data_directory) on the page. The file stays on your computer.

Only stone path, concrete and similar tiles can be mixed in one picture. The others, such as landfill, have their own rules about where
they can be placed.

## Build it yourself

It needs a current [Rust](https://rustup.rs) and [Trunk](https://github.com/trunk-rs/trunk).

```sh
rustup target add wasm32-unknown-unknown
cd crates/web && trunk serve --release
```

Then open http://127.0.0.1:8080.

There is also a command line for development:

```sh
cargo run --release -p tile-art -- make examples/ship.png --preset ship-detail --width 200 --out blueprint.txt --preview preview.png
```

Then import the text of `blueprint.txt` in the game. `tile-art presets` lists the presets with all their settings.

## Parts

- `crates/core`: the whole conversion, without any input or output, so that it also runs in a browser as WebAssembly.
- `crates/web`: the page, written in Leptos. The conversion runs in a web worker.
- `crates/cli`: the command line for development.
- `tools/test.sh`: all checks. They also click through the page in a real browser and build the blueprints in the official headless
  servers of Factorio.

Names and map colors of the tiles come from the data of the game and of the mods [Krastorio 2](https://mods.factorio.com/mod/Krastorio2) and
[Color Coding](https://mods.factorio.com/mod/color-coding). No graphics of the game or of mods are included.

[MIT license](LICENSE); libraries in the page have [their own](crates/web/public/licenses.txt). Independent project, not affiliated with or endorsed by Wube Software. Factorio is a trademark of its owner.
