//! The web page of factorio-tile-art. Pictures never leave the browser.

mod app;
mod canvas;
mod files;
mod panel;
mod tiles;
mod ui;
mod worker;

fn main() {
    console_error_panic_hook::set_once();
    if web_sys::window().is_some() {
        ui::start();
    } else {
        worker::run();
    }
}
