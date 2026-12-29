//! Files, the clipboard and what stays saved in the browser. Nothing is sent anywhere.

use std::cell::RefCell;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use js_sys::{Array, Object, Promise, Reflect, Uint8Array};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tile_art_core::dump::Tile;
use tile_art_core::edit::{KEEP, Layer};
use tile_art_core::sets::Set as TileSet;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, future_to_promise};
use web_sys::{
    Blob, BlobPropertyBag, Cache, Clipboard, ClipboardItem, File, HtmlAnchorElement, HtmlDocument, HtmlTextAreaElement,
    Response, Url,
};

use crate::app::{App, Doc, Name, preset};
use crate::canvas;
use crate::tiles::compose;
use crate::worker::{Answer, Ask, ask};

const APP: &str = "factorio-tile-art";
/// Larger pictures would be slow to draw on.
const MOST_CELLS: usize = 4_000_000;

static EXAMPLE: &[u8] = include_bytes!("../../../examples/ship.png");

thread_local! {
    /// The opened picture file, for saving projects.
    static PICTURE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

// ---- small settings

pub fn stored<T: DeserializeOwned>(key: &str) -> Option<T> {
    let text = window().local_storage().ok()??.get_item(key).ok()??;
    serde_json::from_str(&text).ok()
}

pub fn store<T: Serialize>(key: &str, value: &T) {
    // a private window may have no storage, the page works without it
    if let (Ok(Some(s)), Ok(text)) = (window().local_storage(), serde_json::to_string(value)) {
        let _ = s.set_item(key, &text);
    }
}

// ---- projects

#[derive(Serialize, Deserialize)]
struct Project {
    app: String,
    version: u32,
    name: Option<String>,
    doc: Doc,
    layer: Option<Arc<Layer>>,
    /// Tiles that do not come with the page.
    sets: Vec<TileSet>,
    /// The picture file in base64. The copy in the browser has it apart.
    picture: Option<String>,
}

fn project(app: App, picture: bool) -> String {
    let doc = app.doc.get_untracked();
    let sets = app.catalog.with_untracked(|c| c.own.iter().filter(|s| s.id == doc.set).cloned().collect());
    let name = match app.name.get_untracked() {
        Name::File(n) => Some(n),
        _ => None,
    };
    let picture = (picture && !doc.blank).then(|| PICTURE.with_borrow(|p| STANDARD.encode(p)));
    let layer = app.layer.get_untracked();
    let project = Project { app: APP.into(), version: 1, name, doc, layer, sets, picture };
    serde_json::to_string(&project).unwrap_or_default()
}

async fn open_project(app: App, text: &str, saved_picture: Option<Vec<u8>>) -> Result<(), String> {
    let p: Project = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if p.app != APP || p.version > 1 {
        return Err("another version".into());
    }
    if let Some(l) = &p.layer {
        l.check().map_err(|e| e.to_string())?;
    }
    if p.sets.iter().any(|s| s.tiles.is_empty()) {
        return Err("a set without tiles".into());
    }
    let mut catalog = app.catalog.get_untracked();
    p.sets.into_iter().for_each(|s| catalog.add(s));
    compose(&p.doc.params, &p.doc, &catalog.list(&p.doc)).check().map_err(|e| e.to_string())?;
    if !p.doc.blank {
        let picture = match p.picture {
            Some(text) => STANDARD.decode(text).map_err(|e| e.to_string())?,
            None => saved_picture.ok_or("the picture is missing")?,
        };
        open_bytes(app, picture).await?;
    }
    app.catalog.set(catalog);
    app.sel.set(None);
    app.name.set(p.name.map_or(Name::Nothing, Name::File));
    app.layer.set(p.layer);
    app.doc.set(p.doc);
    started(app);
    Ok(())
}

/// After another picture is opened: nothing to undo, the whole picture in the window.
fn started(app: App) {
    canvas::refit();
    app.picture.update(|n| *n += 1);
    app.forget();
    keep_picture(app);
}

// ---- the copy in the browser, so that closing the page loses nothing

async fn cache() -> Option<Cache> {
    // missing on pages without https
    if !Reflect::has(&window(), &"caches".into()).unwrap_or(false) {
        return None;
    }
    let cache = JsFuture::from(window().caches().ok()?.open(APP)).await.ok()?;
    Some(cache.unchecked_into())
}

async fn put(name: &str, bytes: &[u8]) {
    if let (Some(cache), Ok(blob)) = (cache().await, blob(bytes, "application/octet-stream"))
        && let Ok(response) = Response::new_with_opt_blob(Some(&blob))
    {
        let _ = JsFuture::from(cache.put_with_str(name, &response)).await;
    }
}

async fn get(name: &str) -> Option<Vec<u8>> {
    let found = JsFuture::from(cache().await?.match_with_str(name)).await.ok()?;
    let buffer = found.dyn_into::<Response>().ok()?.array_buffer().ok()?;
    Some(Uint8Array::new(&JsFuture::from(buffer).await.ok()?).to_vec())
}

pub fn keep_project(app: App) {
    if app.name.get_untracked() == Name::Example && !app.can_undo.get_untracked() {
        return;
    }
    let text = project(app, false);
    spawn_local(async move { put("saved-project", text.as_bytes()).await });
}

fn keep_picture(app: App) {
    if !app.doc.with_untracked(|d| d.blank) {
        let bytes = PICTURE.with_borrow(Clone::clone);
        spawn_local(async move { put("saved-picture", &bytes).await });
    }
}

/// Continues where the user stopped, or shows the example.
pub fn begin(app: App) {
    spawn_local(async move {
        if let Some(text) = get("saved-project").await {
            let picture = get("saved-picture").await;
            if open_project(app, &String::from_utf8_lossy(&text), picture).await.is_ok() {
                return;
            }
        }
        if let Err(e) = open_bytes(app, EXAMPLE.to_vec()).await {
            app.tell(e);
            return;
        }
        app.name.set(Name::Example);
        started(app);
    });
}

// ---- opening

async fn open_bytes(app: App, bytes: Vec<u8>) -> Result<(), String> {
    let reply = ask(&Ask::Open, &bytes).await?;
    if let Answer::Opened(w, _) = reply.answer {
        app.picture_width.set(w);
    }
    PICTURE.with_borrow_mut(|p| *p = bytes);
    Ok(())
}

pub fn open(app: App, file: File, pasted: bool) {
    spawn_local(async move {
        let Ok(buffer) = JsFuture::from(file.array_buffer()).await else {
            app.say(["Soubor nejde přečíst.", "The file cannot be read."]);
            return;
        };
        let bytes = Uint8Array::new(&buffer).to_vec();
        let start = &bytes[..bytes.len().min(300)];
        if start.trim_ascii_start().starts_with(b"{") {
            if start.windows(APP.len()).any(|w| w == APP.as_bytes()) {
                if open_project(app, &String::from_utf8_lossy(&bytes), None).await.is_err() {
                    app.say(["Tenhle projekt nejde otevřít.", "This project cannot be opened."]);
                }
            } else {
                open_dump(app, &bytes).await;
            }
            return;
        }
        if start.starts_with(b"0e") {
            open_blueprint(app, String::from_utf8_lossy(&bytes).into_owned()).await;
            return;
        }
        if open_bytes(app, bytes).await.is_err() {
            app.say([
                "Tenhle soubor neumím otevřít. Zkus PNG, JPG, WebP, GIF nebo BMP.",
                "This file cannot be opened. Try PNG, JPG, WebP, GIF or BMP.",
            ]);
            return;
        }
        let first = {
            let id = app.doc.with_untracked(|d| d.preset.clone());
            let own = app.own.with_untracked(|o| o.iter().find(|p| p.id() == id).map(|p| p.params.clone()));
            own.unwrap_or_else(|| preset(&id).params)
        };
        app.sel.set(None);
        app.layer.set(None);
        app.name.set(if pasted { Name::Pasted } else { Name::File(file.name()) });
        app.doc.update(|d| {
            d.blank = false;
            d.params = first;
            d.sized = false;
            d.pins.clear();
            d.other = None;
        });
        started(app);
    });
}

pub fn blank(app: App) {
    app.sel.set(None);
    app.layer.set(None);
    app.name.set(Name::Nothing);
    app.doc.update(|d| {
        d.blank = true;
        d.params.size.width = 100;
        d.params.size.height = Some(60);
    });
    started(app);
}

pub fn paste_blueprint(app: App, text: String) {
    spawn_local(open_blueprint(app, text));
}

async fn open_blueprint(app: App, text: String) {
    let failed = || app.say(["Tohle není plán s dlaždicemi.", "This is not a blueprint with tiles."]);
    let Ok(reply) = ask(&Ask::Decode(text), &[]).await else { return failed() };
    let Answer::Decoded { w, h, names, buildings } = reply.answer else { return failed() };
    if w * h > MOST_CELLS {
        app.say([
            "Plán je moc velký, vejdou se 4 miliony políček.",
            "The blueprint is too large, 4 million places fit.",
        ]);
        return;
    }
    let mut catalog = app.catalog.get_untracked();
    let (set, tint) = catalog.set_with(&app.doc.with_untracked(|d| d.set.clone()), &names);
    app.catalog.set(catalog);
    // empty places stay free, "restore" clears what is drawn over them later
    let cells = reply.bytes.iter().map(|c| if *c == 0 { KEEP } else { *c }).collect();
    app.sel.set(None);
    app.name.set(Name::Nothing);
    app.doc.update(|d| {
        d.blank = true;
        d.params.size.width = w as u32;
        d.params.size.height = Some(h as u32);
        d.multi = names.len() > 1;
        d.set = set;
        d.tint |= tint;
        d.off.retain(|n| !names.contains(n));
        d.tile.clone_from(&names[0]);
    });
    let first = preset(if names.len() > 1 { "color-ship" } else { "ship-detail" });
    app.doc.update(|d| {
        d.params.colors = first.params.colors;
        d.preset = first.id.into();
        d.other = None;
    });
    app.layer.set(Some(Arc::new(Layer { w, h, names, cells })));
    started(app);
    if buildings > 0 {
        app.say([
            "Načetl jsem jen dlaždice, budovy z plánu tu nejsou.",
            "Only the tiles were loaded, the buildings of the blueprint are not here.",
        ]);
    }
}

async fn open_dump(app: App, bytes: &[u8]) {
    let tiles: Vec<Tile> = match ask(&Ask::Dump, bytes).await.map(|r| r.answer) {
        Ok(Answer::Tiles(t)) if !t.is_empty() => t,
        _ => {
            app.say([
                "V tomhle souboru dlaždice nejsou. Hledám data-raw-dump.json.",
                "There are no tiles in this file. It should be data-raw-dump.json.",
            ]);
            return;
        }
    };
    let known = |name: &str| {
        app.catalog
            .with_untracked(|c| c.sets.iter().flat_map(|s| &s.tiles).find(|t| t.name == name).and_then(|t| t.look))
    };
    let first = tiles.iter().find(|t| t.name == "concrete").unwrap_or(&tiles[0]).name.clone();
    let tiles = tiles.into_iter().map(|t| Tile { look: known(&t.name), ..t }).collect();
    let set = TileSet {
        id: "game".into(),
        name_en: "My game".into(),
        name_cs: "Moje hra".into(),
        first: first.clone(),
        tiles,
    };
    app.catalog.update(|c| c.add(set));
    app.act(|d| {
        d.set = "game".into();
        d.tile = first;
        d.tint = false;
    });
    app.say(["Dlaždice z tvojí hry jsou načtené.", "The tiles of your game are loaded."]);
}

// ---- results

fn blob(bytes: &[u8], kind: &str) -> Result<Blob, JsValue> {
    let options = BlobPropertyBag::new();
    options.set_type(kind);
    Blob::new_with_u8_array_sequence_and_options(&Array::of1(&Uint8Array::from(bytes)), &options)
}

fn download(name: &str, bytes: &[u8], kind: &str) -> Result<(), JsValue> {
    let url = Url::create_object_url_with_blob(&blob(bytes, kind)?)?;
    let link: HtmlAnchorElement = document().create_element("a")?.unchecked_into();
    link.set_href(&url);
    link.set_download(name);
    link.click();
    // the browser needs the address for a moment
    set_timeout(move || drop(Url::revoke_object_url(&url)), std::time::Duration::from_secs(20));
    Ok(())
}

/// The name of the picture without the ending.
fn stem(app: App) -> String {
    match app.name.get_untracked() {
        Name::File(n) => n.rsplit_once('.').map_or(n.clone(), |(s, _)| s.into()),
        _ => "tile-art".into(),
    }
}

pub fn save_project(app: App) {
    let _ = download(&format!("{}.tileart.json", stem(app)), project(app, true).as_bytes(), "application/json");
}

/// Makes the blueprint string. Runs apart from the page, so it can take a while for large pictures.
async fn blueprint(app: App) -> Result<String, String> {
    let grid = app.shown.get_untracked();
    let tiles = app.list.get_untracked().to_vec();
    let part = app.doc.with_untracked(|d| d.part);
    let question = Ask::Encode { w: grid.w, h: grid.h, tiles, part };
    match ask(&question, &grid.cells).await?.answer {
        Answer::Text(t) => Ok(t),
        _ => Err("no blueprint".into()),
    }
}

fn nothing_to_copy(app: App) -> bool {
    let empty = app.shown.with_untracked(|g| g.total() == 0);
    if empty {
        app.say(["Na plátně nejsou žádné dlaždice.", "The canvas has no tiles."]);
    }
    empty
}

pub fn save_blueprint(app: App) {
    if nothing_to_copy(app) {
        return;
    }
    spawn_local(async move {
        match blueprint(app).await {
            Ok(text) => drop(download(&format!("{}.txt", stem(app)), text.as_bytes(), "text/plain")),
            Err(e) => app.tell(e),
        }
    });
}

#[derive(Clone, Copy, PartialEq)]
pub enum Copying {
    Idle,
    Started,
    /// Large pictures take seconds.
    Slow,
    Done,
}

/// Missing on pages without https.
fn clipboard() -> Option<Clipboard> {
    let c = Reflect::get(&window().navigator(), &"clipboard".into()).ok()?;
    (!c.is_undefined()).then(|| c.unchecked_into())
}

/// Older ways, for browsers and frames that refuse the first one.
async fn copy_simply(text: Promise) -> bool {
    let Some(text) = JsFuture::from(text).await.ok().and_then(|t| t.as_string()) else { return false };
    if let Some(c) = clipboard()
        && JsFuture::from(c.write_text(&text)).await.is_ok()
    {
        return true;
    }
    let area: HtmlTextAreaElement =
        document().create_element("textarea").expect("the page can make elements").unchecked_into();
    area.set_value(&text);
    let _ = document().body().map(|b| b.append_child(&area));
    area.select();
    let done = document().unchecked_into::<HtmlDocument>().exec_command("copy").unwrap_or(false);
    area.remove();
    done
}

/// Copies the blueprint. The clipboard gets a promise, because Safari allows copying only right in the click.
pub fn copy(app: App, state: RwSignal<Copying>) {
    if nothing_to_copy(app) {
        return;
    }
    let text = future_to_promise(async move { Ok(blueprint(app).await?.into()) });
    let copied = clipboard().and_then(|clipboard| {
        let text = text.clone();
        let blob = future_to_promise(async move {
            let text = JsFuture::from(text).await?.as_string().unwrap_or_default();
            Ok(blob(text.as_bytes(), "text/plain")?.into())
        });
        let record = Object::new();
        Reflect::set(&record, &"text/plain".into(), &blob).ok()?;
        let item = ClipboardItem::new_with_record_from_str_to_blob_promise(&record).ok()?;
        Some(clipboard.write(&Array::of1(&item)))
    });
    state.set(Copying::Started);
    let slow = move || {
        state.update(|s| {
            if *s == Copying::Started {
                *s = Copying::Slow
            }
        })
    };
    set_timeout(slow, std::time::Duration::from_millis(250));
    spawn_local(async move {
        let ok = match copied {
            Some(p) => JsFuture::from(p).await.is_ok(),
            None => false,
        };
        let ok = ok || copy_simply(text).await;
        if ok {
            state.set(Copying::Done);
            set_timeout(move || state.set(Copying::Idle), std::time::Duration::from_millis(1600));
        } else {
            state.set(Copying::Idle);
            app.say([
                "Prohlížeč kopírování nepovolil. Zkus to znovu, nebo plán ulož do souboru (vpravo v části Soubor).",
                "The browser did not allow copying. Try again, or save the blueprint to a file (File, in the settings on the right).",
            ]);
        }
    });
}
