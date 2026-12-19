use crate::{Host, page::*, practice::*};
mod feedback;
mod language;
mod layout;
mod status;
#[cfg(test)]
mod tests;
pub(crate) use language::Language;
mod picker;
mod prefs;
mod sheet;
use sheet::{line_size, page_ratio, sheet};
mod swipe;
use swipe::Swipe;
mod updates;
use anyhow::{Context, Result};
use book::{Chapter, Page, Section, Surah, Verse, glyphs::Glyphs};
pub use layout::view;
use layout::*;
use picker::{Tab, picker};
use rune::{
    App, AppSpec, Color, Cx, El, Key, KeyEvent, Phase, ScrollSpec, SurfaceFit, TextEdit, TextStyle,
    Tx, col, el, row, text,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Screen {
    Reader,
    Picker,
    Settings,
}

impl Screen {
    /// Where Back leads. Every screen names it, so a new one can't forget:
    /// only the root returns `None`, and Back there leaves the app.
    fn parent(self) -> Option<Screen> {
        match self {
            Screen::Picker => None,
            Screen::Reader | Screen::Settings => Some(Screen::Picker),
        }
    }
}

/// A page's practice, kept while the reader is on another page.
struct Kept {
    start: Verse,
    progress: Progress,
}

pub struct Reader {
    host: Box<dyn Host>,
    /// The shared part of the glyph archive, read once.
    glyphs: Glyphs,
    decor: Decor,
    pub(crate) language: Option<Language>,
    /// `None` follows the window: full pages on tablets, compact on phones.
    page_style: Option<PageStyle>,
    chapters: Vec<Chapter>,
    sections: Vec<Section>,
    tab: Tab,
    page: Sheet,
    swipe: Swipe,
    screen: Screen,
    query: TextEdit,
    take: Take,
    progress: Progress,
    /// The practice on pages other than the open one, since the app started.
    /// Turning back to a page shows what was revealed and marked there.
    sessions: BTreeMap<Page, Kept>,
    checks: Checks,
    display: Display,
    updates: updates::Updates,
}

impl Reader {
    #[cfg(test)]
    fn new(host: Box<dyn Host>, page: Page, verse: Verse) -> Result<Self> {
        let app = App::new(AppSpec::without_init("Hifz", (390., 844.), view));
        Self::load(host, page, verse, &app, None, None, Checks::DEFAULT)
    }

    fn load(
        host: Box<dyn Host>,
        page: Page,
        verse: Verse,
        _app: &App<Self>,
        language: Option<Language>,
        page_style: Option<PageStyle>,
        checks: Checks,
    ) -> Result<Self> {
        let chapters = serde_json::from_slice(&host.read("chapters.json")?)?;
        let glyphs = Glyphs::open(&host.read("glyphs/shared.bin")?)?;
        let decor = Decor::open(host.as_ref())?;
        let page = Sheet::load(
            host.as_ref(),
            &glyphs,
            &decor,
            page,
            Some(verse),
            Display::Read,
        )?;
        Ok(Self {
            chapters,
            language,
            page_style,
            decor,
            page,
            swipe: Swipe::Idle,
            screen: Screen::Picker,
            tab: Tab::Surahs,
            sections: serde_json::from_slice(&host.read("sections.json")?)?,
            host,
            glyphs,
            query: TextEdit::new(""),
            take: Take::Ready,
            progress: Progress::default(),
            sessions: BTreeMap::new(),
            checks,
            display: Display::Read,
            updates: updates::Updates::new(_app.handle()),
        })
    }
    fn chapter(&self, s: Surah) -> Option<&Chapter> {
        self.chapters.iter().find(|c| c.number == s)
    }
    /// System Back and Escape: stop a running take first, then go up a screen.
    /// Returns false at the root, where the platform handles Back.
    fn back(&mut self) -> bool {
        if self.screen == Screen::Reader && self.take.active() {
            self.finish(AfterStop::Review);
            return true;
        }
        match self.screen.parent() {
            Some(parent) => {
                self.swipe = Swipe::Idle;
                self.screen = parent;
                true
            }
            None => false,
        }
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
        self.resume();
        let left = std::mem::take(&mut self.progress);
        if left != Progress::default() {
            let start = self.page.selection.verse();
            self.sessions.insert(
                self.page.number,
                Kept {
                    start,
                    progress: left,
                },
            );
        }
        let opened = self.replace_sheet(page, verse);
        // Whichever page is open now gets its practice back, unless the reader
        // picked a verse on it to start over at.
        self.progress = self
            .sessions
            .remove(&self.page.number)
            .filter(|_| opened.is_err() || verse.is_none())
            .map_or_else(Progress::default, |kept| kept.progress);
        self.take = match opened {
            Err(_) => Take::Failed,
            Ok(()) if self.progress.settled() => Take::Review,
            Ok(()) => Take::Ready,
        };
        if opened.is_ok() {
            self.save();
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
            self.finish(match self.take {
                Take::Preparing | Take::Loading | Take::Listening(..) | Take::Finishing(_) => {
                    AfterStop::Continue(page)
                }
                Take::Ready | Take::Denied | Take::Failed | Take::Review => AfterStop::Turn(page),
            });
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
            // Listening goes on, unless the page has nothing left to recite.
            AfterStop::Continue(page) => {
                self.open(page, None);
                if matches!(self.take, Take::Ready | Take::Review)
                    && self.page.number == page
                    && self
                        .progress
                        .remaining(&self.page.selection)
                        .next()
                        .is_some()
                {
                    self.recite();
                }
            }
            AfterStop::Restart(start) => {
                self.page.select(start);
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
            self.progress = self.progress.resume(&self.page.selection);
            self.redraw();
            return;
        };
        match self.take {
            Take::Preparing | Take::Loading | Take::Listening(..) => self.finish(AfterStop::Review),
            Take::Finishing(_) => {}
            Take::Ready | Take::Denied | Take::Failed | Take::Review => {
                self.display = Display::Recall;
                self.progress = self.progress.resume(&self.page.selection);
                let passage = self.progress.passage(&self.page.selection);
                self.take = if mic.begin(passage, self.checks).is_ok() {
                    Take::Preparing
                } else {
                    Take::Failed
                };
                self.redraw();
            }
        }
    }
    pub fn deliver(&mut self, event: Event, now: rune_time::Instant) {
        // Any event can change the painted words: a meter reading ripens the
        // word Tilawa stays on, without a recognition event to follow it.
        let before = self.progress.clone();
        let take = self.take;
        self.take = self
            .progress
            .receive(self.take, &self.page.selection, event, now);
        if let Take::Finishing(action) = take
            && !self.take.active()
        {
            self.after_stop(action);
        } else if self.progress != before {
            self.redraw();
            // A page turns once this take reaches its last word, mistakes or not.
            if matches!(self.take, Take::Listening(..))
                && self
                    .page
                    .last_word()
                    .is_some_and(|at| self.progress.reached(&self.page.selection, at))
            {
                self.turn(Page(self.page.number.0 + 1));
            }
        }
    }
}

fn shortcut(s: &mut Reader, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match (s.screen, &ev.key) {
        (Screen::Reader | Screen::Settings, Key::Escape) => return s.back(),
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
    let mut spec = AppSpec::without_init("Hifz · حفظ", (560., 780.), view);
    spec.on_key = Some(shortcut);
    let app = App::new(spec);
    let mut state = Reader::load(
        host,
        page,
        verse,
        &app,
        Language::saved(),
        PageStyle::saved(),
        Checks::saved(),
    )
    .context("opening the Mushaf")?;
    state.check_for_updates();
    Ok(app.with_state(state))
}
