//! The state of the page and what happens when it changes.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::{Deserialize, Serialize};
use tile_art_core::dump::Tile;
use tile_art_core::edit::{Command, KEEP, Layer};
use tile_art_core::params::Geometry;
use tile_art_core::presets::{self, Preset};
use tile_art_core::raster::Area;
use tile_art_core::{Grid, Info, Params};

use crate::tiles::{Catalog, NamedPin, compose, distance};
use crate::worker::{Answer, Ask, ask};
use crate::{canvas, files};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    Cs,
    En,
}

/// A text in Czech and English.
pub type Two = [&'static str; 2];

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ground {
    Grass,
    Sand,
    Space,
    White,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Pan,
    Select,
    Pencil,
    Eraser,
    Line,
    Rect,
    Ellipse,
    Fill,
    Restore,
}

/// What the user made, apart from the picture and the drawing. Saved in projects.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Doc {
    /// Drawing without a picture.
    pub blank: bool,
    /// Without tiles and pins, `compose` adds them.
    pub params: Params,
    pub preset: String,
    pub multi: bool,
    /// Settings of the other mode (one tile, several colors).
    pub other: Option<(Params, String)>,
    /// The width was chosen by hand and presets do not change it.
    pub sized: bool,
    pub set: String,
    pub tile: String,
    /// The user has the mod Color Coding.
    pub tint: bool,
    /// Tiles that must not be used.
    pub off: Vec<String>,
    pub pins: Vec<NamedPin>,
    /// Size of the parts of a book.
    pub part: Option<u32>,
}

pub fn preset(id: &str) -> Preset {
    presets::find(id).unwrap_or_else(|| presets::all().swap_remove(0))
}

impl Default for Doc {
    fn default() -> Self {
        let first = preset("ship-detail");
        Self {
            blank: false,
            params: first.params,
            preset: first.id.into(),
            multi: false,
            other: None,
            sized: false,
            set: "base".into(),
            tile: "concrete".into(),
            tint: false,
            off: vec![],
            pins: vec![],
            part: None,
        }
    }
}

/// A saved preset. The geometry belongs to the picture and is not in it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct OwnPreset {
    pub n: u32,
    pub params: Params,
}

impl OwnPreset {
    pub fn id(&self) -> String {
        format!("own-{}", self.n)
    }
}

/// The last result of the conversion.
#[derive(Default)]
pub struct Made {
    pub grid: Grid,
    pub info: Info,
    /// The part of the original picture that became tiles.
    pub area: Area,
}

#[derive(Clone, PartialEq)]
pub enum Name {
    Nothing,
    Example,
    Pasted,
    File(String),
}

#[derive(Clone, PartialEq)]
struct Snap {
    doc: Doc,
    layer: Option<Arc<Layer>>,
}

#[derive(Default)]
struct History {
    past: Vec<Snap>,
    future: Vec<Snap>,
    last: Option<Snap>,
}

/// Undo steps, and the cells in them, that are kept.
const STEPS: usize = 100;
const STEP_CELLS: usize = 200_000_000;

thread_local! {
    static HISTORY: RefCell<History> = RefCell::default();
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static AGAIN: Cell<bool> = const { Cell::new(false) };
    static SAVING: Cell<u32> = const { Cell::new(0) };
}

#[derive(Clone, Copy)]
pub struct App {
    pub catalog: RwSignal<Catalog>,
    pub doc: RwSignal<Doc>,
    pub layer: RwSignal<Option<Arc<Layer>>>,
    pub own: RwSignal<Vec<OwnPreset>>,
    /// Grows with every opened picture.
    pub picture: RwSignal<u32>,
    pub picture_width: RwSignal<u32>,
    pub name: RwSignal<Name>,

    pub made: RwSignal<Arc<Made>>,
    /// The generated tiles with the drawing over them.
    pub shown: RwSignal<Arc<Grid>>,
    pub pieces: RwSignal<usize>,
    /// The meaning of the numbers in the grids.
    pub list: Memo<Arc<Vec<Tile>>>,

    pub can_undo: RwSignal<bool>,
    pub can_redo: RwSignal<bool>,
    pub message: RwSignal<Option<String>>,

    pub tool: RwSignal<Tool>,
    pub brush: RwSignal<u32>,
    pub mirror_x: RwSignal<bool>,
    pub mirror_y: RwSignal<bool>,
    pub ink: RwSignal<Option<String>>,
    pub sel: RwSignal<Option<Area>>,
    pub hover: RwSignal<Option<(i32, i32)>>,
    pub dragging: RwSignal<bool>,
    pub peek: RwSignal<bool>,
    /// How much the original shows through, 0 to 100.
    pub under: RwSignal<f64>,

    pub lang: RwSignal<Lang>,
    pub ground: RwSignal<Ground>,
    pub joints: RwSignal<bool>,
    pub map_look: RwSignal<bool>,
}

#[derive(Serialize, Deserialize)]
struct Look {
    lang: Lang,
    ground: Ground,
    joints: bool,
    map_look: bool,
}

impl App {
    pub fn new() -> Self {
        let look: Option<Look> = files::stored("tile-art-look");
        let guess = || {
            let language = window().navigator().language().unwrap_or_default();
            if language.starts_with("cs") || language.starts_with("sk") { Lang::Cs } else { Lang::En }
        };
        let catalog = RwSignal::new(Catalog::new(files::stored("tile-art-sets").unwrap_or_default()));
        let doc = RwSignal::new(Doc::default());
        let app = Self {
            catalog,
            doc,
            layer: RwSignal::new(None),
            own: RwSignal::new(files::stored("tile-art-presets").unwrap_or_default()),
            picture: RwSignal::new(0),
            picture_width: RwSignal::new(64),
            name: RwSignal::new(Name::Nothing),
            made: RwSignal::new(Arc::default()),
            shown: RwSignal::new(Arc::default()),
            pieces: RwSignal::new(0),
            list: Memo::new(move |_| Arc::new(catalog.with(|c| doc.with(|d| c.list(d))))),
            can_undo: RwSignal::new(false),
            can_redo: RwSignal::new(false),
            message: RwSignal::new(None),
            tool: RwSignal::new(Tool::Pencil),
            brush: RwSignal::new(1),
            mirror_x: RwSignal::new(false),
            mirror_y: RwSignal::new(false),
            ink: RwSignal::new(None),
            sel: RwSignal::new(None),
            hover: RwSignal::new(None),
            dragging: RwSignal::new(false),
            peek: RwSignal::new(false),
            under: RwSignal::new(0.0),
            lang: RwSignal::new(look.as_ref().map_or_else(guess, |l| l.lang)),
            ground: RwSignal::new(look.as_ref().map_or(Ground::Grass, |l| l.ground)),
            joints: RwSignal::new(look.as_ref().is_none_or(|l| l.joints)),
            map_look: RwSignal::new(look.as_ref().is_some_and(|l| l.map_look)),
        };
        app.watch();
        app
    }

    /// The text in the chosen language.
    pub fn t(self, [cs, en]: Two) -> &'static str {
        if self.lang.get() == Lang::Cs { cs } else { en }
    }

    pub fn say(self, text: Two) {
        let i = usize::from(self.lang.get_untracked() == Lang::En);
        self.tell(text[i].into());
    }

    pub fn tell(self, text: String) {
        self.message.set(Some(text.clone()));
        let hide = move || {
            if self.message.with_untracked(|m| m.as_ref() == Some(&text)) {
                self.message.set(None);
            }
        };
        set_timeout(hide, std::time::Duration::from_secs(7));
    }

    fn watch(self) {
        // the picture or its settings: convert again
        let wanted = Memo::new(move |_| {
            self.doc.with(|d| if d.blank { None } else { Some(compose(&d.params, d, &self.list.get())) })
        });
        let empty = Memo::new(move |_| {
            self.doc.with(|d| {
                d.blank.then(|| {
                    (d.params.size.width as usize, d.params.size.height.unwrap_or(d.params.size.width) as usize)
                })
            })
        });
        Effect::new(move |_| {
            self.picture.track();
            if let Some((w, h)) = empty.get() {
                let info = Info { width: w, height: h, ..Info::default() };
                let grid = Grid { w, h, cells: vec![0; w * h] };
                self.made.set(Arc::new(Made { grid, info, area: (0, 0, 0, 0) }));
                self.settle();
            } else {
                wanted.track();
                self.convert(wanted);
            }
        });

        // the drawing over the result
        Effect::new(move |_| {
            let made = self.made.get();
            let list = self.list.get();
            let shown = self.layer.with(|layer| match layer {
                None => made.grid.clone(),
                Some(l) => l.over(&made.grid, &self.doc.with(|d| self.shown_as(l, d, &list))),
            });
            let before = self.shown.with_untracked(|s| (s.w, s.h));
            let resized = before != (shown.w, shown.h);
            self.shown.set(Arc::new(shown));
            if resized {
                self.sel.set(None);
            }
            canvas::fit_if_fitted(self);
        });

        Effect::new(move |_| {
            let look = Look {
                lang: self.lang.get(),
                ground: self.ground.get(),
                joints: self.joints.get(),
                map_look: self.map_look.get(),
            };
            files::store("tile-art-look", &look);
        });
        Effect::new(move |_| self.own.with(|o| files::store("tile-art-presets", o)));
        Effect::new(move |_| self.catalog.with(|c| files::store("tile-art-sets", &c.own)));
    }

    /// Tiles of the drawing by their numbers in the current list. One that is missing there or
    /// forbidden shows as the closest allowed one.
    fn shown_as(self, layer: &Layer, d: &Doc, list: &[Tile]) -> Vec<u8> {
        let allowed = |t: &&(usize, &Tile)| !d.multi || !d.off.contains(&t.1.name);
        let tiles: Vec<(usize, &Tile)> = list.iter().enumerate().collect();
        let number = |name: &String| {
            let same = tiles.iter().filter(allowed).find(|t| t.1.name == *name);
            let look = self.catalog.with_untracked(|c| c.looks(name));
            let near = || tiles.iter().filter(allowed).min_by_key(|t| distance(t.1.looks(), look));
            same.or_else(near).map_or(0, |t| t.0 as u8 + 1)
        };
        std::iter::once(0).chain(layer.names.iter().map(number)).collect()
    }

    /// Converts with the newest settings; those that come meanwhile are taken together.
    fn convert(self, wanted: Memo<Option<Params>>) {
        if self.picture.get_untracked() == 0 {
            return;
        }
        if BUSY.get() {
            AGAIN.set(true);
            return;
        }
        BUSY.set(true);
        spawn_local(async move {
            loop {
                AGAIN.set(false);
                let Some(params) = wanted.get_untracked() else { break };
                let reply = ask(&Ask::Render(params), &[]).await;
                if self.doc.with_untracked(|d| d.blank) {
                    break;
                }
                match reply {
                    Ok(r) => {
                        if let Answer::Rendered { info, area, picture } = r.answer {
                            if let Some((w, h)) = picture {
                                canvas::set_original(w, h, &r.picture);
                            }
                            let grid = Grid { w: info.width, h: info.height, cells: r.bytes };
                            self.made.set(Arc::new(Made { grid, info, area }));
                        }
                    }
                    Err(e) => {
                        let start: Two = ["Tohle nastavení nejde použít: ", "These settings do not work: "];
                        self.tell(format!("{}{e}", untrack(|| self.t(start))));
                    }
                }
                if !AGAIN.get() {
                    break;
                }
            }
            BUSY.set(false);
            self.settle();
        });
    }

    /// Numbers that are too slow for every move of the mouse.
    pub fn settle(self) {
        request_animation_frame(move || {
            let drawn = self.layer.with_untracked(|l| l.as_ref().is_some_and(|l| !l.is_empty()));
            self.pieces.set(if drawn {
                self.shown.with_untracked(|g| pieces(g))
            } else {
                self.made.with_untracked(|m| m.info.pieces)
            });
        });
    }

    // ---- changes that can be undone

    fn snap(self) -> Snap {
        Snap { doc: self.doc.get_untracked(), layer: self.layer.get_untracked() }
    }

    /// Ends a change: it becomes one step back.
    pub fn commit(self) {
        let now = self.snap();
        HISTORY.with_borrow_mut(|h| {
            if h.last.as_ref() == Some(&now) {
                return;
            }
            if let Some(last) = h.last.replace(now) {
                h.past.push(last);
                h.future.clear();
            }
            let cells = |s: &Snap| s.layer.as_ref().map_or(0, |l| l.cells.len());
            while h.past.len() > STEPS || h.past.iter().map(cells).sum::<usize>() > STEP_CELLS {
                h.past.remove(0);
            }
        });
        self.after_step();
    }

    /// Changes the settings as one step.
    pub fn act(self, change: impl FnOnce(&mut Doc)) {
        self.doc.update(change);
        self.commit();
    }

    /// Starts again, for a newly opened picture.
    pub fn forget(self) {
        HISTORY.with_borrow_mut(|h| *h = History { last: Some(self.snap()), ..History::default() });
        self.after_step();
    }

    pub fn undo(self) {
        self.step(false);
    }

    pub fn redo(self) {
        self.step(true);
    }

    fn step(self, forward: bool) {
        if self.dragging.get_untracked() {
            return;
        }
        let snap = HISTORY.with_borrow_mut(|h| {
            let next = if forward { h.future.pop() } else { h.past.pop() }?;
            let last = h.last.replace(next.clone());
            if forward { &mut h.past } else { &mut h.future }.extend(last);
            Some(next)
        });
        if let Some(s) = snap {
            self.sel.set(None);
            self.layer.set(s.layer);
            self.doc.set(s.doc);
            self.after_step();
        }
    }

    fn after_step(self) {
        HISTORY.with_borrow(|h| {
            self.can_undo.set(!h.past.is_empty());
            self.can_redo.set(!h.future.is_empty());
        });
        self.settle();
        // save when nothing happens for a while
        let n = SAVING.get() + 1;
        SAVING.set(n);
        let save = move || {
            if SAVING.get() == n {
                files::keep_project(self);
            }
        };
        set_timeout(save, std::time::Duration::from_millis(700));
    }

    // ---- drawing

    /// The number of the tile that is used for drawing.
    pub fn pen_tile(self) -> u8 {
        self.list.with(|list| {
            let allowed = |t: &Tile| self.doc.with(|d| !d.multi || !d.off.contains(&t.name));
            let ink = self.ink.with(|i| list.iter().position(|t| Some(&t.name) == i.as_ref() && allowed(t)));
            ink.or_else(|| list.iter().position(allowed)).unwrap_or(0) as u8 + 1
        })
    }

    /// Prepares the drawing for changes: with the size and tiles of the shown grid.
    pub fn open_layer(self) {
        let (w, h) = self.shown.with_untracked(|s| (s.w, s.h));
        let names: Vec<String> = self.list.with_untracked(|l| l.iter().map(|t| t.name.clone()).collect());
        let ready = match self.layer.get_untracked() {
            Some(l) if (l.w, l.h) == (w, h) && l.names.starts_with(&names) => return,
            Some(l) => l.fit(w, h, &names),
            None => Layer::new(w, h, &names),
        };
        self.layer.set(Some(Arc::new(ready)));
    }

    /// Runs a drawing command. `commit` has to follow.
    pub fn draw(self, command: &Command) -> Option<Area> {
        self.open_layer();
        let shown = self.shown.get_untracked();
        let mut area = None;
        self.layer.update(|l| {
            if let Some(l) = l {
                area = Arc::make_mut(l).apply(&shown, command);
            }
        });
        area
    }

    /// A command for the selected area.
    pub fn on_selection(self, make: impl FnOnce(Area) -> Command) {
        if let Some(area) = self.sel.get_untracked() {
            if let Some(to) = self.draw(&make(area)) {
                self.sel.set(Some(to));
            }
            self.commit();
        }
    }

    pub fn has_drawing(self) -> bool {
        self.layer.with(|l| l.as_ref().is_some_and(|l| l.cells.iter().any(|c| *c != KEEP)))
    }

    pub fn discard(self) {
        self.sel.set(None);
        self.layer.set(None);
        self.commit();
    }

    // ---- presets and modes

    /// The settings that sliders return to on a double click.
    pub fn base_params(self) -> Params {
        let id = self.doc.with(|d| d.preset.clone());
        let own = self.own.with(|o| o.iter().find(|p| p.id() == id).map(|p| p.params.clone()));
        own.unwrap_or_else(|| preset(&id).params)
    }

    pub fn use_preset(self, id: &str, params: &Params) {
        let pixels = id.ends_with("pixel-art");
        let width = self.picture_width.get_untracked().min(1000);
        self.act(|d| {
            let old = std::mem::replace(&mut d.params, params.clone());
            d.params.geometry = old.geometry;
            if pixels {
                d.params.size.width = width;
            } else if d.sized {
                d.params.size.width = old.size.width;
            }
            d.preset = id.into();
        });
    }

    pub fn save_preset(self) {
        let mut params = self.doc.with_untracked(|d| d.params.clone());
        params.geometry = Geometry::default();
        let n = self.own.with_untracked(|o| o.iter().map(|p| p.n).max().unwrap_or(0)) + 1;
        let new = OwnPreset { n, params };
        let id = new.id();
        self.own.update(|o| o.insert(0, new));
        self.act(|d| d.preset = id);
    }

    /// One tile or several colors. Each mode remembers its settings; the picture itself stays the same.
    pub fn set_mode(self, multi: bool) {
        self.act(|d| {
            if d.multi == multi {
                return;
            }
            d.multi = multi;
            let first = preset(if multi { "color-ship" } else { "ship-detail" });
            let (mut params, id) = d.other.take().unwrap_or((first.params, first.id.into()));
            if d.blank {
                d.preset = id;
                return;
            }
            params.geometry = d.params.geometry.clone();
            params.background = d.params.background.clone();
            params.size = d.params.size.clone();
            let old = std::mem::replace(&mut d.params, params);
            d.other = Some((old, std::mem::replace(&mut d.preset, id)));
        });
    }

    /// Forbids or allows tiles; the last one has to stay.
    pub fn allow(self, names: Vec<String>, on: bool) {
        let mut off = self.doc.with_untracked(|d| d.off.clone());
        off.retain(|n| !names.contains(n));
        if !on {
            off.extend(names);
        }
        if self.list.with_untracked(|l| l.iter().all(|t| off.contains(&t.name))) {
            self.say(["Aspoň jedna dlaždice musí zůstat povolená.", "At least one tile has to stay allowed."]);
            return;
        }
        self.act(|d| d.off = off);
    }
}

/// Pieces that do not touch by an edge.
fn pieces(g: &Grid) -> usize {
    let shape = g.cells.iter().map(|c| u8::from(*c != 0)).collect();
    tile_art_core::mask::Mask { w: g.w, h: g.h, cells: shape }.piece_count()
}

/// 12 345 or 12,345.
pub fn number(n: usize, lang: Lang) -> String {
    let digits = n.to_string();
    let gap = if lang == Lang::Cs { '\u{a0}' } else { ',' };
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(gap);
        }
        out.push(c);
    }
    out
}

/// "3 kusy" or "3 pieces": forms for 1, 2 to 4 and more in Czech, for 1 and more in English.
pub fn plural(n: usize, lang: Lang, cs: [&str; 3], en: [&str; 2]) -> String {
    let word = match (lang, n) {
        (Lang::Cs, 1) => cs[0],
        (Lang::Cs, 2..=4) => cs[1],
        (Lang::Cs, _) => cs[2],
        (Lang::En, 1) => en[0],
        (Lang::En, _) => en[1],
    };
    format!("{} {word}", number(n, lang))
}
