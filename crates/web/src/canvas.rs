//! The canvas: painting tiles, rulers, moving around and drawing with the mouse, a pen or fingers.

use std::cell::RefCell;
use std::sync::Arc;

use leptos::prelude::*;
use tile_art_core::Grid;
use tile_art_core::dump::Tile;
use tile_art_core::edit::{Command, KEEP, Layer, Pen, Point};
use tile_art_core::raster::Area;
use wasm_bindgen::prelude::*;
use wasm_bindgen::{Clamped, JsCast};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlElement, ImageData, PointerEvent, WheelEvent};

use crate::app::{App, Ground, Tool};

const RULER: f64 = 24.0;
const MARK: &str = "#f0c02c";
const STRIPE: &str = "#26241f";

impl Ground {
    fn color(self) -> &'static str {
        match self {
            Ground::Grass => "#4b4a2d",
            Ground::Sand => "#b49a6c",
            Ground::Space => "#15161b",
            Ground::White => "#dddcd8",
        }
    }
}

struct Layered {
    canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
}

impl Layered {
    fn new() -> Self {
        Self::of(document().create_element("canvas").expect("the page can make a canvas").unchecked_into())
    }

    fn of(canvas: HtmlCanvasElement) -> Self {
        let ctx = canvas.get_context("2d").ok().flatten().expect("the browser can draw").unchecked_into();
        Self { canvas, ctx }
    }

    fn resize(&self, w: u32, h: u32) {
        self.canvas.set_width(w);
        self.canvas.set_height(h);
    }

    fn put(&self, w: usize, h: usize, pixels: &[u8]) {
        self.resize(w as u32, h as u32);
        if let Ok(image) = ImageData::new_with_u8_clamped_array_and_sh(Clamped(pixels), w as u32, h as u32) {
            let _ = self.ctx.put_image_data(&image, 0.0, 0.0);
        }
    }
}

/// Where the grid is on the screen: size of a tile in pixels and the left top corner.
#[derive(Clone, Copy)]
struct View {
    z: f64,
    x: f64,
    y: f64,
    /// The whole picture is kept in the window.
    fitted: bool,
}

/// A place under the pointer: pixels of the canvas and the tile there.
#[derive(Clone, Copy, PartialEq)]
struct Spot {
    x: f64,
    y: f64,
    tile: Point,
}

enum Drag {
    None,
    Pan(Spot),
    Pinch,
    Select(Point),
    Move { start: Point, from: Area, copy: bool, base: Arc<Layer>, shown: Arc<Grid> },
    Draw { tool: Tool, start: Point, pen: Pen, base: Arc<Layer> },
}

struct Board {
    view: Layered,
    /// One pixel per tile.
    map: Layered,
    /// Tiles with hazard stripes to the left and to the right.
    stripes: [Option<Layered>; 2],
    tiles: Layered,
    extra: Layered,
    original: Option<Layered>,
    at: View,
    colors: [String; 3],
    asked: bool,
    drag: Drag,
    touches: Vec<(i32, Spot)>,
    space: bool,
}

thread_local!(static BOARD: RefCell<Option<Board>> = const { RefCell::new(None) });

fn with<T>(f: impl FnOnce(&mut Board) -> T) -> Option<T> {
    BOARD.with_borrow_mut(|b| b.as_mut().map(f))
}

pub fn rgb([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Side of the hazard stripes of a tile: 0 left, 1 right.
pub fn stripes(t: &Tile) -> Option<usize> {
    t.name.contains("hazard").then(|| usize::from(t.name.ends_with("right")))
}

pub fn look(t: &Tile, map: bool) -> [u8; 3] {
    if map { t.color } else { t.looks() }
}

pub fn start(app: App, canvas: HtmlCanvasElement) {
    let board = Board {
        view: Layered::of(canvas),
        map: Layered::new(),
        stripes: [None, None],
        tiles: Layered::new(),
        extra: Layered::new(),
        original: None,
        at: View { z: 4.0, x: 0.0, y: 0.0, fitted: true },
        colors: Default::default(),
        asked: false,
        drag: Drag::None,
        touches: vec![],
        space: false,
    };
    BOARD.with_borrow_mut(|b| *b = Some(board));
    theme(app);
    Effect::new(move |_| {
        app.shown.with(|g| paint(g, &app.list.get(), app.map_look.get()));
        redraw(app);
    });
    Effect::new(move |_| {
        app.tool.track();
        app.brush.track();
        app.mirror_x.track();
        app.mirror_y.track();
        app.sel.track();
        app.hover.track();
        app.peek.track();
        app.under.track();
        app.ground.track();
        app.joints.track();
        app.picture.track();
        redraw(app);
    });
    let resized = Closure::<dyn Fn()>::new(move || {
        if with(|b| b.at.fitted) == Some(true) {
            fit(app);
        }
        redraw(app);
    });
    if let (Ok(o), Some(stage)) =
        (web_sys::ResizeObserver::new(resized.as_ref().unchecked_ref()), document().get_element_by_id("stage"))
    {
        o.observe(&stage);
    }
    resized.forget();
    if let Ok(Some(dark)) = window().match_media("(prefers-color-scheme: dark)") {
        let changed = Closure::<dyn Fn()>::new(move || theme(app));
        let _ = dark.add_event_listener_with_callback("change", changed.as_ref().unchecked_ref());
        changed.forget();
    }
}

/// Reads the colors of the page, so that the rulers match the light or dark look.
fn theme(app: App) {
    let probe: HtmlElement = document().create_element("i").expect("the page can make elements").unchecked_into();
    let _ = document().body().map(|b| b.append_child(&probe));
    let colors = ["--panel", "--line", "--soft"].map(|name| {
        let _ = probe.set_attribute("style", &format!("color:var({name})"));
        let style = window().get_computed_style(&probe).ok().flatten();
        style.and_then(|s| s.get_property_value("color").ok()).unwrap_or_default()
    });
    probe.remove();
    with(|b| b.colors = colors);
    redraw(app);
}

pub fn set_original(w: u32, h: u32, pixels: &[u8]) {
    let c = Layered::new();
    c.put(w as usize, h as usize, pixels);
    with(|b| b.original = Some(c));
}

/// Pixels of the tiles, slightly uneven as the slabs in the game.
pub fn pixels(grid: &Grid, colors: &[[u8; 3]], uneven: bool) -> Vec<u8> {
    let shades: Vec<[[u8; 4]; 9]> = colors
        .iter()
        .map(|c| {
            std::array::from_fn(|i| {
                let shift = if uneven { (i as f64 - 4.0) * 1.1 } else { 0.0 };
                let [r, g, b] = c.map(|v| (f64::from(v) + shift).round().clamp(0.0, 255.0) as u8);
                [r, g, b, 255]
            })
        })
        .collect();
    let mut out = vec![0; grid.cells.len() * 4];
    for (i, (cell, to)) in grid.cells.iter().zip(out.as_chunks_mut::<4>().0).enumerate() {
        if let Some(shade) = (*cell as usize).checked_sub(1).and_then(|n| shades.get(n)) {
            let (x, y) = ((i % grid.w) as u32, (i / grid.w) as u32);
            let n = (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)) >> 3;
            to.copy_from_slice(&shade[(n % 9) as usize]);
        }
    }
    out
}

fn paint(grid: &Grid, list: &[Tile], map: bool) {
    if grid.cells.is_empty() {
        return;
    }
    let colors: Vec<[u8; 3]> = list.iter().map(|t| look(t, map)).collect();
    let sides: Vec<Option<usize>> = list.iter().map(|t| stripes(t).filter(|_| !map)).collect();
    with(|b| {
        b.map.put(grid.w, grid.h, &pixels(grid, &colors, !map));
        for (side, marks) in b.stripes.iter_mut().enumerate() {
            let of = |c: &u8| *c > 0 && sides.get(*c as usize - 1) == Some(&Some(side));
            *marks = grid.cells.iter().any(of).then(|| {
                let marks: Vec<u8> = grid.cells.iter().flat_map(|c| [0, 0, 0, if of(c) { 255 } else { 0 }]).collect();
                let c = Layered::new();
                c.put(grid.w, grid.h, &marks);
                c
            });
        }
    });
}

// ---- drawing the window

/// Asks for a new picture of the canvas with the next frame.
pub fn redraw(app: App) {
    if with(|b| std::mem::replace(&mut b.asked, true)) == Some(false) {
        request_animation_frame(move || {
            with(|b| {
                b.asked = false;
                b.draw(app);
            });
        });
    }
}

impl Board {
    fn size(&self) -> (f64, f64) {
        (f64::from(self.view.canvas.client_width()), f64::from(self.view.canvas.client_height()))
    }

    fn draw(&self, app: App) {
        let (w, h) = self.size();
        let scale = window().device_pixel_ratio().max(0.1);
        let (pw, ph) = ((w * scale).round() as u32, (h * scale).round() as u32);
        if (self.view.canvas.width(), self.view.canvas.height()) != (pw, ph) {
            self.view.resize(pw, ph);
        }
        let (gw, gh) = app.shown.with_untracked(|s| (s.w as f64, s.h as f64));
        let View { z, x: ox, y: oy, .. } = self.at;
        let ctx = &self.view.ctx;
        let _ = ctx.set_transform(scale, 0.0, 0.0, scale, 0.0, 0.0);
        let ground = app.ground.get_untracked();
        ctx.set_fill_style_str(ground.color());
        ctx.fill_rect(0.0, 0.0, w, h);
        ctx.set_fill_style_str(if ground == Ground::Space { "#ffffff0a" } else { "#ffffff14" });
        ctx.fill_rect(ox, oy, gw * z, gh * z);

        // only what is visible
        let span = |o: f64, size: f64, n: f64| ((-o / z).floor().clamp(0.0, n), ((size - o) / z).ceil().clamp(0.0, n));
        let ((x0, x1), (y0, y1)) = (span(ox, w, gw), span(oy, h, gh));
        let over = |c: &Layered| {
            c.resize(pw, ph);
            let _ = c.ctx.set_transform(scale, 0.0, 0.0, scale, 0.0, 0.0);
        };
        let grid = |to: &Layered, from: &Layered| {
            let _ = to.ctx.draw_image_with_html_canvas_element_and_dw_and_dh(&from.canvas, ox, oy, gw * z, gh * z);
        };
        let whole = |to: &CanvasRenderingContext2d, from: &Layered| {
            let _ = to.draw_image_with_html_canvas_element_and_dw_and_dh(&from.canvas, 0.0, 0.0, w, h);
        };
        let l = &self.tiles.ctx;
        over(&self.tiles);
        l.set_image_smoothing_enabled(z < 1.0);
        grid(&self.tiles, &self.map);
        for (right, marks) in self.stripes.iter().enumerate().filter(|_| z >= 4.0) {
            let Some(marks) = marks else { continue };
            let s = &self.extra.ctx;
            over(&self.extra);
            s.set_image_smoothing_enabled(false);
            grid(&self.extra, marks);
            let _ = s.set_global_composite_operation("source-in");
            s.set_stroke_style_str(STRIPE);
            s.set_line_width(z * 0.36);
            s.begin_path();
            let wide = x1 - x0;
            let (from, to, slope) = if right == 1 { (y0 - wide, y1, 1.0) } else { (y0, y1 + wide, -1.0) };
            for k in from as i32..to as i32 {
                let a = oy + f64::from(k) * z;
                s.move_to(ox + x0 * z, a);
                s.line_to(ox + x1 * z, a + wide * z * slope);
            }
            s.stroke();
            whole(l, &self.extra);
        }
        let _ = l.set_global_composite_operation("source-atop");
        if app.joints.get_untracked() && z >= 5.0 {
            let lines = |style: &str, d: f64| {
                l.set_stroke_style_str(style);
                l.set_line_width(1.0);
                l.begin_path();
                for x in x0 as i32..=x1 as i32 {
                    l.move_to(ox + f64::from(x) * z + d, oy + y0 * z);
                    l.line_to(ox + f64::from(x) * z + d, oy + y1 * z);
                }
                for y in y0 as i32..=y1 as i32 {
                    l.move_to(ox + x0 * z, oy + f64::from(y) * z + d);
                    l.line_to(ox + x1 * z, oy + f64::from(y) * z + d);
                }
                l.stroke();
            };
            lines(&format!("rgba(0,0,0,{})", ((z - 3.0) / 26.0).clamp(0.08, 0.32)), 0.0);
            if z >= 9.0 {
                lines("rgba(255,255,255,.1)", 1.0);
            }
        }
        let _ = l.set_global_composite_operation("source-over");
        whole(ctx, &self.tiles);

        let through = if app.peek.get_untracked() { 1.0 } else { app.under.get_untracked() / 100.0 };
        let area = app.made.with_untracked(|m| m.area);
        if let Some(original) = self.original.as_ref().filter(|_| through > 0.0 && area.2 > 0) {
            let (sx, sy) = (gw * z / area.2 as f64, gh * z / area.3 as f64);
            let (cw, ch) = (f64::from(original.canvas.width()), f64::from(original.canvas.height()));
            ctx.set_global_alpha(through);
            let _ = ctx.draw_image_with_html_canvas_element_and_dw_and_dh(
                &original.canvas,
                ox - area.0 as f64 * sx,
                oy - area.1 as f64 * sy,
                cw * sx,
                ch * sy,
            );
            ctx.set_global_alpha(1.0);
        }
        self.guides(app, (gw, gh));
        self.rulers(app, (w, h), (gw, gh));
        self.place_bar(app);
    }

    /// Mirror axes, the selection and the brush.
    fn guides(&self, app: App, (gw, gh): (f64, f64)) {
        let View { z, x: ox, y: oy, .. } = self.at;
        let ctx = &self.view.ctx;
        ctx.set_stroke_style_str(MARK);
        ctx.set_line_width(1.5);
        let _ = ctx.set_line_dash(&js_sys::Array::of2(&7.into(), &5.into()));
        ctx.begin_path();
        if app.mirror_x.get_untracked() {
            ctx.move_to(ox + gw * z / 2.0, oy - 12.0);
            ctx.line_to(ox + gw * z / 2.0, oy + gh * z + 12.0);
        }
        if app.mirror_y.get_untracked() {
            ctx.move_to(ox - 12.0, oy + gh * z / 2.0);
            ctx.line_to(ox + gw * z + 12.0, oy + gh * z / 2.0);
        }
        ctx.stroke();
        let _ = ctx.set_line_dash(&js_sys::Array::new());
        let frame = |x: f64, y: f64, w: f64, h: f64| {
            for (style, width) in [("#0009", 3.0), (MARK, 1.5)] {
                ctx.set_stroke_style_str(style);
                ctx.set_line_width(width);
                ctx.stroke_rect(ox + x * z, oy + y * z, w * z, h * z);
            }
        };
        let no_brush = matches!(app.tool.get_untracked(), Tool::Pan | Tool::Select | Tool::Fill);
        if let Some((x, y, w, h)) = app.sel.get_untracked() {
            frame(x as f64, y as f64, w as f64, h as f64);
        } else if let Some((x, y)) = app.hover.get_untracked().filter(|_| !no_brush) {
            let size = app.brush.get_untracked();
            let start = f64::from((size - 1) / 2);
            frame(f64::from(x) - start, f64::from(y) - start, f64::from(size), f64::from(size));
        }
    }

    fn rulers(&self, app: App, (w, h): (f64, f64), (gw, gh): (f64, f64)) {
        let View { z, x: ox, y: oy, .. } = self.at;
        let [panel, line, soft] = &self.colors;
        let ctx = &self.view.ctx;
        ctx.set_fill_style_str(panel);
        ctx.fill_rect(0.0, 0.0, w, RULER);
        ctx.fill_rect(0.0, 0.0, RULER, h);
        if let Some((x, y)) = app.hover.get_untracked() {
            ctx.set_fill_style_str(MARK);
            ctx.fill_rect(ox + f64::from(x) * z, 0.0, z.max(2.0), RULER);
            ctx.fill_rect(0.0, oy + f64::from(y) * z, RULER, z.max(2.0));
        }
        ctx.set_stroke_style_str(line);
        ctx.set_line_width(1.0);
        ctx.begin_path();
        ctx.move_to(0.0, RULER - 0.5);
        ctx.line_to(w, RULER - 0.5);
        ctx.move_to(RULER - 0.5, 0.0);
        ctx.line_to(RULER - 0.5, h);
        ctx.set_fill_style_str(soft);
        ctx.set_font("12px \"Titillium Web\", sans-serif");
        ctx.set_text_baseline("middle");
        let steps = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000];
        let every = steps.into_iter().find(|s| f64::from(*s) * z >= 46.0).unwrap_or(2000);
        for t in (0..=gw as i32).step_by(every as usize) {
            let p = (ox + f64::from(t) * z).round() + 0.5;
            if (RULER..w).contains(&p) {
                ctx.move_to(p, RULER - 7.0);
                ctx.line_to(p, RULER);
                let _ = ctx.fill_text(&t.to_string(), p + 3.0, 10.0);
            }
        }
        for t in (0..=gh as i32).step_by(every as usize) {
            let p = (oy + f64::from(t) * z).round() + 0.5;
            if (RULER..h).contains(&p) {
                ctx.move_to(RULER - 7.0, p);
                ctx.line_to(RULER, p);
                ctx.save();
                let _ = ctx.translate(10.0, p + 3.0);
                let _ = ctx.rotate(std::f64::consts::FRAC_PI_2);
                let _ = ctx.fill_text(&t.to_string(), 0.0, 0.0);
                ctx.restore();
            }
        }
        ctx.stroke();
        ctx.set_fill_style_str(panel);
        ctx.fill_rect(0.0, 0.0, RULER - 1.0, RULER - 1.0);
    }

    /// The buttons for the selected area lie under it.
    fn place_bar(&self, app: App) {
        let (Some((x, y, _, h)), Some(bar)) = (app.sel.get_untracked(), document().get_element_by_id("selbar")) else {
            return;
        };
        let bar: HtmlElement = bar.unchecked_into();
        let (w, room) = self.size();
        let least = RULER + 4.0;
        let left = (self.at.x + x as f64 * self.at.z).min(w - f64::from(bar.offset_width()) - 6.0).max(least);
        let top = (self.at.y + (y + h) as f64 * self.at.z + 8.0).min(room - 44.0).max(least);
        let _ = bar.style().set_property("left", &format!("{left}px"));
        let _ = bar.style().set_property("top", &format!("{top}px"));
    }

    fn zoom(&mut self, by: f64, x: f64, y: f64) {
        let z = (self.at.z * by).clamp(0.05, 64.0);
        let f = z / self.at.z;
        self.at = View { z, x: x - (x - self.at.x) * f, y: y - (y - self.at.y) * f, fitted: false };
    }

    fn spot(&self, x: i32, y: i32) -> Spot {
        let r = self.view.canvas.get_bounding_client_rect();
        let (x, y) = (f64::from(x) - r.left(), f64::from(y) - r.top());
        let tile = |v: f64, o: f64| ((v - o) / self.at.z).floor() as i32;
        Spot { x, y, tile: (tile(x, self.at.x), tile(y, self.at.y)) }
    }
}

/// Shows the whole picture.
pub fn fit(app: App) {
    let (gw, gh) = app.shown.with_untracked(|s| (s.w as f64, s.h as f64));
    with(|b| {
        let (w, h) = b.size();
        let (w, h) = (w - RULER, h - RULER);
        if w < 20.0 || h < 20.0 || gw == 0.0 {
            return;
        }
        let z = (w * 0.93 / gw).min(h * 0.9 / gh).clamp(0.05, 48.0);
        b.at = View { z, x: RULER + (w - gw * z) / 2.0, y: RULER + (h - gh * z) / 2.0, fitted: true };
    });
    redraw(app);
}

pub fn fit_if_fitted(app: App) {
    if with(|b| b.at.fitted) == Some(true) {
        fit(app);
    }
}

/// The next size change fits the picture again.
pub fn refit() {
    with(|b| b.at.fitted = true);
}

pub fn zoom(app: App, by: f64) {
    with(|b| {
        let (w, h) = b.size();
        b.zoom(by, w / 2.0, h / 2.0);
    });
    redraw(app);
}

pub fn wheel(app: App, e: &WheelEvent) {
    e.prevent_default();
    let speed = if e.ctrl_key() { 0.01 } else { 0.0016 };
    // lines instead of pixels in some browsers
    let lines = if e.delta_mode() == 1 { 30.0 } else { 1.0 };
    with(|b| {
        let p = b.spot(e.client_x(), e.client_y());
        b.zoom((-e.delta_y() * lines * speed).exp(), p.x, p.y);
    });
    redraw(app);
}

/// While the space bar is down, dragging moves the canvas.
pub fn hold_space(down: bool) {
    with(|b| b.space = down);
}

// ---- the pointer

pub fn down(app: App, e: &PointerEvent) {
    let Some((p, fingers, space)) = with(|b| {
        let _ = b.view.canvas.focus();
        let _ = b.view.canvas.set_pointer_capture(e.pointer_id());
        let p = b.spot(e.client_x(), e.client_y());
        b.touches.retain(|t| t.0 != e.pointer_id());
        b.touches.push((e.pointer_id(), p));
        (p, b.touches.len(), b.space)
    }) else {
        return;
    };
    app.hover.set(Some(p.tile));
    let tool = app.tool.get_untracked();
    let drag = if fingers == 2 {
        // the first finger started to draw, but it is a pinch
        if let Some(Drag::Draw { base, .. } | Drag::Move { base, .. }) =
            with(|b| std::mem::replace(&mut b.drag, Drag::None))
        {
            app.layer.set(Some(base));
        }
        Drag::Pinch
    } else if fingers > 2 {
        return;
    } else if space || e.button() == 1 || tool == Tool::Pan {
        Drag::Pan(p)
    } else if tool == Tool::Select {
        begin_select(app, e, p.tile)
    } else if app.doc.with_untracked(|d| d.multi) && e.alt_key() {
        pick_up(app, p.tile);
        return;
    } else if tool == Tool::Fill {
        let same = at(app, p.tile) == Some(untrack(|| app.pen_tile()));
        let tile = if same || e.button() == 2 { 0 } else { untrack(|| app.pen_tile()) };
        app.draw(&Command::Fill { at: p.tile, tile });
        app.commit();
        return;
    } else {
        begin_draw(app, e, tool, p.tile)
    };
    app.dragging.set(true);
    with(|b| b.drag = drag);
    redraw(app);
}

/// The shown tile at a place, 0 is empty; None outside of the grid.
fn at(app: App, (x, y): Point) -> Option<u8> {
    app.shown.with_untracked(|s| {
        let inside = x >= 0 && y >= 0 && (x as usize) < s.w && (y as usize) < s.h;
        inside.then(|| s.cells[y as usize * s.w + x as usize])
    })
}

fn pick_up(app: App, place: Point) {
    if let Some(n) = at(app, place).filter(|n| *n > 0) {
        app.ink.set(app.list.with_untracked(|l| l.get(n as usize - 1).map(|t| t.name.clone())));
    }
}

fn begin_select(app: App, e: &PointerEvent, (x, y): Point) -> Drag {
    let inside = |a: &Area| {
        let (x, y) = (x as i64, y as i64);
        (a.0 as i64..(a.0 + a.2) as i64).contains(&x) && (a.1 as i64..(a.1 + a.3) as i64).contains(&y)
    };
    if let Some(from) = app.sel.get_untracked().filter(inside) {
        let shown = app.shown.get_untracked();
        app.open_layer();
        if let Some(base) = app.layer.get_untracked() {
            return Drag::Move { start: (x, y), from, copy: e.alt_key(), base, shown };
        }
    }
    app.sel.set(None);
    Drag::Select((x, y))
}

fn begin_draw(app: App, e: &PointerEvent, tool: Tool, place: Point) -> Drag {
    let tile = match tool {
        Tool::Restore => KEEP,
        Tool::Eraser => 0,
        _ if e.button() == 2 => 0,
        _ => untrack(|| app.pen_tile()),
    };
    let pen = Pen {
        tile,
        size: app.brush.get_untracked(),
        mirror_x: app.mirror_x.get_untracked(),
        mirror_y: app.mirror_y.get_untracked(),
    };
    app.sel.set(None);
    app.open_layer();
    let base = app.layer.get_untracked().expect("open_layer made it");
    stroke(app, tool, place, place, pen, &base, e.shift_key());
    Drag::Draw { tool, start: place, pen, base }
}

/// Lines and shapes are drawn again from the start with every move, strokes only continue.
fn stroke(app: App, tool: Tool, from: Point, to: Point, pen: Pen, base: &Arc<Layer>, full: bool) {
    let command = match tool {
        Tool::Rect => Command::Rect { from, to, full, pen },
        Tool::Ellipse => Command::Ellipse { from, to, full, pen },
        _ => Command::Line { from, to, pen },
    };
    if matches!(tool, Tool::Line | Tool::Rect | Tool::Ellipse) {
        app.layer.set(Some(base.clone()));
    }
    app.draw(&command);
}

pub fn moved(app: App, e: &PointerEvent) {
    let id = e.pointer_id();
    let Some((p, before)) = with(|b| {
        let p = b.spot(e.client_x(), e.client_y());
        (p, b.touches.iter().find(|t| t.0 == id).map(|t| t.1))
    }) else {
        return;
    };
    if app.hover.get_untracked() != Some(p.tile) {
        app.hover.set(Some(p.tile));
    }
    // taken out, because drawing changes the state that the canvas reads
    let mut drag = with(|b| std::mem::replace(&mut b.drag, Drag::None)).unwrap_or(Drag::None);
    match &mut drag {
        Drag::None => {}
        Drag::Pan(last) => {
            let (dx, dy) = (p.x - last.x, p.y - last.y);
            *last = p;
            with(|b| b.at = View { x: b.at.x + dx, y: b.at.y + dy, fitted: false, ..b.at });
        }
        Drag::Pinch => {
            with(|b| {
                let other = b.touches.iter().find(|t| t.0 != id).map(|t| t.1);
                if let (Some(other), Some(before)) = (other, before) {
                    let far = |q: Spot| (q.x - other.x).hypot(q.y - other.y).max(1.0);
                    b.at.x += (p.x - before.x) / 2.0;
                    b.at.y += (p.y - before.y) / 2.0;
                    b.zoom(far(p) / far(before), (p.x + other.x) / 2.0, (p.y + other.y) / 2.0);
                }
            });
        }
        Drag::Select(start) => {
            let (w, h) = app.shown.with_untracked(|s| (s.w as i32, s.h as i32));
            let ends = |a: i32, b: i32, n: i32| {
                let (a, b) = (a.clamp(0, n - 1), b.clamp(0, n - 1));
                (a.min(b) as usize, a.abs_diff(b) as usize + 1)
            };
            let ((x, w), (y, h)) = (ends(start.0, p.tile.0, w), ends(start.1, p.tile.1, h));
            app.sel.set(Some((x, y, w, h)));
        }
        Drag::Move { start, from, copy, base, shown } => {
            let to = (from.0 as i32 + p.tile.0 - start.0, from.1 as i32 + p.tile.1 - start.1);
            let mut layer = Layer::clone(base);
            app.sel.set(layer.apply(shown, &Command::Move { area: *from, to, copy: *copy }));
            app.layer.set(Some(Arc::new(layer)));
        }
        Drag::Draw { tool, start, pen, base } => {
            stroke(app, *tool, *start, p.tile, *pen, base, e.shift_key());
            if !matches!(tool, Tool::Line | Tool::Rect | Tool::Ellipse) {
                *start = p.tile;
            }
        }
    }
    with(|b| {
        b.drag = drag;
        if let Some(t) = b.touches.iter_mut().find(|t| t.0 == id) {
            t.1 = p;
        }
    });
    redraw(app);
}

pub fn up(app: App, e: &PointerEvent) {
    let done = with(|b| {
        b.touches.retain(|t| t.0 != e.pointer_id());
        // a pinch ends with the last finger, the other one must not start to draw
        if matches!(b.drag, Drag::Pinch) && !b.touches.is_empty() {
            return Drag::None;
        }
        std::mem::replace(&mut b.drag, Drag::None)
    });
    let left = with(|b| matches!(b.drag, Drag::Pinch)) == Some(true);
    if !left {
        app.dragging.set(false);
    }
    if e.pointer_type() == "touch" {
        app.hover.set(None);
    }
    if matches!(done, Some(Drag::Draw { .. } | Drag::Move { .. })) {
        app.commit();
    }
    redraw(app);
}
