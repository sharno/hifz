#![cfg(target_vendor = "apple")]

#[cfg(target_os = "macos")]
mod install;

use anyhow::{Context, Result};
use book::{Page, Surah, Verse};
use hifz::{
    Host, Microphone,
    practice::{Event, Selection},
    ui,
    update::Installer,
};
use std::{
    cell::OnceCell,
    ffi::{CStr, c_char},
    path::PathBuf,
};

#[repr(C)]
pub struct HifzHost {
    save: extern "C" fn(u16, u8, u16),
    begin: extern "C" fn(u8, u16, u16),
    stop: extern "C" fn(),
}

struct Apple {
    book: PathBuf,
    host: HifzHost,
    #[cfg(target_os = "macos")]
    bundle: Option<install::Bundle>,
}

impl Host for Apple {
    fn read(&self, path: &str) -> Result<Vec<u8>> {
        Ok(std::fs::read(self.book.join(path))?)
    }
    fn save(&self, page: Page, verse: Verse) -> Result<()> {
        (self.host.save)(page.0, verse.surah.0, verse.ayah);
        Ok(())
    }
    fn microphone(&self) -> Option<&dyn Microphone> {
        Some(self)
    }
    #[cfg(target_os = "macos")]
    fn installer(&self) -> Option<&dyn Installer> {
        self.bundle.as_ref().map(|b| b as &dyn Installer)
    }
    // iOS installs only through signing tools, so the IPA opens in a browser.
    #[cfg(not(target_os = "macos"))]
    fn installer(&self) -> Option<&dyn Installer> {
        None
    }
}

impl Microphone for Apple {
    fn begin(&self, selection: &Selection) -> Result<()> {
        (self.host.begin)(selection.surah.0, selection.first, selection.last);
        Ok(())
    }
    fn stop(&self) -> Result<()> {
        (self.host.stop)();
        Ok(())
    }
}

// Swift enters Rune once per process. Keep the event destination on that same
// main thread, so no raw reader pointer has to outlive the FFI call.
thread_local! {
    static DELIVER: OnceCell<Box<dyn Fn(Event)>> = const { OnceCell::new() };
}

fn run(host: HifzHost, page: u16, surah: u8, ayah: u16) -> Result<()> {
    let exe = std::env::current_exe()?;
    let bundle = exe.parent().context("Missing app bundle")?;
    #[cfg(target_os = "macos")]
    let bundle = bundle
        .parent()
        .context("Missing Contents")?
        .join("Resources");
    let apple = Apple {
        book: bundle.join("book"),
        host,
        #[cfg(target_os = "macos")]
        bundle: install::Bundle::detect(&exe),
    };
    let app = ui::app(
        Box::new(apple),
        Page(page),
        Verse {
            surah: Surah(surah),
            ayah,
        },
    )?;
    let handle = app.handle();
    DELIVER
        .with(|slot| {
            slot.set(Box::new(move |event| {
                handle.update(move |s, _| s.deliver(event))
            }))
        })
        .map_err(|_| anyhow::anyhow!("The reader is already running"))?;
    app.run();
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "C" fn hifz_run(host: HifzHost, page: u16, surah: u8, ayah: u16) -> bool {
    run(host, page, surah, ayah)
        .inspect_err(|e| eprintln!("Hifz: {e:#}"))
        .is_ok()
}

/// # Safety
/// Swift must supply a valid NUL-terminated event for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hifz_event(json: *const c_char) {
    // SAFETY: The Swift bridge passes the string with withCString.
    let bytes = unsafe { CStr::from_ptr(json) }.to_bytes();
    match serde_json::from_slice(bytes) {
        Ok(event) => DELIVER.with(|slot| {
            if let Some(deliver) = slot.get() {
                deliver(event)
            }
        }),
        Err(e) => eprintln!("Unexpected Tilawa event: {e}"),
    }
}
