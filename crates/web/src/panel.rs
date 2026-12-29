//! The settings on the right.

use leptos::prelude::*;
use tile_art_core::dump::Tile;
use tile_art_core::params::*;
use web_sys::HtmlInputElement;

use crate::app::{App, Doc, Ground, Lang, Two, number, plural};
use crate::canvas::{look, rgb, stripes};
use crate::files;
use crate::tiles::{distance, families};

/// Range of a slider in the numbers that the user sees.
#[derive(Clone, Copy)]
struct Bar {
    min: f64,
    max: f64,
    step: f64,
    /// Shown number = value * scale.
    scale: f64,
    /// Highest number that can be typed.
    most: f64,
}

const fn bar(min: f64, max: f64) -> Bar {
    Bar { min, max, step: 1.0, scale: 1.0, most: max }
}

impl Bar {
    const fn step(self, step: f64) -> Self {
        Self { step, ..self }
    }

    const fn percent(self) -> Self {
        Self { scale: 100.0, ..self }
    }

    const fn most(self, most: f64) -> Self {
        Self { most, ..self }
    }

    fn show(self, v: f64) -> f64 {
        (v * self.scale * 1000.0).round() / 1000.0
    }
}

trait Setter: Fn(&mut Doc, f64) + Copy + Send + Sync + 'static {}
impl<F: Fn(&mut Doc, f64) + Copy + Send + Sync + 'static> Setter for F {}

fn slider(
    app: App,
    label: Two,
    bar: Bar,
    value: Signal<f64>,
    set: impl Setter,
    reset: Option<Signal<f64>>,
    disabled: Signal<bool>,
) -> AnyView {
    let shown = Memo::new(move |_| bar.show(value.get()));
    let go = move |v: f64| app.doc.update(|d| set(d, v / bar.scale));
    let part = move || ((shown.get() - bar.min) / (bar.max - bar.min)).clamp(0.0, 1.0) * 100.0;
    let back = move |_| {
        if let Some(r) = reset {
            go(bar.show(r.get_untracked()));
            app.commit();
        }
    };
    let typed = move |e| {
        let input: HtmlInputElement = event_target(&e);
        if let Some(v) = input.value().parse().ok().filter(|v: &f64| v.is_finite()) {
            go(v.clamp(bar.min, bar.most));
            app.commit();
        }
        input.set_value(&shown.get_untracked().to_string());
    };
    let changed = move || reset.is_some_and(|r| (bar.show(r.get()) - shown.get()).abs() > 1e-3);
    let hint: Two =
        ["Dvojklik na posuvník vrátí hodnotu předvolby", "Double-click the slider to get the value of the preset back"];
    view! {
        <div class="row" class:set=changed class:off=disabled>
            <span title=move || app.t(hint)>{move || app.t(label)}</span>
            <input
                type="range" min=bar.min max=bar.max step=bar.step aria-label=move || app.t(label)
                style=move || format!("--f:{}%", part()) prop:value=move || shown.get().to_string() prop:disabled=disabled
                on:input=move |e| go(event_target_value(&e).parse().unwrap_or(0.0)) on:change=move |_| app.commit()
                on:dblclick=back
            />
            <input
                type="number" step="any" aria-label=move || format!("{}, {}", app.t(label), app.t(["číslo", "number"]))
                prop:value=move || shown.get().to_string() prop:disabled=disabled on:change=typed
            />
        </div>
    }
    .into_any()
}

fn check(
    app: App,
    label: Two,
    get: impl Fn(&Doc) -> bool + Send + Sync + 'static,
    set: impl Fn(&mut Doc, bool) + Send + Sync + 'static,
) -> AnyView {
    let on = Memo::new(move |_| app.doc.with(|d| get(d)));
    view! {
        <label class="check">
            <input type="checkbox" prop:checked=on on:change=move |e| app.act(|d| set(d, event_target_checked(&e))) />
            {move || app.t(label)}
        </label>
    }
    .into_any()
}

/// A few choices next to each other.
fn seg<V: PartialEq + Copy + Send + Sync + 'static>(
    app: App,
    label: Two,
    options: Vec<(V, Two)>,
    get: impl Fn(&Doc) -> V + Send + Sync + 'static,
    set: impl Fn(V) + Copy + Send + Sync + 'static,
) -> AnyView {
    let now = Memo::new(move |_| app.doc.with(|d| get(d)));
    let buttons = options.into_iter().map(|(v, text)| {
        let on = move || (now.get() == v).to_string();
        view! { <button role="radio" aria-checked=on on:click=move |_| set(v)>{move || app.t(text)}</button> }
    });
    view! { <div class="seg" role="radiogroup" aria-label=move || app.t(label)>{buttons.collect_view()}</div> }
        .into_any()
}

fn choice<V: PartialEq + Copy + Send + Sync + 'static>(
    app: App,
    label: Two,
    options: Vec<(V, Two)>,
    get: impl Fn() -> V + Copy + Send + Sync + 'static,
    set: impl Fn(V) + Send + Sync + 'static,
) -> AnyView {
    let values: Vec<V> = options.iter().map(|o| o.0).collect();
    let options = options.into_iter().enumerate().map(|(i, (v, text))| {
        view! { <option value=i prop:selected=move || get() == v>{move || app.t(text)}</option> }
    });
    let pick = move |e| {
        if let Some(v) = event_target_value(&e).parse().ok().and_then(|i: usize| values.get(i)) {
            set(*v);
        }
    };
    view! {
        <div class="row wide">
            <span>{move || app.t(label)}</span>
            <select aria-label=move || app.t(label) on:change=pick>{options.collect_view()}</select>
        </div>
    }
    .into_any()
}

fn hint(app: App, text: Two) -> AnyView {
    view! { <p class="hint">{move || app.t(text)}</p> }.into_any()
}

fn group(
    app: App,
    title: Signal<Two>,
    summary: impl Fn() -> String + Send + Sync + 'static,
    rows: impl IntoView + 'static,
) -> AnyView {
    view! {
        <details class="group">
            <summary>{move || app.t(title.get())}<span>{summary}</span></summary>
            {rows}
        </details>
    }
    .into_any()
}

/// A swatch that looks like the tile.
pub fn chip(t: &Tile, map: bool) -> (String, String) {
    let class = match stripes(t).filter(|_| !map) {
        Some(0) => "chip left",
        Some(_) => "chip right",
        None => "chip",
    };
    (class.into(), format!("background-color:{}", rgb(look(t, map))))
}

/// How many tiles of each kind are on the canvas.
fn needed(app: App) -> String {
    let lang = app.lang.get();
    let list = app.list.get();
    let mut items: Vec<(String, String, usize)> = vec![];
    for (t, n) in list.iter().zip(app.shown.with(|g| g.counts())).filter(|(_, n)| *n > 0) {
        let label = app.catalog.with(|c| c.label(lang, &t.name));
        let sides = [" levý", " pravý", " left", " right"];
        let label = sides.iter().find_map(|s| label.strip_suffix(s)).unwrap_or(&label).to_lowercase();
        match items.iter_mut().find(|i| i.0 == t.item) {
            Some(i) => i.2 += n,
            None => items.push((t.item.clone(), label, n)),
        }
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.2));
    if items.is_empty() {
        return String::new();
    }
    let items: Vec<String> = items.iter().map(|(_, label, n)| format!("{label} {}", number(*n, lang))).collect();
    format!("{} {}.", app.t(["Na stavbu potřebuješ:", "To build it you need:"]), items.join("; "))
}

#[derive(Clone, Copy)]
struct Panel {
    app: App,
    base: Memo<Params>,
    never: Signal<bool>,
}

impl Panel {
    /// A slider for one number of the settings.
    fn field(self, label: Two, bar: Bar, get: fn(&Params) -> f64, set: fn(&mut Params, f64)) -> AnyView {
        let value = Signal::derive(move || self.app.doc.with(|d| get(&d.params)));
        let reset = Signal::derive(move || self.base.with(get));
        slider(self.app, label, bar, value, move |d, v| set(&mut d.params, v), Some(reset), self.never)
    }

    fn tiles(self) -> AnyView {
        let app = self.app;
        let sets = move || {
            let lang = app.lang.get();
            let all: Vec<(String, String)> = app.catalog.with(|c| {
                c.all()
                    .map(|s| (s.id.clone(), if lang == Lang::Cs { &s.name_cs } else { &s.name_en }.clone()))
                    .collect()
            });
            let option = |(id, name): (String, String)| {
                let mine = id.clone();
                view! { <option value=id prop:selected=move || app.doc.with(|d| d.set == mine)>{name}</option> }
            };
            all.into_iter().map(option).collect_view()
        };
        let use_set = move |e| {
            let id = event_target_value(&e);
            let first = app.catalog.with_untracked(|c| c.set(&id).first.clone());
            app.act(|d| (d.set, d.tile) = (id, first));
        };
        let set = move || {
            view! { <select id="set" aria-label=move || app.t(["Sada dlaždic", "Tile set"]) on:change=use_set>{sets}</select> }
        };
        let choices = Memo::new(move |_| {
            let lang = app.lang.get();
            app.catalog.with(|c| {
                let tiles = app.doc.with(|d| c.tiles(d));
                tiles.into_iter().map(|t| (c.label(lang, &t.name), t.name)).collect::<Vec<_>>()
            })
        });
        let tiles = move || {
            let option = |(label, name): (String, String)| {
                let mine = name.clone();
                view! { <option value=name prop:selected=move || app.list.with(|l| l[0].name == mine)>{label}</option> }
            };
            choices.get().into_iter().map(option).collect_view()
        };
        let one = move || {
            let sample = move || app.list.with(|l| chip(&l[0], app.map_look.get()));
            view! {
                <div class="tile">
                    <span class=move || sample().0 style=move || sample().1></span>
                    <div>
                        {set()}
                        <select
                            id="tile" aria-label=move || app.t(["Dlaždice", "Tile"])
                            on:change=move |e| app.act(|d| d.tile = event_target_value(&e))
                        >{tiles}</select>
                    </div>
                </div>
            }
        };
        let multi = Memo::new(move |_| app.doc.with(|d| d.multi));
        let tint = move |d: &mut Doc, on: bool| {
            d.tint = on;
            app.catalog.with_untracked(|c| {
                if !on && c.is_tint(&d.tile) {
                    d.tile.clone_from(&c.set(&d.set).first);
                }
            });
        };
        let deck = move || {
            app.doc.with(|d| {
                !d.multi && !d.blank && d.tile.ends_with("spaceship-floor") && d.params.fill.what != What::Silhouette
            })
        };
        let no_tint = move || app.doc.with(|d| d.multi && !d.tint);
        view! {
            <div class="group">
                {seg(app, ["Režim", "Mode"], vec![
                    (false, ["Jedna dlaždice", "One tile"]), (true, ["Více barev", "Several colors"]),
                ], |d| d.multi, move |v| app.set_mode(v))}
                <Show when=move || multi.get() fallback=one>
                    {set()}
                    {hint(app, ["Kliknutím dlaždici zakážeš nebo povolíš.", "Click a tile to forbid or allow it."])}
                    {palette(app)}
                </Show>
                <div title=move || app.t([
                    "Přidá 36 barevných dlaždic. Bez modu by je hra při vložení plánu odmítla.",
                    "Adds 36 colored tiles. Without the mod the game refuses them.",
                ])>{check(app, ["Mám mod Color Coding", "I use the Color Coding mod"], |d| d.tint, tint)}</div>
                <Show when=no_tint>
                    {hint(app, [
                        "Základní hra má jen šedou, hnědou a žlutou. Další barvy přidá mod Color Coding.",
                        "The base game has only gray, brown and yellow. The Color Coding mod adds more colors.",
                    ])}
                </Show>
                <Show when=deck>
                    {hint(app, [
                        "Loď v SE se uzavře jen s podlahou bez mezer. Vyber níže Siluetu.",
                        "A ship in SE is sealed only by a floor without gaps. Choose Silhouette below.",
                    ])}
                </Show>
            </div>
        }
        .into_any()
    }

    fn size(self, picture: Memo<bool>) -> AnyView {
        let app = self.app;
        let width = Signal::derive(move || f64::from(app.doc.with(|d| d.params.size.width)));
        let real = move || app.made.with(|m| m.info.height as f64);
        let height = Signal::derive(move || app.doc.with(|d| d.params.size.height).map_or_else(real, f64::from));
        let ratio = Signal::derive(move || app.doc.with(|d| d.params.size.height.is_none()));
        let keep = move |d: &mut Doc, on: bool| {
            let now = app.made.with_untracked(|m| m.info.height.max(1) as u32);
            d.params.size.height = if on { None } else { Some(now) };
        };
        let bar = bar(10.0, 600.0).most(2000.0);
        let set_width = |d: &mut Doc, v: f64| {
            d.params.size.width = v as u32;
            d.sized = true;
        };
        view! {
            <div class="group">
                {slider(app, ["Šířka", "Width"], bar, width, set_width, None, self.never)}
                {slider(app, ["Výška", "Height"], bar, height, |d, v| d.params.size.height = Some(v as u32), None, ratio)}
                <Show when=move || picture.get()>
                    {check(app, ["Zachovat poměr stran", "Keep proportions"], |d| d.params.size.height.is_none(), keep)}
                    {check(app, ["Rozměr počítat bez prázdných okrajů", "Size without empty margins"],
                        |d| d.params.size.trim, |d, on| d.params.size.trim = on)}
                </Show>
            </div>
        }
        .into_any()
    }

    fn colors(self) -> AnyView {
        let app = self.app;
        let count = |p: &Params| p.colors.as_ref().map_or(0.0, |c| f64::from(c.count));
        let set_count = |p: &mut Params, v: f64| {
            if let Some(c) = &mut p.colors {
                c.count = v as u32;
            }
        };
        let stretch = |d: &mut Doc, on: bool| {
            if let Some(c) = &mut d.params.colors {
                c.stretch = on;
            }
        };
        view! {
            <div class="group">
                {self.field(["Počet barev", "Colors"], bar(2.0, 32.0), count, set_count)}
                <div id="colors" role="group" aria-label=move || app.t(["Barvy obrázku", "Colors of the picture"])>
                    {color_list(app)}
                </div>
                <Show when=move || app.doc.with(|d| !d.pins.is_empty())>
                    <button class="text plain" on:click=move |_| app.act(|d| d.pins.clear())>
                        {move || app.t(["Zpět na automatické", "Back to automatic"])}
                    </button>
                </Show>
                {check(app, ["Využít všechny odstíny dlaždic", "Use the whole range of shades"],
                    |d| d.params.colors.as_ref().is_some_and(|c| c.stretch), stretch)}
            </div>
        }
        .into_any()
    }

    fn fill(self) -> AnyView {
        let app = self.app;
        let what = Memo::new(move |_| app.doc.with(|d| d.params.fill.what));
        let kind = |d: &Doc| match d.params.fill.threshold {
            Threshold::Auto => 0,
            Threshold::Fixed(_) => 1,
            Threshold::Local { .. } => 2,
        };
        let now = Memo::new(move |_| app.doc.with(kind));
        let used = move || app.made.with(|m| m.info.threshold);
        let choose = move |v: i32| {
            let used = app.made.with_untracked(|m| m.info.threshold).unwrap_or(0.5);
            app.act(|d| {
                d.params.fill.threshold = match v {
                    0 => Threshold::Auto,
                    1 => Threshold::Fixed((used * 100.0).round() / 100.0),
                    _ => Threshold::Local { radius: 5, offset: 0.08 },
                }
            });
        };
        let fixed = Signal::derive(move || {
            app.doc.with(|d| if let Threshold::Fixed(t) = d.params.fill.threshold { f64::from(t) } else { 0.5 })
        });
        let radius =
            |p: &Params| if let Threshold::Local { radius, .. } = p.fill.threshold { radius.into() } else { 5.0 };
        let offset =
            |p: &Params| if let Threshold::Local { offset, .. } = p.fill.threshold { offset.into() } else { 0.08 };
        let set_radius = |p: &mut Params, v: f64| {
            if let Threshold::Local { radius, .. } = &mut p.fill.threshold {
                *radius = v as u32;
            }
        };
        let set_offset = |p: &mut Params, v: f64| {
            if let Threshold::Local { offset, .. } = &mut p.fill.threshold {
                *offset = v as f32;
            }
        };
        view! {
            <div class="group">
                {seg(app, ["Kam dát dlaždice", "Where to put tiles"], vec![
                    (What::Dark, ["Tmavá místa", "Dark parts"]), (What::Light, ["Světlá místa", "Light parts"]),
                    (What::Silhouette, ["Silueta", "Silhouette"]),
                ], |d| d.params.fill.what, move |v| app.act(|d| d.params.fill.what = v))}
                <Show when=move || what.get() != What::Silhouette fallback=move || hint(app, [
                    "Dlaždice vyplní vše, co není pozadí.", "Tiles fill everything that is not background.",
                ])>
                    {seg(app, ["Práh", "Threshold"], vec![
                        (0, ["Automaticky", "Automatic"]), (1, ["Ruční", "Manual"]), (2, ["Podle okolí", "Local"]),
                    ], kind, choose)}
                    <Show when=move || now.get() == 0>
                        <div class="row wide">
                            <span>{move || app.t(["Zvolený práh", "Chosen value"])}</span>
                            <span>{move || used().map(|t| format!("{:.0} %", t * 100.0))}</span>
                        </div>
                    </Show>
                    <Show when=move || now.get() == 1>
                        {slider(app, ["Práh", "Threshold"], bar(0.0, 100.0).percent(), fixed,
                            |d, v| d.params.fill.threshold = Threshold::Fixed(v as f32), None, self.never)}
                    </Show>
                    <Show when=move || now.get() == 2>
                        {self.field(["Okolí", "Radius"], bar(1.0, 40.0), radius, set_radius)}
                        {self.field(["Citlivost", "Sensitivity"], bar(0.0, 30.0).percent(), offset, set_offset)}
                    </Show>
                    {self.field(["Uzavřít okraj", "Closed edge"], bar(0.0, 10.0), |p| p.fill.rim.into(), |p, v| p.fill.rim = v as u32)}
                </Show>
            </div>
        }
        .into_any()
    }

    fn background(self) -> AnyView {
        let app = self.app;
        let kind = |d: &Doc| match d.params.background.mode {
            BackgroundMode::Keep => 0,
            BackgroundMode::Auto => 1,
            BackgroundMode::Color(_) => 2,
        };
        let now = Memo::new(move |_| app.doc.with(kind));
        let choose = move |v: i32| {
            app.act(|d| {
                d.params.background.mode = match v {
                    0 => BackgroundMode::Keep,
                    1 => BackgroundMode::Auto,
                    _ => BackgroundMode::Color([0; 3]),
                }
            });
        };
        let color = move || {
            app.doc
                .with(|d| if let BackgroundMode::Color(c) = d.params.background.mode { rgb(c) } else { String::new() })
        };
        let pick = move |e| {
            let text = event_target_value(&e);
            let part = |i: usize| text.get(i..i + 2).and_then(|t| u8::from_str_radix(t, 16).ok()).unwrap_or(0);
            app.doc.update(|d| d.params.background.mode = BackgroundMode::Color([part(1), part(3), part(5)]));
        };
        let summary = move || {
            app.t(match now.get() {
                0 => ["jen průhledné", "transparent only"],
                1 => ["odstranit samo", "removed automatically"],
                _ => ["vlastní barva", "own color"],
            })
            .into()
        };
        group(
            app,
            Signal::stored(["Pozadí", "Background"]),
            summary,
            view! {
                {seg(app, ["Pozadí", "Background"], vec![
                    (0, ["Nechat", "Keep"]), (1, ["Odstranit", "Remove"]), (2, ["Barva", "Color"]),
                ], kind, choose)}
                <Show when=move || now.get() == 2>
                    <div class="row wide">
                        <span>{move || app.t(["Barva pozadí", "Color"])}</span>
                        <input
                            type="color" aria-label=move || app.t(["Barva pozadí", "Color"]) prop:value=color
                            on:input=pick on:change=move |_| app.commit()
                        />
                    </div>
                </Show>
                <Show when=move || now.get() != 0>
                    {self.field(["Tolerance"; 2], bar(0.0, 50.0).step(0.5).percent(),
                        |p| p.background.tolerance.into(), |p, v| p.background.tolerance = v as f32)}
                    {check(app, ["Jen pozadí spojené s okrajem", "Only background touching the edge"],
                        |d| d.params.background.from_edges, |d, on| d.params.background.from_edges = on)}
                </Show>
                {check(app, ["Nechat jen největší kus", "Keep only the largest piece"],
                    |d| d.params.background.keep_largest, |d, on| d.params.background.keep_largest = on)}
            },
        )
    }

    fn tone(self, multi: Memo<bool>) -> AnyView {
        let app = self.app;
        let title = Signal::derive(move || {
            if multi.get() {
                ["Jas a kontrast", "Light and contrast"]
            } else {
                ["Jas a ostrost", "Light and sharpness"]
            }
        });
        let changed = move |d: &Doc| {
            let t = &d.params.tone;
            let sharpen = if d.multi { 0.0 } else { t.sharpen };
            Tone { sharpen, ..t.clone() } != Tone::default()
        };
        group(
            app,
            title,
            move || changed_text(app, app.doc.with(changed)),
            view! {
                {self.field(["Jas", "Brightness"], bar(-100.0, 100.0).percent(), |p| p.tone.brightness.into(), |p, v| p.tone.brightness = v as f32)}
                {self.field(["Kontrast", "Contrast"], bar(-100.0, 100.0).percent(), |p| p.tone.contrast.into(), |p, v| p.tone.contrast = v as f32)}
                {self.field(["Gama", "Gamma"], bar(0.2, 4.0).step(0.05), |p| p.tone.gamma.into(), |p, v| p.tone.gamma = v as f32)}
                <Show when=move || !multi.get()>
                    {self.field(["Doostření", "Sharpen"], bar(0.0, 3.0).step(0.1), |p| p.tone.sharpen.into(), |p, v| p.tone.sharpen = v as f32)}
                </Show>
            },
        )
    }

    fn dither(self) -> AnyView {
        let app = self.app;
        let kinds: Vec<(Dither, Two)> = vec![
            (Dither::None, ["Bez ditheringu", "No dithering"]),
            (Dither::FloydSteinberg, ["Floyd-Steinberg"; 2]),
            (Dither::Atkinson, ["Atkinson"; 2]),
            (Dither::Bayer4, ["Pravidelný 4 × 4", "Ordered 4 × 4"]),
            (Dither::Bayer8, ["Pravidelný 8 × 8", "Ordered 8 × 8"]),
            (Dither::Noise, ["Šum", "Noise"]),
        ];
        let now = Memo::new(move |_| app.doc.with(|d| d.params.fill.dither));
        let names = kinds.clone();
        let summary =
            move || names.iter().find(|k| k.0 == now.get()).map(|k| app.t(k.1).to_lowercase()).unwrap_or_default();
        group(
            app,
            Signal::stored(["Dithering"; 2]),
            summary,
            view! {
                {choice(app, ["Způsob", "Method"], kinds, move || now.get(), move |v| app.act(|d| d.params.fill.dither = v))}
                <Show when=move || now.get() != Dither::None>
                    {self.field(["Síla", "Strength"], bar(0.0, 100.0).percent(),
                        |p| p.fill.dither_strength.into(), |p, v| p.fill.dither_strength = v as f32)}
                </Show>
            },
        )
    }

    fn cleanup(self) -> AnyView {
        let app = self.app;
        let summary = move || {
            let c = app.doc.with(|d| d.params.cleanup.clone());
            let used: Vec<&str> = [
                (c.specks > 0, ["tečky", "specks"]),
                (c.holes > 0, ["díry", "holes"]),
                (c.smooth > 0, ["vyhlazení", "smoothing"]),
                (c.min_thickness > 1, ["tloušťka", "thickness"]),
                (c.connect > 0, ["spojení", "joining"]),
                (c.outline > 0, ["obrys", "outline"]),
            ]
            .into_iter()
            .filter(|u| u.0)
            .map(|u| app.t(u.1))
            .collect();
            if used.is_empty() { app.t(["nic", "nothing"]).into() } else { used.join(", ") }
        };
        group(
            app,
            Signal::stored(["Tvar a úklid", "Shape and cleanup"]),
            summary,
            view! {
                {self.field(["Smazat tečky", "Remove specks"], bar(0.0, 100.0), |p| p.cleanup.specks.into(), |p, v| p.cleanup.specks = v as u32)}
                {self.field(["Zaplnit díry", "Fill holes"], bar(0.0, 200.0), |p| p.cleanup.holes.into(), |p, v| p.cleanup.holes = v as u32)}
                {self.field(["Vyhladit", "Smooth"], bar(0.0, 10.0), |p| p.cleanup.smooth.into(), |p, v| p.cleanup.smooth = v as u32)}
                {self.field(["Nejtenčí čára", "Thinnest line"], bar(0.0, 10.0), |p| p.cleanup.min_thickness.into(), |p, v| p.cleanup.min_thickness = v as u32)}
                {self.field(["Rozšířit", "Grow"], bar(-10.0, 10.0), |p| p.cleanup.grow.into(), |p, v| p.cleanup.grow = v as i32)}
                {self.field(["Spojit kusy", "Join pieces"], bar(0.0, 10.0), |p| p.cleanup.connect.into(), |p, v| p.cleanup.connect = v as u32)}
                {self.field(["Jen obrys", "Outline only"], bar(0.0, 20.0), |p| p.cleanup.outline.into(), |p, v| p.cleanup.outline = v as u32)}
                {check(app, ["Nechat jen největší kus", "Keep only the largest piece"],
                    |d| d.params.cleanup.keep_largest, |d, on| d.params.cleanup.keep_largest = on)}
            },
        )
    }

    fn symmetry(self) -> AnyView {
        let app = self.app;
        let axis = Memo::new(move |_| app.doc.with(|d| d.params.cleanup.symmetry.axis));
        let summary = move || {
            app.t(match axis.get() {
                Axis::None => ["vypnutá", "off"],
                Axis::Horizontal => ["nahoře a dole", "top and bottom"],
                Axis::Vertical => ["vlevo a vpravo", "left and right"],
            })
            .into()
        };
        let source = move |first: Two, second: Two| {
            seg(
                app,
                ["Vzor", "Copy from"],
                vec![(Half::Both, ["Obě půlky", "Both"]), (Half::First, first), (Half::Second, second)],
                |d| d.params.cleanup.symmetry.source,
                move |v| app.act(|d| d.params.cleanup.symmetry.source = v),
            )
        };
        let center =
            Signal::derive(move || f64::from(app.doc.with(|d| d.params.cleanup.symmetry.center).unwrap_or(0.5)));
        let find = move |d: &mut Doc, on: bool| {
            let now = app.made.with_untracked(|m| m.info.axis).unwrap_or(0.5);
            d.params.cleanup.symmetry.center = if on { None } else { Some(now) };
        };
        group(
            app,
            Signal::stored(["Symetrie obrázku", "Symmetry"]),
            summary,
            view! {
                {seg(app, ["Osa", "Axis"], vec![
                    (Axis::None, ["Vypnutá", "Off"]), (Axis::Horizontal, ["Nahoře a dole", "Top, bottom"]),
                    (Axis::Vertical, ["Vlevo a vpravo", "Left, right"]),
                ], |d| d.params.cleanup.symmetry.axis, move |v| app.act(|d| d.params.cleanup.symmetry.axis = v))}
                <Show when=move || axis.get() == Axis::Vertical>{source(["Levá", "Left"], ["Pravá", "Right"])}</Show>
                <Show when=move || axis.get() == Axis::Horizontal>{source(["Horní", "Top"], ["Dolní", "Bottom"])}</Show>
                <Show when=move || axis.get() != Axis::None>
                    {check(app, ["Najít osu automaticky", "Find the axis automatically"],
                        |d| d.params.cleanup.symmetry.center.is_none(), find)}
                    <Show when=move || app.doc.with(|d| d.params.cleanup.symmetry.center.is_some())>
                        {slider(app, ["Poloha osy", "Axis position"], bar(0.0, 100.0).step(0.5).percent(), center,
                            |d, v| d.params.cleanup.symmetry.center = Some(v as f32), Some(Signal::stored(0.5)), self.never)}
                    </Show>
                </Show>
            },
        )
    }

    fn geometry(self) -> AnyView {
        let app = self.app;
        let side = |label: Two, i: usize, far: bool| {
            let get = Signal::derive(move || {
                let c = app.doc.with(|d| d.params.geometry.crop).unwrap_or([0.0, 0.0, 1.0, 1.0]);
                f64::from(if far { 1.0 - c[i] - c[i + 2] } else { c[i] })
            });
            let set = move |d: &mut Doc, v: f64| {
                let v = v as f32;
                let mut c = d.params.geometry.crop.unwrap_or([0.0, 0.0, 1.0, 1.0]);
                if far {
                    c[i + 2] = (1.0 - c[i] - v).max(0.02);
                } else {
                    let end = c[i] + c[i + 2];
                    c[i] = v.min(end - 0.02).max(0.0);
                    c[i + 2] = end - c[i];
                }
                let whole = c[0] < 1e-4 && c[1] < 1e-4 && c[2] > 0.9999 && c[3] > 0.9999;
                d.params.geometry.crop = (!whole).then_some(c);
            };
            slider(app, label, bar(0.0, 90.0).percent(), get, set, Some(Signal::stored(0.0)), self.never)
        };
        let angle = Signal::derive(move || f64::from(app.doc.with(|d| d.params.geometry.angle)));
        let button = |label: Two, change: fn(&mut Geometry)| {
            view! { <button on:click=move |_| app.act(|d| change(&mut d.params.geometry))>{move || app.t(label)}</button> }
        };
        let changed = move || changed_text(app, app.doc.with(|d| d.params.geometry != Geometry::default()));
        group(
            app,
            Signal::stored(["Ořez a otočení", "Crop and rotation"]),
            changed,
            view! {
                {side(["Zleva", "Left"], 0, false)}
                {side(["Zprava", "Right"], 0, true)}
                {side(["Shora", "Top"], 1, false)}
                {side(["Zdola", "Bottom"], 1, true)}
                {slider(app, ["Narovnat", "Straighten"], bar(-45.0, 45.0).step(0.5), angle,
                    |d, v| d.params.geometry.angle = v as f32, Some(Signal::stored(0.0)), self.never)}
                <div class="seg">
                    {button(["Otočit o 90°", "Turn 90°"], |g| g.quarter_turns = (g.quarter_turns + 1) % 4)}
                    {button(["Převrátit ↔", "Flip ↔"], |g| g.flip_x = !g.flip_x)}
                    {button(["Převrátit ↕", "Flip ↕"], |g| g.flip_y = !g.flip_y)}
                </div>
            },
        )
    }

    fn plan(self) -> AnyView {
        let app = self.app;
        let part = move || app.doc.with(|d| d.part);
        let summary = move || match part() {
            None => app.t(["jeden kus", "one piece"]).into(),
            Some(n) => format!("{} {n}", app.t(["kniha po", "book by"])),
        };
        group(
            app,
            Signal::stored(["Plán", "Blueprint"]),
            summary,
            view! {
                {choice(app, ["Rozdělit", "Split"], vec![
                    (None, ["Jeden plán", "One blueprint"]),
                    (Some(32), ["Kniha, díly 32 × 32", "Book, parts of 32 × 32"]),
                    (Some(64), ["Kniha, díly 64 × 64", "Book, parts of 64 × 64"]),
                    (Some(128), ["Kniha, díly 128 × 128", "Book, parts of 128 × 128"]),
                    (Some(256), ["Kniha, díly 256 × 256", "Book, parts of 256 × 256"]),
                ], part, move |v| app.act(|d| d.part = v))}
                <p class="hint" id="need">{move || needed(app)}</p>
                <Show when=move || part().is_some()>
                    {hint(app, [
                        "Díly se ve hře samy přichytí ke společné mřížce.",
                        "In the game the parts snap to a common grid by themselves.",
                    ])}
                </Show>
            },
        )
    }

    fn file(self) -> AnyView {
        let app = self.app;
        let paste = move |e| {
            let text = event_target_value(&e);
            if !text.trim().is_empty() {
                event_target::<web_sys::HtmlTextAreaElement>(&e).set_value("");
                files::paste_blueprint(app, text);
            }
        };
        let summary = move || app.t(["projekt, cizí plán, vlastní mody", "project, blueprints, own mods"]).into();
        group(
            app,
            Signal::stored(["Soubor", "File"]),
            summary,
            view! {
                <div class="seg">
                    <button on:click=move |_| files::save_project(app)>{move || app.t(["Uložit projekt", "Save project"])}</button>
                    <button on:click=move |_| files::save_blueprint(app)>{move || app.t(["Uložit plán", "Save blueprint"])}</button>
                </div>
                {hint(app, [
                    "Projekt je obrázek, nastavení i malůvky v jednom souboru. Vrátíš se k němu přes Otevřít.",
                    "A project is the picture, the settings and your drawing in one file. Use Open to get back to it.",
                ])}
                <textarea
                    id="paste" rows="2" spellcheck="false" on:input=paste
                    aria-label=move || app.t(["Plán ze hry k úpravě", "Blueprint from the game to edit"])
                    placeholder=move || app.t(["Sem vlož plán ze hry, když ho chceš upravit", "Paste a blueprint from the game here to edit it"])
                ></textarea>
                {hint(app, [
                    "Dlaždice z jiných modů: spusť hru jednou s parametrem --dump-data a přes Otevřít načti soubor data-raw-dump.json ze složky script-output.",
                    "Tiles of other mods: run the game once with the option --dump-data, then use Open for the file data-raw-dump.json in the folder script-output.",
                ])}
            },
        )
    }

    fn view(self) -> AnyView {
        let app = self.app;
        let ground = move || {
            app.t(match app.ground.get() {
                Ground::Grass => ["tráva", "grass"],
                Ground::Sand => ["písek", "sand"],
                Ground::Space => ["vesmír", "space"],
                Ground::White => ["bílá", "white"],
            })
            .into()
        };
        group(
            app,
            Signal::stored(["Zobrazení", "View"]),
            ground,
            view! {
                {choice(app, ["Podklad", "Ground"], vec![
                    (Ground::Grass, ["Tráva", "Grass"]), (Ground::Sand, ["Písek", "Sand"]),
                    (Ground::Space, ["Vesmír", "Space"]), (Ground::White, ["Bílá", "White"]),
                ], move || app.ground.get(), move |v| app.ground.set(v))}
                {choice(app, ["Barva dlaždic", "Tile color"], vec![
                    (false, ["Jako ve hře (přibližně)", "As in the game (roughly)"]), (true, ["Jako na mapě", "As on the map"]),
                ], move || app.map_look.get(), move |v| app.map_look.set(v))}
                <label class="check">
                    <input type="checkbox" prop:checked=app.joints on:change=move |e| app.joints.set(event_target_checked(&e)) />
                    {move || app.t(["Spáry mezi dlaždicemi", "Joints between tiles"])}
                </label>
                {choice(app, ["Jazyk", "Language"], vec![(Lang::Cs, ["Čeština"; 2]), (Lang::En, ["English"; 2])],
                    move || app.lang.get(), move |v| app.lang.set(v))}
                <p class="hint">
                    {move || app.t([
                        "Obrázky zůstávají v tvém počítači. Nezávislý projekt, není od Wube Software.",
                        "Pictures stay on your computer. An independent project, not made by Wube Software.",
                    ])}
                    " "
                    <a href=env!("CARGO_PKG_REPOSITORY") target="_blank" rel="noopener">
                        {move || app.t(["Návod a zdrojový kód", "Guide and source code"])}
                    </a>
                    ", "
                    <a href="licenses.txt" target="_blank">{move || app.t(["licence knihoven", "licenses of libraries"])}</a>
                </p>
            },
        )
    }
}

fn changed_text(app: App, changed: bool) -> String {
    app.t(if changed { ["upraveno", "changed"] } else { ["beze změny", "unchanged"] }).into()
}

/// The tiles in rows by family; a click forbids or allows one, a click on the name the whole row.
fn palette(app: App) -> impl IntoView {
    let off = move |name: &str| app.doc.with(|d| d.off.iter().any(|n| n == name));
    let row = move |(family, tiles): (String, Vec<Tile>)| {
        let names: Vec<String> = tiles.iter().map(|t| t.name.clone()).collect();
        let whole = move |_| {
            let some = names.iter().any(|n| !untrack(|| off(n)));
            app.allow(names.clone(), !some);
        };
        let chips = tiles.into_iter().map(|t| {
            let (class, style) = chip(&t, app.map_look.get());
            let label = app.catalog.with(|c| c.label(app.lang.get(), &t.name));
            let (name, mine) = (t.name.clone(), t.name.clone());
            view! {
                <button
                    class=class style=style title=label.clone() aria-label=label data-name=t.name
                    aria-pressed=move || (!off(&mine)).to_string()
                    on:click=move |_| app.allow(vec![name.clone()], untrack(|| off(&name)))
                ></button>
            }
        });
        let title = app.t(["Zakázat nebo povolit celou řadu", "Forbid or allow the whole row"]);
        view! {
            <button class="family" title=title on:click=whole>{family}</button>
            <div>{chips.collect_view()}</div>
        }
    };
    view! {
        <div class="palette" role="group" aria-label=move || app.t(["Povolené dlaždice", "Allowed tiles"])>
            {move || families(&app.list.get(), app.lang.get()).into_iter().map(row).collect_view()}
        </div>
    }
}

/// Colors of the picture with a choice of the tile for each.
fn color_list(app: App) -> impl IntoView {
    let found = Memo::new(move |_| app.made.with(|m| m.info.colors.clone()));
    let row = move |i: usize| {
        let all = found.get();
        let f = all[i].clone();
        let list = app.list.get();
        let map = app.map_look.get();
        let label = |t: &Tile| app.catalog.with(|c| c.label(app.lang.get(), &t.name));
        // the result can be older than the list of tiles for a moment
        let tile = |n: u8| (n as usize).checked_sub(1).and_then(|n| list.get(n));
        let chosen = tile(f.tile).map(|t| t.name.clone());
        let share = if f.share < 0.01 { "< 1 %".into() } else { format!("{:.0} %", f.share * 100.0) };
        let automatic = tile(f.auto).map(label).unwrap_or_default() + app.t([" (samo)", " (auto)"]);
        let options = list.iter().filter(|t| app.doc.with(|d| !d.off.contains(&t.name))).map(|t| {
            let on = f.pinned && chosen.as_ref() == Some(&t.name);
            view! { <option value=t.name.clone() prop:selected=on>{label(t)}</option> }
        });
        let options = options.collect_view();
        let colors: Vec<[u8; 3]> = all.iter().map(|f| f.color).collect();
        let pick = move |e| {
            let value = event_target_value(&e);
            app.act(|d| {
                // the older choice for the same color goes away
                d.pins.retain(|p| (0..colors.len()).min_by_key(|n| distance(colors[*n], p.color)) != Some(i));
                if value != "auto" {
                    let tile = (value != "empty").then_some(value);
                    d.pins.push(crate::tiles::NamedPin { color: colors[i], tile });
                }
            });
        };
        let shown = tile(f.tile).map_or("none".into(), |t| rgb(look(t, map)));
        view! {
            <div class="color" class:set=f.pinned>
                <span class="pair">
                    <i style=format!("background:{}", rgb(f.color))></i>
                    <i style=format!("background:{shown}")></i>
                </span>
                <select aria-label=format!("{} {}", app.t(["Dlaždice pro barvu", "Tile for color"]), rgb(f.color)) on:change=pick>
                    <option value="auto" prop:selected=!f.pinned>{automatic}</option>
                    <option value="empty" prop:selected=f.pinned && f.tile == 0>{app.t(["Prázdné místo", "Empty place"])}</option>
                    {options}
                </select>
                <span>{share}</span>
            </div>
        }
    };
    move || (0..found.with(Vec::len)).map(row).collect_view()
}

pub fn panel(app: App) -> impl IntoView {
    let p = Panel { app, base: Memo::new(move |_| app.base_params()), never: Signal::stored(false) };
    let picture = Memo::new(move |_| app.doc.with(|d| !d.blank));
    let multi = Memo::new(move |_| app.doc.with(|d| d.multi));
    let dither = Memo::new(move |_| app.doc.with(|d| !d.multi && d.params.fill.what != What::Silhouette));
    view! {
        <aside id="panel" aria-label=move || app.t(["Nastavení", "Settings"])>
            {p.tiles()}
            {p.size(picture)}
            <Show when=move || picture.get()>
                <Show when=move || multi.get() fallback=move || p.fill()>{p.colors()}</Show>
                {p.background()}
                {p.tone(multi)}
                <Show when=move || dither.get()>{p.dither()}</Show>
                {p.cleanup()}
                {p.symmetry()}
                {p.geometry()}
            </Show>
            {p.plan()}
            {p.file()}
            {p.view()}
        </aside>
    }
}

/// "150 × 90, 5 210 tiles"
pub fn count(app: App) -> String {
    let lang = app.lang.get();
    let (w, h, n) = app.shown.with(|g| (g.w, g.h, g.total()));
    let tiles = plural(n, lang, ["dlaždice", "dlaždice", "dlaždic"], ["tile", "tiles"]);
    format!("{} × {}, {tiles}", number(w, lang), number(h, lang))
}
