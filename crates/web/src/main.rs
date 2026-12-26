//! Both pages in one WebAssembly module: the app (index.html) and the OBS overlays (overlay.html).
mod api;
mod app;
mod chat;
mod overlay;
mod pages;
mod sound;
mod ui;

use leptos::{prelude::*, wasm_bindgen::JsCast};

fn main() {
    let root = |id: &str| document().get_element_by_id(id).map(|e| e.unchecked_into::<web_sys::HtmlElement>());
    if let Some(el) = root("overlay") {
        mount_to(el, overlay::overlay).forget();
    } else if let Some(el) = root("root") {
        mount_to(el, app::app).forget();
    }
}
