//! The layout: buttons at the top, tools on the left, the canvas, presets under it.

use std::cell::Cell;
use std::time::Duration;

use leptos::ev;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use tile_art_core::Grid;
use tile_art_core::edit::Command;
use tile_art_core::presets;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, Element, HtmlCanvasElement, HtmlElement, HtmlInputElement};

use crate::app::{App, Name, OwnPreset, Tool, Two, plural};
use crate::files::Copying;
use crate::panel::{chip, count, panel};
use crate::tiles::{compose, families};
use crate::worker::{self, Answer, Ask, ask};
use crate::{canvas, files};

const LARGEST_BRUSH: u32 = 60;

/// Icons of 20 × 20.
mod icon {
    pub const UNDO: &str = "M4 8h8a4.5 4.5 0 0 1 0 9H8M4 8l4-4M4 8l4 4";
    pub const REDO: &str = "M16 8H8a4.5 4.5 0 0 0 0 9h4M16 8l-4-4M16 8l-4 4";
    pub const IN: &str = "M10 4v12M4 10h12";
    pub const OUT: &str = "M4 10h12";
    pub const PAN: &str =
        "M10 2v16M2 10h16M10 2L8 4M10 2l2 2M10 18l-2-2M10 18l2-2M2 10l2-2M2 10l2 2M18 10l-2-2M18 10l-2 2";
    pub const SELECT: &str = "M3 6V3h3M9 3h2M14 3h3v3M17 9v2M17 14v3h-3M11 17H9M6 17H3v-3M3 11V9";
    pub const PENCIL: &str = "M3 17l1-4L14 3l3 3L7 16zM12 5l3 3";
    pub const ERASER: &str = "M8 17l-5-5 8-8 6 6-7 7zM7 8l6 6M8 17h9";
    pub const LINE: &str = "M4 16L16 4";
    pub const RECT: &str = "M3 5h14v10H3z";
    pub const ELLIPSE: &str = "M10 4.5c4 0 7 2.5 7 5.5s-3 5.5-7 5.5S3 13 3 10s3-5.5 7-5.5z";
    pub const FILL: &str = "M9 3l7 7-6 6-7-7zM9 3L7 1M17.5 13c1 1.5 1 3 0 3s-1-1.5 0-3";
    pub const RESTORE: &str = "M4 10a6 6 0 1 1 2 4.5M4 10l-2-2M4 10l2.5-1.5M10 7v3l2 1.5";
    pub const MIRROR_X: &str = "M10 2v16M7 6L3 10l4 4M13 6l4 4-4 4";
    pub const MIRROR_Y: &str = "M2 10h16M6 7l4-4 4 4M6 13l4 4 4-4";
}

/// Tool, icon, key, description.
const TOOLS: [(Tool, &str, &str, Two); 9] = [
    (Tool::Pan, icon::PAN, "h", ["Posun plátna (H, nebo mezerník)", "Move the canvas (H, or hold Space)"]),
    (
        Tool::Select,
        icon::SELECT,
        "m",
        [
            "Výběr: tažením vybereš, výběr jde přesunout, s Altem kopírovat (M)",
            "Select: drag to select, drag the selection to move it, with Alt to copy it (M)",
        ],
    ),
    (Tool::Pencil, icon::PENCIL, "b", ["Tužka, pravým tlačítkem maže (B)", "Pencil, the right button erases (B)"]),
    (Tool::Eraser, icon::ERASER, "e", ["Guma (E)", "Eraser (E)"]),
    (Tool::Line, icon::LINE, "l", ["Čára (L)", "Line (L)"]),
    (Tool::Rect, icon::RECT, "r", ["Obdélník, se Shiftem plný (R)", "Rectangle, filled with Shift (R)"]),
    (Tool::Ellipse, icon::ELLIPSE, "o", ["Elipsa, se Shiftem plná (O)", "Ellipse, filled with Shift (O)"]),
    (
        Tool::Fill,
        icon::FILL,
        "g",
        ["Výplň: prázdno vyplní, dlaždice vymaže (G)", "Fill: fills empty places, clears tiles (G)"],
    ),
    (
        Tool::Restore,
        icon::RESTORE,
        "u",
        [
            "Vrátit vygenerované: smaže ruční úpravy pod štětcem (U)",
            "Restore: removes manual edits under the brush (U)",
        ],
    ),
];

fn draw_icon(path: &'static str) -> impl IntoView {
    view! { <svg viewBox="0 0 20 20" aria-hidden="true"><path d=path></path></svg> }
}

pub fn start() {
    if let Err(e) = worker::start() {
        leptos::logging::error!("{e:?}");
        let text = "This browser cannot run the conversion. Tenhle prohlížeč výpočet neumí spustit.";
        document().body().expect("the page has a body").set_text_content(Some(text));
        return;
    }
    mount_to_body(|| page(App::new()));
    // public/sw.js keeps the page for work without the internet; missing on pages without https
    let navigator = window().navigator();
    if js_sys::Reflect::has(&navigator, &"serviceWorker".into()).unwrap_or(false) {
        let registered = navigator.service_worker().register("sw.js");
        spawn_local(async move { drop(wasm_bindgen_futures::JsFuture::from(registered).await) });
    }
}

fn page(app: App) -> impl IntoView {
    let title: Two = ["Factorio tile art: obrázek na plán z dlaždic", "Factorio tile art: pictures to tile blueprints"];
    Effect::new(move |_| {
        document().set_title(app.t(title));
        if let Some(root) = document().document_element() {
            let _ = root.set_attribute("lang", app.t(["cs", "en"]));
        }
    });
    Effect::new(move |_| {
        if app.tool.get() != Tool::Select {
            app.sel.set(None);
        }
    });
    let dropping = RwSignal::new(false);
    listen(app, dropping);
    view! {
        {head(app)}
        {tools(app)}
        {stage(app, dropping)}
        {strip(app)}
        {panel(app)}
        {inks(app)}
        {foot(app)}
    }
}

fn head(app: App) -> impl IntoView {
    let file = NodeRef::<html::Input>::new();
    let chosen = move |e| {
        let input: HtmlInputElement = event_target(&e);
        if let Some(f) = input.files().and_then(|f| f.get(0)) {
            files::open(app, f, false);
        }
        input.set_value("");
    };
    let name = move || match app.name.get() {
        Name::Nothing => String::new(),
        Name::Example => app.t(["Ukázková loď", "Example ship"]).into(),
        Name::Pasted => app.t(["Vložený obrázek", "Pasted picture"]).into(),
        Name::File(n) => n,
    };
    let copying = RwSignal::new(Copying::Idle);
    let copy = move || {
        app.t(match copying.get() {
            Copying::Idle | Copying::Started => ["Zkopírovat plán", "Copy blueprint"],
            Copying::Slow => ["Balím plán", "Packing"],
            Copying::Done => ["Zkopírováno", "Copied"],
        })
    };
    let other = move || app.t(["en", "cs"]);
    let speak = move |_| {
        app.lang.update(|l| *l = if *l == crate::app::Lang::Cs { crate::app::Lang::En } else { crate::app::Lang::Cs });
    };
    view! {
        <header>
            <button
                id="open" class="text" on:click=move |_| if let Some(f) = file.get_untracked() { f.click() }
                title=move || app.t(["Obrázek, uložený projekt nebo data-raw-dump.json", "A picture, a saved project or data-raw-dump.json"])
            >{move || app.t(["Otevřít obrázek", "Open picture"])}</button>
            <button id="blank" class="text" on:click=move |_| files::blank(app)>
                {move || app.t(["Prázdné plátno", "Blank canvas"])}
            </button>
            <input
                node_ref=file id="file" type="file" hidden on:change=chosen
                accept="image/png,image/jpeg,image/webp,image/gif,image/bmp,.json,.txt"
            />
            <span id="name">{name}</span>
            <span class="gap"></span>
            <button id="speak" class="text" lang=other on:click=speak>{move || app.t(["English", "Česky"])}</button>
            <button
                id="undo" class="icon" prop:disabled=move || !app.can_undo.get() on:click=move |_| app.undo()
                title=move || app.t(["Zpět (Ctrl+Z)", "Undo (Ctrl+Z)"]) aria-label=move || app.t(["Zpět", "Undo"])
            >{draw_icon(icon::UNDO)}</button>
            <button
                id="redo" class="icon" prop:disabled=move || !app.can_redo.get() on:click=move |_| app.redo()
                title=move || app.t(["Znovu (Ctrl+Y)", "Redo (Ctrl+Y)"]) aria-label=move || app.t(["Znovu", "Redo"])
            >{draw_icon(icon::REDO)}</button>
            <button id="copy" on:click=move |_| files::copy(app, copying)>{copy}</button>
        </header>
    }
}

fn tools(app: App) -> impl IntoView {
    let button = move |(tool, path, _, text): (Tool, &'static str, &'static str, Two)| {
        view! {
            <button
                title=move || app.t(text) aria-label=move || app.t(text) data-tool=format!("{tool:?}").to_lowercase()
                aria-pressed=move || (app.tool.get() == tool).to_string() on:click=move |_| app.tool.set(tool)
            >{draw_icon(path)}</button>
        }
    };
    let multi = move || app.doc.with(|d| d.multi);
    let pen = move || app.list.get().get(app.pen_tile() as usize - 1).cloned();
    let sample = move || pen().map(|t| chip(&t, app.map_look.get())).unwrap_or_default();
    let ink_name = move || {
        let name = pen().map(|t| app.catalog.with(|c| c.label(app.lang.get(), &t.name))).unwrap_or_default();
        format!("{}: {name}", app.t(["Kreslit", "Draw with"]))
    };
    let ink_title = move || {
        format!(
            "{}. {}",
            ink_name(),
            app.t(["S Altem ji vezmeš kliknutím na plátno", "With Alt, click the canvas to pick one up"])
        )
    };
    let mirror = move |on: RwSignal<bool>, id: &'static str, path, text: Two| {
        view! {
            <button
                id=id title=move || app.t(text) aria-label=move || app.t(text)
                aria-pressed=move || on.get().to_string() on:click=move |_| on.update(|v| *v = !*v)
            >{draw_icon(path)}</button>
        }
    };
    let resize = move |e| {
        let size = event_target_value(&e).parse().unwrap_or(1.0f64).round() as u32;
        app.brush.set(size.clamp(1, LARGEST_BRUSH));
    };
    view! {
        <nav id="tools" aria-label=move || app.t(["Nástroje", "Tools"])>
            {TOOLS[..2].iter().copied().map(button).collect_view()}
            <hr />
            <button
                id="ink" class=move || sample().0 style=move || sample().1 hidden=move || !multi()
                popovertarget="inks" aria-label=ink_name title=ink_title
            ></button>
            {TOOLS[2..].iter().copied().map(button).collect_view()}
            <hr />
            <input
                type="number" id="brush" min="1" max=LARGEST_BRUSH prop:value=move || app.brush.get().to_string() on:change=resize
                title=move || app.t(["Velikost štětce v dlaždicích ([ a ])", "Brush size in tiles ([ and ])"])
                aria-label=move || app.t(["Velikost štětce", "Brush size"])
            />
            <hr />
            {mirror(app.mirror_x, "symx", icon::MIRROR_X, ["Kreslit zrcadlově vlevo a vpravo (X)", "Mirror drawing left and right (X)"])}
            {mirror(app.mirror_y, "symy", icon::MIRROR_Y, ["Kreslit zrcadlově nahoře a dole (Y)", "Mirror drawing top and bottom (Y)"])}
        </nav>
    }
}

/// The tiles to draw with, opens next to the swatch among the tools.
fn inks(app: App) -> impl IntoView {
    let open = RwSignal::new(false);
    let node = NodeRef::<html::Div>::new();
    let toggled = move |e: web_sys::ToggleEvent| {
        let opens = e.new_state() == "open";
        open.set(opens);
        let (Some(b), Some(ink)) = (node.get_untracked(), document().get_element_by_id("ink")) else { return };
        if opens {
            let r = ink.get_bounding_client_rect();
            let size = |v: Result<wasm_bindgen::JsValue, _>| v.ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
            let phone = size(window().inner_width()) <= 860.0;
            let style = if phone {
                format!("left:8px;top:auto;bottom:{}px", size(window().inner_height()) - r.top() + 8.0)
            } else {
                format!("left:{}px;top:{}px;bottom:auto", r.right() + 12.0, r.top() - 10.0)
            };
            let _ = b.set_attribute("style", &style);
        }
    };
    let take = move |name: String| {
        app.ink.set(Some(name));
        if let Some(b) = node.get_untracked() {
            let _ = b.hide_popover();
        }
        if matches!(app.tool.get_untracked(), Tool::Pan | Tool::Select | Tool::Eraser | Tool::Restore) {
            app.tool.set(Tool::Pencil);
        }
    };
    let rows = move || {
        if !open.get() {
            return None;
        }
        let list = app.list.get();
        let now = list.get(app.pen_tile() as usize - 1).map(|t| t.name.clone());
        let allowed: Vec<_> = list.iter().filter(|t| app.doc.with(|d| !d.off.contains(&t.name))).cloned().collect();
        let row = |(family, tiles): (String, Vec<tile_art_core::dump::Tile>)| {
            let chips = tiles.into_iter().map(|t| {
                let (class, style) = chip(&t, app.map_look.get());
                let label = app.catalog.with(|c| c.label(app.lang.get(), &t.name));
                let current = (now.as_ref() == Some(&t.name)).to_string();
                let name = t.name.clone();
                view! {
                    <button
                        class=class style=style title=label.clone() aria-label=label data-name=t.name
                        aria-current=current on:click=move |_| take(name.clone())
                    ></button>
                }
            });
            view! { <span>{family}</span><div>{chips.collect_view()}</div> }
        };
        Some(families(&allowed, app.lang.get()).into_iter().map(row).collect_view())
    };
    view! {
        <div
            node_ref=node id="inks" class="palette" popover="auto" on:beforetoggle=toggled
            aria-label=move || app.t(["Kreslit", "Draw with"])
        >{rows}</div>
    }
}

fn stage(app: App, dropping: RwSignal<bool>) -> impl IntoView {
    let node = NodeRef::<html::Canvas>::new();
    let started = Cell::new(false);
    Effect::new(move |_| {
        if let Some(c) = node.get()
            && !started.replace(true)
        {
            canvas::start(app, c);
            files::begin(app);
        }
    });
    let cursor = move || if app.tool.get() == Tool::Pan { "cursor:grab" } else { "cursor:crosshair" };
    let button = move |text: Two, make: fn(App, tile_art_core::raster::Area) -> Command| {
        view! { <button class="text" on:click=move |_| app.on_selection(|a| make(app, a))>{move || app.t(text)}</button> }
    };
    let size = move || app.sel.get().map(|(_, _, w, h)| format!("{w} × {h}"));
    view! {
        <main id="stage" class:drop=dropping data-drop=move || app.t(["Pusť soubor sem", "Drop the file here"])>
            <canvas
                node_ref=node id="view" tabindex="0" style=cursor
                aria-label=move || app.t(["Plátno s dlaždicemi", "Tile canvas"])
                on:pointerdown=move |e| canvas::down(app, &e) on:pointermove=move |e| canvas::moved(app, &e)
                on:pointerup=move |e| canvas::up(app, &e) on:pointercancel=move |e| canvas::up(app, &e)
                on:pointerleave=move |_| if !app.dragging.get_untracked() { app.hover.set(None) }
                on:contextmenu=move |e| e.prevent_default() on:wheel=move |e| canvas::wheel(app, &e)
            ></canvas>
            <button
                id="discard" hidden=move || !app.has_drawing() on:click=move |_| app.discard()
                title=move || app.t([
                    "Smaže všechno, co jsi nakreslil rukou. Obrázek a nastavení zůstanou a jde to vzít zpět.",
                    "Deletes everything you drew by hand. The picture and the settings stay and you can undo it.",
                ])
            >{move || app.t(["Zahodit malůvky", "Discard drawing"])}</button>
            <div id="selbar" hidden=move || app.sel.with(Option::is_none) || app.dragging.get()>
                <span>{size}</span>
                {button(["Vyplnit", "Fill"], |app, area| Command::Paint { area, tile: untrack(|| app.pen_tile()) })}
                {button(["Vymazat", "Clear"], |_, area| Command::Paint { area, tile: 0 })}
                {button(["Zrcadlit vodorovně", "Flip horizontally"], |_, area| Command::Flip { area, vertical: false })}
                {button(["Svisle", "Vertically"], |_, area| Command::Flip { area, vertical: true })}
                {button(["Otočit", "Turn"], |_, area| Command::Turn { area })}
            </div>
            <div id="message" role="alert" hidden=move || app.message.with(Option::is_none)>{app.message}</div>
        </main>
    }
}

// ---- presets with small real previews

fn draw_thumb(id: &str, grid: &Grid, colors: &[[u8; 3]]) -> Option<()> {
    let to: HtmlCanvasElement = document().get_element_by_id(&format!("thumb-{id}"))?.unchecked_into();
    let from: HtmlCanvasElement = document().create_element("canvas").ok()?.unchecked_into();
    let ctx = |c: &HtmlCanvasElement| Some(c.get_context("2d").ok()??.unchecked_into::<CanvasRenderingContext2d>());
    from.set_width(grid.w as u32);
    from.set_height(grid.h as u32);
    let pixels = canvas::pixels(grid, colors, false);
    let image = web_sys::ImageData::new_with_u8_clamped_array_and_sh(
        wasm_bindgen::Clamped(&pixels),
        grid.w as u32,
        grid.h as u32,
    );
    ctx(&from)?.put_image_data(&image.ok()?, 0.0, 0.0).ok()?;
    let g = ctx(&to)?;
    g.set_fill_style_str("#4d4c33");
    g.fill_rect(0.0, 0.0, 192.0, 120.0);
    let (w, h) = (grid.w as f64, grid.h as f64);
    let f = (180.0 / w).min(108.0 / h);
    let (x, y) = (96.0 - w * f / 2.0, 60.0 - h * f / 2.0);
    g.draw_image_with_html_canvas_element_and_dw_and_dh(&from, x, y, w * f, h * f).ok()
}

fn strip(app: App) -> impl IntoView {
    // own presets first, only those for the current mode
    let list = Memo::new(move |_| {
        let multi = app.doc.with(|d| d.multi);
        let own = app.own.get().into_iter().map(|p| (p.id(), p.params, Some(p.n), ["", ""]));
        let ready = presets::all().into_iter().map(|p| (p.id.to_string(), p.params, None, [p.name_cs, p.name_en]));
        own.chain(ready).filter(|p| p.1.colors.is_some() == multi).collect::<Vec<_>>()
    });
    let blank = Memo::new(move |_| app.doc.with(|d| d.blank));
    let tiles = Memo::new(move |_| app.doc.with(|d| (d.off.clone(), d.pins.clone())));

    thread_local!(static ROUND: Cell<u32> = const { Cell::new(0) });
    Effect::new(move |_| {
        app.picture.track();
        tiles.track();
        let (all, tiles) = (list.get(), app.list.get());
        let round = ROUND.get() + 1;
        ROUND.set(round);
        if blank.get() {
            return;
        }
        let multi = app.doc.with_untracked(|d| d.multi);
        let colors: Vec<_> = tiles.iter().map(|t| if multi { t.looks() } else { [133, 131, 125] }).collect();
        let draw = async move {
            for (id, mut params, ..) in all {
                // one at a time, so that a moved slider never waits for all of them
                if ROUND.get() != round {
                    return;
                }
                params.size.width = params.size.width.min(128);
                params.size.height = None;
                let params = app.doc.with_untracked(|d| compose(&params, d, &tiles));
                if let Ok(r) = ask(&Ask::Thumb(params), &[]).await
                    && let Answer::Thumb(w, h) = r.answer
                {
                    draw_thumb(&id, &Grid { w, h, cells: r.bytes }, &colors);
                }
            }
        };
        set_timeout(move || spawn_local(draw), Duration::from_millis(60));
    });

    let item = move |(id, params, own, name): (String, tile_art_core::Params, Option<u32>, Two)| {
        let label = move || match own {
            Some(n) => format!("{} {n}", app.t(["Vlastní", "My preset"])),
            None => app.t(name).into(),
        };
        let remove = move |e: ev::MouseEvent| {
            if let Some(n) = own {
                e.prevent_default();
                app.own.update(|o: &mut Vec<OwnPreset>| o.retain(|p| p.n != n));
            }
        };
        let title = move || own.map(|_| app.t(["Pravým tlačítkem smažeš", "Right-click to delete"]));
        let (mine, data, thumb) = (id.clone(), id.clone(), format!("thumb-{id}"));
        view! {
            <button
                data-id=data title=title aria-pressed=move || app.doc.with(|d| d.preset == mine).to_string()
                on:click=move |_| app.use_preset(&id, &params) on:contextmenu=remove
            >
                <canvas id=thumb width="192" height="120"></canvas>
                {label}
            </button>
        }
    };
    view! {
        <section id="presets" hidden=blank aria-label=move || app.t(["Předvolby", "Presets"])>
            <For each=move || list.get() key=|p| p.0.clone() children=item />
            <button class="own" on:click=move |_| app.save_preset()>
                {move || app.t(["Uložit nastavení jako předvolbu", "Save settings as a preset"])}
            </button>
        </section>
    }
}

fn foot(app: App) -> impl IntoView {
    let can_join =
        move || app.made.with(|m| m.info.pieces > 1) && app.doc.with(|d| !d.blank && d.params.cleanup.connect == 0);
    let pieces = move || {
        let text = plural(
            app.pieces.get(),
            app.lang.get(),
            ["kus", "oddělené kusy", "oddělených kusů"],
            ["piece", "separate pieces"],
        );
        if can_join() { text + app.t([", spojit", ", join them"]) } else { text }
    };
    let place = move || {
        let (x, y) = app.hover.get()?;
        let inside = app.shown.with(|s| x >= 0 && y >= 0 && (x as usize) < s.w && (y as usize) < s.h);
        inside.then(|| format!("{}, {}", x + 1, y + 1))
    };
    view! {
        <footer>
            <span id="count">{move || count(app)}</span>
            <button
                id="join" class="text" hidden=move || app.pieces.get() < 2 prop:disabled=move || !can_join()
                on:click=move |_| app.act(|d| d.params.cleanup.connect = 2)
            >{pieces}</button>
            <span class="gap"></span>
            <span id="where">{place}</span>
            <label class="under">
                {move || app.t(["Originál", "Original"])}
                <input
                    id="under" type="range" min="0" max="100" prop:value=move || app.under.get().to_string()
                    style=move || format!("--f:{}%", app.under.get())
                    on:input=move |e| app.under.set(event_target_value(&e).parse().unwrap_or(0.0))
                    title=move || app.t([
                        "Jak moc prosvítá původní obrázek. Podržením klávesy C ho ukážeš celý.",
                        "How much of the original picture shows through. Hold C to see all of it.",
                    ])
                />
            </label>
            <button
                id="out" class="icon" on:click=move |_| canvas::zoom(app, 1.0 / 1.4)
                title=move || app.t(["Oddálit (-)", "Zoom out (-)"]) aria-label=move || app.t(["Oddálit", "Zoom out"])
            >{draw_icon(icon::OUT)}</button>
            <button
                id="fit" class="text" on:click=move |_| canvas::fit(app)
                title=move || app.t(["Ukázat celé (0)", "Show everything (0)"])
            >{move || app.t(["Celé", "Fit"])}</button>
            <button
                id="in" class="icon" on:click=move |_| canvas::zoom(app, 1.4)
                title=move || app.t(["Přiblížit (+)", "Zoom in (+)"]) aria-label=move || app.t(["Přiblížit", "Zoom in"])
            >{draw_icon(icon::IN)}</button>
        </footer>
    }
}

// ---- keys, dropped and pasted files

fn listen(app: App, dropping: RwSignal<bool>) {
    // the page stays open for as long as the browser tab, so the listeners are never removed
    let _ = window_event_listener(ev::keydown, move |e| key(app, &e));
    let _ = window_event_listener(ev::keyup, move |e| match e.key().as_str() {
        " " => canvas::hold_space(false),
        "c" | "C" => app.peek.set(false),
        _ => {}
    });
    let _ = window_event_listener(ev::blur, move |_| {
        canvas::hold_space(false);
        app.peek.set(false);
    });
    let _ = window_event_listener(ev::dragover, move |e| {
        e.prevent_default();
        dropping.set(true);
    });
    let _ = window_event_listener(ev::dragleave, move |_| dropping.set(false));
    let _ = window_event_listener(ev::drop, move |e| {
        e.prevent_default();
        dropping.set(false);
        if let Some(f) = e.data_transfer().and_then(|d| d.files()).and_then(|f| f.get(0)) {
            files::open(app, f, false);
        }
    });
    let _ = window_event_listener(ev::paste, move |e| {
        let Some(data) = e.clipboard_data() else { return };
        if let Some(f) = data.files().and_then(|f| f.get(0)) {
            e.prevent_default();
            files::open(app, f, true);
        } else if !typing(e.target())
            && let Ok(text) = data.get_data("text/plain")
            && text.trim_start().starts_with('0')
        {
            files::paste_blueprint(app, text);
        }
    });
}

/// The user writes into a field, so letters are not shortcuts.
fn typing(target: Option<web_sys::EventTarget>) -> bool {
    let fields = "input:not([type=range]):not([type=checkbox]), select, textarea";
    target.and_then(|t| t.dyn_into::<Element>().ok()).is_some_and(|e| e.matches(fields).unwrap_or(false))
}

fn key(app: App, e: &ev::KeyboardEvent) {
    if typing(e.target()) {
        return;
    }
    let key = e.key().to_lowercase();
    if e.ctrl_key() || e.meta_key() {
        match key.as_str() {
            "z" if e.shift_key() => app.redo(),
            "z" => app.undo(),
            "y" => app.redo(),
            _ => return,
        }
        e.prevent_default();
        return;
    }
    if e.alt_key() {
        return;
    }
    let on_canvas = || {
        let active = document().active_element().and_then(|a| a.dyn_into::<HtmlElement>().ok());
        active.is_some_and(|a| a.id() == "view")
    };
    let resize = |by: i64| app.brush.update(|b| *b = (i64::from(*b) + by).clamp(1, LARGEST_BRUSH.into()) as u32);
    match key.as_str() {
        " " if on_canvas() => {
            e.prevent_default();
            canvas::hold_space(true);
        }
        "c" => app.peek.set(true),
        "x" => app.mirror_x.update(|v| *v = !*v),
        "y" => app.mirror_y.update(|v| *v = !*v),
        "[" => resize(-1),
        "]" => resize(1),
        "+" | "=" => canvas::zoom(app, 1.4),
        "-" => canvas::zoom(app, 1.0 / 1.4),
        "0" => canvas::fit(app),
        "delete" | "backspace" => app.on_selection(|area| Command::Paint { area, tile: 0 }),
        "escape" => app.sel.set(None),
        k => {
            if let Some(t) = TOOLS.iter().find(|t| t.2 == k) {
                app.tool.set(t.0);
            }
        }
    }
}
