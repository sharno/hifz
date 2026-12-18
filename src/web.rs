use crate::{Host, Microphone, Page, Selection, Surah, Verse, practice::Event, ui};
use anyhow::{Context, Result};
use rune::AppHandle;
use std::cell::OnceCell;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_namespace = hifz)]
extern "C" {
    fn asset(path: &str) -> Option<Vec<u8>>;
    pub fn ready(page: u16) -> bool;
    pub fn fetch_page(page: u16);
    pub fn open_settings();
    pub fn language() -> String;
    fn bookmark(page: u16, surah: u8, ayah: u16);
    fn begin(surah: u8, first: u16, last: u16);
    fn stop();
}

struct Browser;

impl Host for Browser {
    fn read(&self, path: &str) -> Result<Vec<u8>> {
        asset(path).with_context(|| format!("Missing {path}"))
    }
    fn save(&self, page: Page, verse: Verse) -> Result<()> {
        bookmark(page.0, verse.surah.0, verse.ayah);
        Ok(())
    }
    fn microphone(&self) -> Option<&dyn Microphone> {
        Some(self)
    }
}

impl Microphone for Browser {
    fn begin(&self, selection: &Selection) -> Result<()> {
        begin(selection.surah.0, selection.first, selection.last);
        Ok(())
    }
    fn stop(&self) -> Result<()> {
        stop();
        Ok(())
    }
}

// Only the browser main thread owns the Rune app and receives SDK callbacks.
thread_local! { static APP: OnceCell<AppHandle<ui::Reader>> = const {OnceCell::new()}; }

#[wasm_bindgen]
pub fn start(page: u16, surah: u8, ayah: u16) -> Result<(), JsError> {
    let app = ui::app(
        Box::new(Browser),
        Page(page),
        Verse {
            surah: Surah(surah),
            ayah,
        },
    )
    .map_err(|e| JsError::new(&format!("{e:#}")))?;
    APP.with(|slot| slot.set(app.handle()))
        .map_err(|_| JsError::new("Already running"))?;
    app.run();
    Ok(())
}

#[wasm_bindgen]
pub fn set_language(code: &str) {
    if let Some(language) = ui::Language::parse(code) {
        APP.with(|slot| {
            if let Some(app) = slot.get() {
                app.update(move |s, _| s.language = Some(language))
            }
        });
    }
}

#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").into()
}

#[wasm_bindgen]
pub fn update_ready(ready: bool) {
    APP.with(|slot| {
        if let Some(app) = slot.get() {
            app.update(move |s, _| s.update_ready = ready)
        }
    });
}

#[wasm_bindgen]
pub fn loaded(success: bool) {
    APP.with(|slot| {
        if let Some(app) = slot.get() {
            app.update(move |s, _| s.loaded(success))
        }
    });
}

#[wasm_bindgen]
pub fn deliver(json: &str) -> Result<(), JsError> {
    let event: Event = serde_json::from_str(json)?;
    APP.with(|slot| {
        if let Some(app) = slot.get() {
            app.update(move |s, _| s.deliver(event))
        }
    });
    Ok(())
}
