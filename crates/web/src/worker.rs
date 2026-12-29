//! The conversion runs in a web worker, so the page never waits for it. Both sides are here: the same program
//! is loaded twice and the copy without a window is the worker.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use js_sys::{Array, Function, Promise, Uint8Array};
use serde::{Deserialize, Serialize};
use tile_art_core::dump::Tile;
use tile_art_core::params::Geometry;
use tile_art_core::raster::Area;
use tile_art_core::{BlueprintOptions, Engine, Grid, Info, Params, blueprint, dump};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{DedicatedWorkerGlobalScope, HtmlLinkElement, MessageEvent, Worker, WorkerOptions, WorkerType};

#[derive(Serialize, Deserialize)]
pub enum Ask {
    /// Bytes: a picture file.
    Open,
    Render(Params),
    /// The same with a small copy of the picture.
    Thumb(Params),
    /// Bytes: the cells.
    Encode {
        w: usize,
        h: usize,
        tiles: Vec<Tile>,
        part: Option<u32>,
    },
    Decode(String),
    /// Bytes: data-raw-dump.json.
    Dump,
}

#[derive(Serialize, Deserialize)]
pub enum Answer {
    /// Size of the picture in pixels.
    Opened(u32, u32),
    /// Bytes: the cells, then the cropped and turned picture with its size, when it changed.
    Rendered {
        info: Info,
        area: Area,
        picture: Option<(u32, u32)>,
    },
    Thumb(usize, usize),
    Text(String),
    Decoded {
        w: usize,
        h: usize,
        names: Vec<String>,
        buildings: usize,
    },
    Tiles(Vec<Tile>),
    Failed(String),
}

pub struct Reply {
    pub answer: Answer,
    pub bytes: Vec<u8>,
    pub picture: Vec<u8>,
}

// ---- the page

enum State {
    Starting,
    Ready,
    /// The browser did not start the worker, so the page converts itself.
    Here(Rc<RefCell<Work>>),
}

struct Client {
    worker: Worker,
    state: State,
    next: u32,
    waiting: HashMap<u32, Function>,
    /// Messages from the time before the worker started.
    early: Vec<Array>,
}

thread_local!(static CLIENT: RefCell<Option<Client>> = const { RefCell::new(None) });

fn send(c: &Client, message: &Array) {
    let bytes: Uint8Array = message.get(2).unchecked_into();
    let _ = c.worker.post_message_with_transfer(message, &Array::of1(&bytes.buffer()));
}

fn receive(reply: &Array) {
    let id = reply.get(0).as_f64().unwrap_or(0.0) as u32;
    let resolve = CLIENT.with_borrow_mut(|c| c.as_mut()?.waiting.remove(&id));
    if let Some(resolve) = resolve {
        let _ = resolve.call1(&JsValue::NULL, reply);
    }
}

/// The worker is running, or it never will.
fn started(ok: bool) {
    let early = CLIENT.with_borrow_mut(|c| {
        let c = c.as_mut()?;
        if !matches!(c.state, State::Starting) {
            return None;
        }
        c.state = if ok { State::Ready } else { State::Here(Rc::default()) };
        Some(std::mem::take(&mut c.early))
    });
    early.into_iter().flatten().for_each(|m| forward(&m));
}

fn forward(message: &Array) {
    let here = CLIENT.with_borrow_mut(|c| {
        let c = c.as_mut()?;
        match &c.state {
            State::Starting => c.early.push(message.clone()),
            State::Ready => send(c, message),
            State::Here(work) => return Some(work.clone()),
        }
        None
    });
    if let Some(work) = here {
        let reply = respond(&work, message);
        receive(&reply);
    }
}

/// Starts the worker from the files that Trunk lists in the head of the page.
pub fn start() -> Result<(), JsValue> {
    let document = web_sys::window().and_then(|w| w.document()).ok_or("no page")?;
    let link = |selector: &str| -> Result<String, JsValue> {
        let e = document.query_selector(selector)?.ok_or("the program is not listed in the page")?;
        Ok(e.unchecked_into::<HtmlLinkElement>().href())
    };
    let (js, wasm) = (link("link[rel=modulepreload]")?, link("link[rel=preload][as=fetch]")?);
    let code =
        format!("import init from {js:?}; init({{ module_or_path: {wasm:?} }}).catch(() => postMessage(false));");
    let kind = web_sys::BlobPropertyBag::new();
    kind.set_type("text/javascript");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&Array::of1(&code.into()), &kind)?;
    let options = WorkerOptions::new();
    options.set_type(WorkerType::Module);
    let worker = Worker::new_with_options(&web_sys::Url::create_object_url_with_blob(&blob)?, &options)?;
    let message = Closure::<dyn Fn(MessageEvent)>::new(|e: MessageEvent| match e.data().as_bool() {
        Some(ok) => started(ok),
        None => receive(&Array::from(&e.data())),
    });
    worker.set_onmessage(Some(message.as_ref().unchecked_ref()));
    message.forget();
    let failed = Closure::<dyn Fn()>::new(|| started(false));
    worker.set_onerror(Some(failed.as_ref().unchecked_ref()));
    failed.forget();
    let client = Client { worker, state: State::Starting, next: 0, waiting: HashMap::new(), early: vec![] };
    CLIENT.with_borrow_mut(|c| *c = Some(client));
    Ok(())
}

/// Asks the worker. Questions are answered one after another.
pub async fn ask(question: &Ask, bytes: &[u8]) -> Result<Reply, String> {
    let text = serde_json::to_string(question).map_err(|e| e.to_string())?;
    let promise = Promise::new(&mut |resolve, _| {
        let id = CLIENT.with_borrow_mut(|c| {
            let c = c.as_mut()?;
            c.next += 1;
            c.waiting.insert(c.next, resolve);
            Some(c.next)
        });
        forward(&Array::of3(&id.into(), &text.as_str().into(), &Uint8Array::from(bytes)));
    });
    let reply = Array::from(&JsFuture::from(promise).await.map_err(|_| "the worker stopped")?);
    let answer = serde_json::from_str(&reply.get(1).as_string().unwrap_or_default()).map_err(|e| e.to_string())?;
    if let Answer::Failed(e) = answer {
        return Err(e);
    }
    let bytes = |i: u32| reply.get(i).dyn_into::<Uint8Array>().map(|a| a.to_vec()).unwrap_or_default();
    Ok(Reply { answer, bytes: bytes(2), picture: bytes(3) })
}

// ---- the worker

#[derive(Default)]
struct Work {
    engine: Option<Engine>,
    small: Option<Engine>,
    /// The picture the page already has: its geometry and size.
    sent: Option<(Geometry, (u32, u32))>,
}

impl Work {
    fn answer(&mut self, question: Ask, bytes: Vec<u8>) -> Result<(Answer, Vec<u8>, Vec<u8>), String> {
        let text = |e: tile_art_core::Error| e.to_string();
        let plain = |a| Ok((a, vec![], vec![]));
        match question {
            Ask::Open => {
                let engine = Engine::new(&bytes).map_err(text)?;
                let (w, h) = engine.picture_size();
                self.small = Some(engine.small(360));
                self.engine = Some(engine);
                self.sent = None;
                plain(Answer::Opened(w, h))
            }
            Ask::Render(p) => {
                let engine = self.engine.as_mut().ok_or("there is no picture")?;
                let cells = engine.render(&p).map_err(text)?.cells.clone();
                let info = engine.info().clone();
                let (picture, area) = engine.original().ok_or("there is no picture")?;
                let now = (p.geometry, picture.dimensions());
                if self.sent.as_ref() == Some(&now) {
                    return Ok((Answer::Rendered { info, area, picture: None }, cells, vec![]));
                }
                let pixels = picture.as_raw().clone();
                let answer = Answer::Rendered { info, area, picture: Some(now.1) };
                self.sent = Some(now);
                Ok((answer, cells, pixels))
            }
            Ask::Thumb(p) => {
                let grid = self.small.as_mut().ok_or("there is no picture")?.render(&p).map_err(text)?.clone();
                Ok((Answer::Thumb(grid.w, grid.h), grid.cells, vec![]))
            }
            Ask::Encode { w, h, tiles, part } => {
                if bytes.len() != w * h {
                    return Err("wrong size".into());
                }
                let mut options = BlueprintOptions::default();
                options.part = part.unwrap_or(options.part);
                let grid = Grid { w, h, cells: bytes };
                plain(Answer::Text(blueprint::encode(&grid, &tiles, &options).map_err(text)?))
            }
            Ask::Decode(string) => {
                let d = blueprint::decode(&string).map_err(text)?;
                let answer = Answer::Decoded { w: d.grid.w, h: d.grid.h, names: d.names, buildings: d.buildings };
                Ok((answer, d.grid.cells, vec![]))
            }
            Ask::Dump => plain(Answer::Tiles(dump::tiles(&bytes).map_err(text)?)),
        }
    }
}

/// Answers a message: its number, the question and bytes.
fn respond(work: &RefCell<Work>, message: &Array) -> Array {
    let bytes = message.get(2).unchecked_into::<Uint8Array>().to_vec();
    let question = serde_json::from_str(&message.get(1).as_string().unwrap_or_default());
    let done = question.map_err(|e| e.to_string()).and_then(|q| work.borrow_mut().answer(q, bytes));
    let (answer, bytes, picture) = done.unwrap_or_else(|e| (Answer::Failed(e), vec![], vec![]));
    let text = serde_json::to_string(&answer).unwrap_or_default();
    Array::of4(&message.get(0), &text.into(), &Uint8Array::from(&bytes[..]), &Uint8Array::from(&picture[..]))
}

pub fn run() {
    let scope: DedicatedWorkerGlobalScope = js_sys::global().unchecked_into();
    let work = RefCell::new(Work::default());
    let port = scope.clone();
    let message = Closure::<dyn Fn(MessageEvent)>::new(move |e: MessageEvent| {
        let reply = respond(&work, &Array::from(&e.data()));
        let buffer = |i| reply.get(i).unchecked_into::<Uint8Array>().buffer();
        let _ = port.post_message_with_transfer(&reply, &Array::of2(&buffer(2), &buffer(3)));
    });
    scope.set_onmessage(Some(message.as_ref().unchecked_ref()));
    message.forget();
    let _ = scope.post_message(&true.into());
}
