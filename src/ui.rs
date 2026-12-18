use crate::{Host, page::*, practice::*};
mod feedback;
mod language;
mod layout;
mod status;
#[cfg(test)]
mod tests;
pub(crate) use language::Language;
mod picker;
mod swipe;
use swipe::Swipe;
#[cfg(not(target_arch = "wasm32"))]
mod updates;
use anyhow::{Context, Result};
use book::{Chapter, Location, Page, Section, Surah, Verse};
pub use layout::view;
use layout::*;
use picker::{Tab, picker};
use rune::{
    App, AppSpec, Color, Cx, El, Key, KeyEvent, Phase, ScrollSpec, SurfaceFit, TextEdit, TextStyle,
    Tx, col, el, row, text,
};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Screen {
    Reader,
    Picker,
    #[cfg(not(target_arch = "wasm32"))]
    Settings,
    #[cfg(target_arch = "wasm32")]
    Loading(Page, Option<Verse>),
}

pub struct Reader {
    host: Box<dyn Host>,
    pub(crate) language: Option<Language>,
    chapters: Vec<Chapter>,
    sections: Vec<Section>,
    tab: Tab,
    page: Sheet,
    swipe: Swipe,
    screen: Screen,
    query: TextEdit,
    take: Take,
    progress: Progress,
    display: Display,
    #[cfg(target_arch = "wasm32")]
    pub(crate) update_ready: bool,
    #[cfg(not(target_arch = "wasm32"))]
    updates: updates::Updates,
}

impl Reader {
    #[cfg(test)]
    fn new(host: Box<dyn Host>, page: Page, verse: Verse) -> Result<Self> {
        let app = App::new(AppSpec::without_init("Hifz", (390., 844.), view));
        Self::load(host, page, verse, &app, None)
    }

    fn load(
        host: Box<dyn Host>,
        page: Page,
        verse: Verse,
        _app: &App<Self>,
        language: Option<Language>,
    ) -> Result<Self> {
        let chapters = serde_json::from_slice(&host.read("chapters.json")?)?;
        let page = Sheet::load(host.as_ref(), page, Some(verse), Display::Read)?;
        Ok(Self {
            chapters,
            language,
            page,
            swipe: Swipe::Idle,
            screen: Screen::Picker,
            tab: Tab::Surahs,
            sections: serde_json::from_slice(&host.read("sections.json")?)?,
            host,
            query: TextEdit::new(""),
            take: Take::Ready,
            progress: Progress::default(),
            display: Display::Read,
            #[cfg(target_arch = "wasm32")]
            update_ready: false,
            #[cfg(not(target_arch = "wasm32"))]
            updates: updates::Updates::new(_app.handle()),
        })
    }
    fn chapter(&self, s: Surah) -> Option<&Chapter> {
        self.chapters.iter().find(|c| c.number == s)
    }
    fn show_picker(&mut self) {
        self.swipe = Swipe::Idle;
        self.screen = Screen::Picker;
    }
    fn resume(&mut self) {
        // Clearing just the text preserves focus and reopens the keyboard on Back.
        self.query = TextEdit::new("");
        self.screen = Screen::Reader;
    }
    fn open(&mut self, page: Page, verse: Option<Verse>) {
        if self.take.active() || !(1..=604).contains(&page.0) {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        if !crate::web::ready(page.0) {
            self.swipe = Swipe::Idle;
            self.screen = Screen::Loading(page, verse);
            crate::web::fetch_page(page.0);
            return;
        }
        self.resume();
        match self.replace_sheet(page, verse) {
            Ok(()) => {
                self.progress = Progress::default();
                self.take = Take::Ready;
                self.save();
            }
            Err(_) => self.take = Take::Failed,
        }
    }
    fn save(&mut self) {
        let selection = &self.page.selection;
        let verse = Verse {
            surah: selection.surah,
            ayah: selection.first,
        };
        if self.host.save(self.page.number, verse).is_err() {
            self.take = Take::Failed;
        }
    }
    fn redraw(&mut self) {
        if self.page.paint(&self.progress, self.display).is_err() {
            self.take = Take::Failed;
        }
    }
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn loaded(&mut self, success: bool) {
        if let Screen::Loading(page, verse) = self.screen {
            if success {
                self.open(page, verse);
            } else {
                self.show_picker();
            }
        }
    }
    fn toggle(&mut self) {
        self.display = match self.display {
            Display::Read => Display::Recall,
            Display::Recall => Display::Read,
        };
        self.redraw();
    }
    fn reveal(&mut self, hint: Hint) {
        if self.progress.reveal(&self.page.selection, hint) {
            self.display = Display::Recall;
            self.redraw();
        }
    }
    fn turn(&mut self, page: Page) {
        if (1..=604).contains(&page.0) {
            self.finish(AfterStop::Turn(page));
        }
    }
    fn finish(&mut self, action: AfterStop) {
        match self.take {
            Take::Preparing | Take::Loading | Take::Listening(..) => {
                // The old session can still report buffered words until it finishes.
                self.take = match self.host.microphone().map(|mic| mic.stop()) {
                    Some(Ok(())) => Take::Finishing(action),
                    Some(Err(_)) | None => {
                        self.swipe = Swipe::Idle;
                        Take::Failed
                    }
                };
            }
            Take::Finishing(_) => {}
            Take::Ready | Take::Denied | Take::Failed | Take::Review => self.after_stop(action),
        }
    }
    fn after_stop(&mut self, action: AfterStop) {
        match action {
            // Ending a take settles the last word and reveals the review marks.
            AfterStop::Review => self.redraw(),
            AfterStop::Turn(page) => self.open(page, None),
            AfterStop::Restart(at) => {
                self.page.select(at);
                self.take = Take::Ready;
                self.display = Display::Recall;
                self.progress = Progress::default();
                self.redraw();
                self.save();
            }
        }
    }
    fn recite(&mut self) {
        let Some(mic) = self.host.microphone() else {
            self.display = Display::Recall;
            self.progress = Progress::default();
            self.redraw();
            return;
        };
        match self.take {
            Take::Preparing | Take::Loading | Take::Listening(..) => self.finish(AfterStop::Review),
            Take::Finishing(_) => {}
            Take::Ready | Take::Denied | Take::Failed | Take::Review => {
                self.display = Display::Recall;
                self.progress = Progress::default();
                self.take = if mic.begin(&self.page.selection).is_ok() {
                    Take::Preparing
                } else {
                    Take::Failed
                };
                self.redraw();
            }
        }
    }
    pub fn deliver(&mut self, event: Event) {
        // Meter readings arrive throughout a take, including during silence.
        // Only recognition events and the end of a take change the painted words.
        let previous = matches!(
            event,
            Event::Position { .. } | Event::Checker(_) | Event::Finished
        )
        .then(|| self.progress.clone());
        let take = self.take;
        self.take = self.progress.receive(
            self.take,
            &self.page.selection,
            event,
            rune_time::Instant::now(),
        );
        if let Take::Finishing(action) = take
            && !self.take.active()
        {
            self.after_stop(action);
        } else if previous.is_some_and(|before| self.progress != before) {
            self.redraw();
        }
    }
}

fn shortcut(s: &mut Reader, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match (s.screen, &ev.key) {
        #[cfg(not(target_arch = "wasm32"))]
        (Screen::Settings, Key::Escape) => s.show_picker(),
        (Screen::Reader, Key::Escape) if s.take.active() => s.finish(AfterStop::Review),
        (Screen::Reader, Key::Escape) => s.show_picker(),
        (Screen::Picker, Key::Escape) if !s.query.text.is_empty() => {
            tx.blur();
            s.query.clear();
        }
        // Android sends Escape for system Back. Let it exit only from the root.
        (Screen::Picker, Key::Escape) if !cfg!(target_os = "android") => {
            tx.blur();
            s.resume();
        }
        (Screen::Reader | Screen::Picker, Key::Command('f')) if !s.take.active() => {
            s.show_picker();
            tx.focus("query", true);
        }
        (Screen::Reader, Key::Left | Key::PageDown) => s.turn(Page(s.page.number.0 + 1)),
        (Screen::Reader, Key::Right | Key::PageUp) => s.turn(Page(s.page.number.0 - 1)),
        (Screen::Reader, Key::Text(key)) if !tx.key_repeat() => match key.as_str() {
            "w" => s.reveal(Hint::Word),
            "l" => s.reveal(Hint::Line),
            "a" => s.reveal(Hint::Ayah),
            "h" => s.toggle(),
            " " => s.recite(),
            _ => return false,
        },
        _ => return false,
    }
    true
}

pub fn app(host: Box<dyn Host>, page: Page, verse: Verse) -> Result<App<Reader>> {
    // Swift's static linker can discard Rune's pre-main registration constructor.
    // Register the platform and paint hooks before creating the first window.
    #[cfg(target_vendor = "apple")]
    rune::ensure_el_hooks();
    let mut spec = AppSpec::without_init("Hifz · حفظ", (560., 780.), view);
    spec.on_key = Some(shortcut);
    let app = App::new(spec);
    #[cfg(not(target_arch = "wasm32"))]
    let language = Language::saved();
    #[cfg(target_arch = "wasm32")]
    let language = Language::parse(&crate::web::language());
    let state = Reader::load(host, page, verse, &app, language).context("opening the Mushaf")?;
    let app = app.with_state(state);
    #[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "windows"))]
    let app = app.on_focus(|s, focused, _| {
        // The Apple microphone permission dialog can take focus during startup.
        let recording = matches!(s.take, Take::Listening(..))
            || (cfg!(any(target_os = "windows", target_os = "linux"))
                && matches!(s.take, Take::Preparing | Take::Loading));
        if !focused && recording {
            s.recite();
        }
    });
    Ok(app)
}
