use crate::{Host, page::*, practice::*};
mod feedback;
mod language;
pub(crate) use language::Language;
mod picker;
mod swipe;
use swipe::Swipe;
#[cfg(not(target_arch = "wasm32"))]
mod updates;
use anyhow::{Context, Result};
use book::{Chapter, Page, Section, Surah, Verse};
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
            AfterStop::Review => {}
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
        // Only recognition events can change the painted words.
        let previous = matches!(event, Event::Position { .. } | Event::Checker { .. })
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

    fn visible_correction(&self) -> Option<(book::Location, Correction)> {
        match self.take {
            Take::Listening(_, Tracking::Update(Place::Following, _), _) | Take::Review => self
                .progress
                .marks
                .values()
                .min_by_key(|(at, _)| *at)
                .copied(),
            Take::Listening(
                _,
                Tracking::Waiting
                | Tracking::Update(Place::Finding | Place::Ambiguous | Place::Elsewhere(_), _),
                _,
            )
            | Take::Ready
            | Take::Preparing
            | Take::Loading
            | Take::Finishing(_)
            | Take::Denied
            | Take::Failed => None,
        }
    }

    fn status(&self) -> (String, String, u32) {
        let (en, ar, ink) = match self.take {
            Take::Preparing => ("Starting microphone…", "جارٍ تشغيل الميكروفون…", MUTED),
            Take::Loading => ("Loading models…", "جارٍ تحميل نماذج التلاوة…", MUTED),
            Take::Listening(_, Tracking::Waiting, _) => (
                "Listening · Start reciting",
                "أستمع إليك · ابدأ التلاوة",
                PINE,
            ),
            Take::Listening(_, Tracking::Update(Place::Finding, _), _) => (
                "Listening · Finding your place",
                "أستمع إليك · جارٍ تحديد موضعك",
                MUTED,
            ),
            Take::Listening(_, Tracking::Update(Place::Ambiguous, _), _) => {
                ("Several possible matches", "أكثر من موضع محتمل", MUTED)
            }
            Take::Listening(_, Tracking::Update(Place::Elsewhere(at), _), _) => {
                if let Some(chapter) = self.chapter(at.surah) {
                    return (
                        format!("Matched {} · Ayah {}", chapter.name, at.ayah),
                        format!("تطابق مع {} · آية {}", chapter.arabic, at.ayah),
                        0x945315,
                    );
                }
                ("Outside this passage", "خارج المقطع المحدّد", MUTED)
            }
            Take::Finishing(_) => ("Checking recitation…", "جارٍ مراجعة التلاوة…", MUTED),
            Take::Failed => ("Please try again", "تعذّر الإكمال، حاول مجددًا", RED),
            Take::Denied => ("Allow microphone access", "اسمح باستخدام الميكروفون", RED),
            Take::Ready if self.host.microphone().is_none() => {
                ("Manual practice", "تدريب يدوي", MUTED)
            }
            Take::Ready => match self.display {
                Display::Read => (
                    "Hold a word to start there",
                    "اضغط مطوّلًا على كلمة للبدء منها",
                    MUTED,
                ),
                Display::Recall => {
                    if let Some((_, at)) = self.progress.remaining(&self.page.selection).next() {
                        return (
                            format!("Next · Ayah {}, word {}", at.ayah, at.word),
                            format!("التالي · آية {}، كلمة {}", at.ayah, at.word),
                            PINE,
                        );
                    }
                    ("All words revealed", "ظهرت كل الكلمات", MUTED)
                }
            },
            Take::Listening(_, Tracking::Update(Place::Following, _), _) | Take::Review => {
                if let Some((at, reason)) = self.visible_correction() {
                    let (en, ar) = reason.names();
                    return (
                        format!("{en} · Ayah {}, word {}", at.ayah, at.word),
                        format!("{ar} · آية {}، كلمة {}", at.ayah, at.word),
                        RED,
                    );
                }
                let count = self.progress.heard.len();
                let total = self.page.selection.words.len();
                let (en, ar) = if self.take == Take::Review {
                    ("Review", "مراجعة")
                } else {
                    ("Following", "متابعة")
                };
                return (
                    format!("{en} · {count}/{total} words"),
                    format!("{ar} · {count} من {total} كلمة"),
                    PINE,
                );
            }
        };
        (en.into(), ar.into(), ink)
    }
}

fn label(value: impl Into<String>, size: f32, weight: f32, color: u32) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight))
        .color(Color::srgb(color))
}
fn button(key: &str, title: &str, action: impl Fn(&mut Reader) + 'static) -> El {
    el().key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .h(CONTROL_HEIGHT)
        .center()
        .radius(16.)
        .child(label(title, 15., 600., PINE))
        .on_press(action)
}

const FRAME: f32 = 2.;
const CONTROL_HEIGHT: f32 = 48.;
const TOOLBAR_HEIGHT: f32 = 3. * CONTROL_HEIGHT;
const SIDE_GAP: f32 = 12.;
const SIDE_CONTROLS: f32 = 272.;
// Reserve room for the shorter eight-line opening pages too, so swiping
// between pages 2 and 3 never changes the layout during the animation.
const PAGE_WIDTH_RATIO: f32 = 0.80;

fn sheet_size(page: &Sheet, width: f32, height: f32) -> (f32, f32) {
    // The line images already include side bearings and space for vowel marks.
    // Fit their full extent uniformly so the hit map and the ink stay aligned.
    let full_height = page.rows.len() as f32 * page.step() + 2. * BLEED as f32;
    let scale = ((width - 2. * FRAME).max(1.) / WIDTH as f32)
        .min((height - 2. * FRAME).max(1.) / full_height);
    (scale * WIDTH as f32, scale * page.step())
}

fn sheet_frame(page: &Sheet, width: f32, height: f32) -> El {
    let (w, h) = sheet_size(page, width, height);
    let bleed = w * BLEED as f32 / WIDTH as f32;
    // Keep the physical line coordinates aligned with the right-to-left hit map.
    let body = page.rows.iter().enumerate().fold(
        col().dir(rune::Direction::Ltr).lang("ar").w(w),
        |body, (index, line)| {
            body.child(
                el().key(format!("line-{index}"))
                    .size(w, h)
                    .role("img")
                    .label(line.label.clone())
                    .child(
                        el().absolute(0., -bleed)
                            .size(w, h + 2. * bleed)
                            .pixels_fit(&line.pixels, SurfaceFit::Fill),
                    ),
            )
        },
    );
    el().padding(FRAME)
        .border(1., Color::srgb(PINE))
        .child(el().py(bleed).border(0.7, Color::srgb(GOLD)).child(body))
}

fn paper(s: &Reader, width: f32, height: f32) -> El {
    let (w, h) = sheet_size(&s.page, width, height);
    let body_height = h * s.page.rows.len() as f32;
    let line_at = move |y: f32, height: f32| {
        let offset = y - (height - body_height) * 0.5;
        (0.0..body_height)
            .contains(&offset)
            .then(|| (offset / h) as usize)
    };
    el().w_full()
        .key("paper")
        .h(height)
        .dir(rune::Direction::Ltr)
        .clip_x()
        .child(s.swipe.track(&s.page, width, height))
        .long_press_delay(std::time::Duration::from_millis(500))
        .on_long_press(move |s: &mut Reader, point, _| {
            let x = point.x - (point.w - w) * 0.5;
            if let Some(line) = line_at(point.y, point.h)
                && let Some(at) = s.page.word_at(line, x * WIDTH as f32 / w)
            {
                s.finish(AfterStop::Restart(at));
            }
        })
        .on_drag(move |s: &mut Reader, drag, tx| {
            if s.page_gesture(drag, tx) != swipe::Gesture::Tap {
                return;
            }
            let Some(line) = line_at(drag.y, drag.h) else {
                return;
            };
            let x = drag.x - (drag.w - w) * 0.5;
            if let Some(at) = s.page.word_at(line, x * WIDTH as f32 / w)
                && s.progress.mistaken(at)
            {
                s.progress.inspect(at);
            } else if !s.take.active()
                && let Some((id, heading)) = s.page.rows.get(line).and_then(Row::target)
            {
                if heading && let Some(chapter) = s.chapter(id) {
                    s.open(chapter.page, Some(Verse::first(id)));
                } else if id != s.page.selection.surah {
                    s.open(s.page.number, Some(Verse::first(id)));
                }
            }
        })
}
fn reader(s: &Reader, width: f32, height: f32, lang: Language) -> El {
    let selection = &s.page.selection;
    let chapter = s
        .chapter(selection.surah)
        .map_or(lang.pick("Hifz", "حفظ"), |c| lang.chapter(c));
    let n = s.page.number.0;
    let busy = s.take.active();
    let finishing = matches!(s.take, Take::Finishing(_));
    let title = col()
        .key("picker")
        .role("button")
        .label(lang.pick("Choose surah or page", "اختر سورة أو صفحة"))
        .dir(lang.direction())
        .grow(1.)
        .center()
        .gap(4.)
        .h(CONTROL_HEIGHT)
        .disabled(busy)
        .child(label(
            format!("{chapter}  ▾"),
            if width < 360. { 15. } else { 17. },
            600.,
            PINE,
        ))
        .child(label(
            format!(
                "{} {n}   ·   {} {}–{}",
                lang.pick("Page", "صفحة"),
                lang.pick("Ayah", "آية"),
                selection.first,
                selection.last
            ),
            12.,
            400.,
            MUTED,
        ))
        .on_press(Reader::show_picker);
    let navigation = row()
        .w_full()
        .center_y()
        .child(
            button("next", "‹", move |s| s.turn(Page(n + 1)))
                .label(lang.pick("Next page", "الصفحة التالية"))
                .w(48.)
                .opacity(if n == 604 { 0.3 } else { 1. })
                .disabled(finishing || n == 604),
        )
        .child(title)
        .child(
            button("previous", "›", move |s| s.turn(Page(n - 1)))
                .label(lang.pick("Previous page", "الصفحة السابقة"))
                .w(48.)
                .opacity(if n == 1 { 0.3 } else { 1. })
                .disabled(finishing || n == 1),
        );
    let controls = feedback::controls(s, lang);
    let done = s.progress.remaining(selection).next().is_none();
    let hint = |key: &str, title: &str, arabic: &str, h| {
        button(key, lang.pick(title, arabic), move |s| s.reveal(h))
            .label(lang.pick(format!("Reveal {key}"), format!("كشف {arabic}")))
            .grow(1.)
            .fill(Color::srgb(0xe5ede6))
            .disabled(done)
    };
    let (mic, mic_ar) = match s.host.microphone() {
        None => ("Reset", "إعادة"),
        Some(_) if busy => ("Stop", "إيقاف"),
        Some(_) => ("Recite", "تسميع"),
    };
    let actions = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(hint("ayah", "Ayah", "آية", Hint::Ayah))
        .child(hint("line", "Line", "سطر", Hint::Line))
        .child(hint("word", "Word", "كلمة", Hint::Word))
        .child(
            el().key("recite")
                .role("button")
                .label(lang.pick(mic, mic_ar))
                .h(CONTROL_HEIGHT)
                .grow(1.)
                .radius(24.)
                .center()
                .fill(Color::srgb(if busy { RED } else { PINE }))
                .disabled(finishing)
                .child(label(lang.pick(mic, mic_ar), 15., 600., 0xffffff))
                .on_press(Reader::recite),
        );
    // Keep the same thumb positions in both languages. Only text follows
    // the locale here, so Recite always lands in the bottom-right corner.
    let toolbar = col()
        .dir(rune::Direction::Ltr)
        .child(controls)
        .child(navigation)
        .child(actions);
    let above = (height - TOOLBAR_HEIGHT).max(1.);
    let beside = width - SIDE_CONTROLS - SIDE_GAP;
    if width > height && width >= 460. && beside >= above * PAGE_WIDTH_RATIO {
        let page_width = (height * PAGE_WIDTH_RATIO).min(beside);
        return row()
            .dir(rune::Direction::Ltr)
            .w_full()
            .h_full()
            .gap(SIDE_GAP)
            .child(
                el().size(page_width, height)
                    .child(paper(s, page_width, height)),
            )
            .child(
                col()
                    .w(width - page_width - SIDE_GAP)
                    .h_full()
                    .child(el().grow(1.))
                    .child(toolbar.w_full().pr(10.).gap(8.)),
            );
    }
    col()
        .w_full()
        .h_full()
        .child(paper(s, width, above))
        .child(toolbar.w_full().px(10.))
}

pub fn view(s: &Reader, cx: &mut Cx<Reader>) -> El {
    let (w, h) = cx.window_size();
    let [top, right, bottom, left] = cx.safe_area();
    let reading = s.screen == Screen::Reader;
    let bottom = bottom.max(cx.keyboard_inset()) + if reading { 6. } else { 12. };
    let top = top + if reading { 2. } else { 6. };
    let height = (h - top - bottom).max(1.);
    let available = w - left - right;
    let width = if reading {
        // Large landscape windows can keep a full-height page next to the toolbar.
        (available - 4.).min((height * PAGE_WIDTH_RATIO + 380.).max(720.))
    } else {
        (available - 24.).min(720.)
    };
    let margin = (available - width) / 2.;
    let lang = s.language.unwrap_or_else(|| Language::system(cx.locale()));
    let body = match s.screen {
        Screen::Reader => reader(s, width, height, lang).key("reader-screen"),
        Screen::Picker => {
            picker(s, width, height, cx.keyboard_inset() > 0., lang).key("menu-screen")
        }
        #[cfg(not(target_arch = "wasm32"))]
        Screen::Settings => s.updates.settings(lang, height).key("settings-screen"),
        #[cfg(target_arch = "wasm32")]
        Screen::Loading(page, _) => el().w_full().h_full().center().child(label(
            format!(
                "{} {}…",
                lang.pick("Loading page", "جارٍ تحميل الصفحة"),
                page.0
            ),
            16.,
            500.,
            PINE,
        )),
    };
    col()
        // Rune otherwise keeps the outgoing screen and scroll rows mounted
        // during their exit fade, overlapping the incoming text and page images.
        .instant_changes()
        .lang(lang.code())
        .dir(lang.direction())
        .w_full()
        .h_full()
        .fill(Color::srgb(PAPER))
        .pt(top)
        .pl(left + margin)
        .pr(right + margin)
        .pb(bottom)
        .child(body)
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

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime, TouchPhase};

    struct TestHost;

    impl Host for TestHost {
        fn read(&self, path: &str) -> Result<Vec<u8>> {
            crate::Local.read(path)
        }
        fn save(&self, _: Page, _: Verse) -> Result<()> {
            Ok(())
        }
        fn microphone(&self) -> Option<&dyn crate::Microphone> {
            Some(self)
        }
    }
    impl crate::Microphone for TestHost {
        fn begin(&self, _: &Selection) -> Result<()> {
            Ok(())
        }
        fn stop(&self) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn page_turn_waits_for_recording_and_discards_its_tail() -> Result<()> {
        let state = Reader::new(Box::new(TestHost), Page(1), Verse::first(Surah(1)))?;
        let mut rt = Runtime::new(state, view, (390., 844.), Env::new(false, 2.));
        rt.frame(0.);
        tap(&mut rt, "resume", 0.05)?;
        tap(&mut rt, "recite", 0.05)?;
        rt.state.deliver(Event::Listening);
        swipe(&mut rt, -90., 1., TouchPhase::Ended)?;
        assert!(matches!(rt.state.take, Take::Listening(..)));
        swipe(&mut rt, 90., 1., TouchPhase::Ended)?;
        assert_eq!(rt.state.take, Take::Finishing(AfterStop::Turn(Page(2))));
        assert_eq!(rt.state.page.number, Page(1));
        rt.state.deliver(Event::Checker {
            id: "tail".into(),
            state: Check::Confirmed,
            reason: Mistake::OmittedWord,
            confidence: 0.95,
            madd: None,
            location: book::Location {
                surah: Surah(1),
                ayah: 1,
                word: 3,
            },
            due: false,
        });
        assert_eq!(rt.state.progress.marks.len(), 1);
        rt.state.deliver(Event::Finished);
        assert_eq!(rt.state.page.number, Page(2));
        assert_eq!(rt.state.take, Take::Ready);
        assert_eq!(rt.state.progress, Progress::default());
        Ok(())
    }

    fn swipe(rt: &mut Runtime<Reader>, dx: f32, dy: f32, end: TouchPhase) -> Result<()> {
        let (x, y) = rt.find("paper").context("page viewport")?;
        rt.touch(1, TouchPhase::Started, x, y, 0.);
        rt.frame(0.);
        rt.touch(1, TouchPhase::Moved, x + dx, y + dy, 0.1);
        rt.frame(0.1);
        rt.touch(1, end, x + dx, y + dy, 0.2);
        rt.frame(0.1);
        Ok(())
    }

    #[test]
    fn inspect_a_madd_while_listening_and_again_in_review() -> Result<()> {
        for (locale, counts) in [
            ("en", "Heard ≈2.7 · Aim for 4–5 counts"),
            ("ar", "نحو 2.7 حركة · المطلوب 4–5"),
        ] {
            let state = Reader::new(Box::new(TestHost), Page(1), Verse::first(Surah(1)))?;
            let mut rt = Runtime::new(state, view, (320., 569.), Env::new(false, 2.));
            rt.set_languages([locale]);
            rt.frame(0.);
            tap(&mut rt, "resume", 0.01)?;
            tap(&mut rt, "recite", 0.01)?;
            let mark = serde_json::from_str(
                r#"{"type":"checker","state":"confirmed","id":"1",
                "location":{"surah":1,"ayah":1,"word":3},"errorClass":"madd_natural","confidence":0.9,
                "madd":{"direction":"short","held":2.7,"expected":{"min":4,"max":5}}}"#,
            )?;
            rt.update(|s, _| {
                s.deliver(Event::Listening);
                s.deliver(Event::Level { rms: 0.1 });
                s.deliver(mark);
            });
            rt.frame(0.);
            assert!(rt.find("meter").is_some());
            tap(&mut rt, "line-1", 0.01)?;
            assert!(
                rt.elements()
                    .iter()
                    .any(|el| el.text.as_deref() == Some(counts))
            );
            assert!(matches!(rt.state.take, Take::Listening(..)));
            tap(&mut rt, "close-correction", 0.01)?;
            tap(&mut rt, "recite", 0.01)?;
            rt.update(|s, _| s.deliver(Event::Finished));
            rt.frame(0.);
            assert!(rt.find("meter").is_none());
            tap(&mut rt, "inspect", 0.01)?;
            assert!(rt.find("close-correction").is_some());
            assert_eq!(rt.state.take, Take::Review);
        }
        Ok(())
    }

    #[test]
    fn holding_a_hidden_word_selects_it_without_turning_the_page() -> Result<()> {
        let state = Reader::new(Box::new(TestHost), Page(1), Verse::first(Surah(1)))?;
        let mut rt = Runtime::new(state, view, (390., 844.), Env::new(false, 2.));
        rt.frame(0.);
        tap(&mut rt, "resume", 0.05)?;
        tap(&mut rt, "recite", 0.05)?;
        rt.state.deliver(Event::Listening);
        tap(&mut rt, "word", 0.05)?;
        let (x, y) = rt.find("line-1").context("opening line")?;
        rt.touch(1, TouchPhase::Started, x, y, 0.);
        rt.frame(0.);
        rt.frame(0.55);
        rt.touch(1, TouchPhase::Ended, x, y, 0.6);
        rt.frame(0.);
        assert!(matches!(
            rt.state.take,
            Take::Finishing(AfterStop::Restart(_))
        ));
        rt.state.deliver(Event::Finished);
        rt.frame(0.);
        assert_eq!(rt.state.take, Take::Ready);
        assert_eq!(rt.state.progress, Progress::default());
        assert_eq!(rt.state.page.number, Page(1));
        let (_, at) = *rt
            .state
            .page
            .selection
            .words
            .first()
            .context("starting word")?;
        assert_eq!((at.ayah, at.word), (1, 3));
        tap(&mut rt, "ayah", 0.05)?;
        assert_eq!(rt.state.progress.hints.first(), Some(&at));
        assert_eq!(rt.state.progress.hints.len(), 2);
        Ok(())
    }

    #[test]
    fn swipe_tracks_the_finger_then_settles_on_one_sheet() -> Result<()> {
        let state = Reader::new(Box::new(crate::Local), Page(1), Verse::first(Surah(1)))?;
        let mut rt = Runtime::new(state, view, (390., 844.), Env::new(false, 2.));
        rt.frame(0.);
        tap(&mut rt, "resume", 0.05)?;
        let (x, y) = rt.find("paper").context("paper")?;
        for (dx, page) in [(25., 1), (90., 2), (-90., 1)] {
            rt.touch(1, TouchPhase::Started, x, y, 0.);
            rt.frame(0.);
            rt.touch(1, TouchPhase::Moved, x + dx, y, 0.1);
            rt.frame(0.016);
            let offset = |rt: &Runtime<Reader>| -> Result<f32> {
                Ok(rt.find("page-track").context("page track")?.0 - x)
            };
            assert!(
                (offset(&rt)? - dx).abs() < 1.,
                "drag {dx}, got {}",
                offset(&rt)?
            );
            // Android can deliver the last move and release in the same frame.
            rt.touch(1, TouchPhase::Moved, x + dx + 1., y, 0.19);
            rt.touch(1, TouchPhase::Ended, x + dx + 1., y, 0.2);
            rt.frame(0.);
            let returning = dx.abs() < 32.;
            let target = if returning { 0. } else { dx.signum() * 386. };
            let sample = |rt: &mut Runtime<Reader>| -> Result<f32> {
                for _ in 0..5 {
                    rt.frame(if returning { 0.014 } else { 0.02 });
                }
                Ok((offset(rt)? - dx) / (target - dx))
            };
            let first = sample(&mut rt)?;
            let middle = sample(&mut rt)?;
            let last = sample(&mut rt)?;
            assert!(0. < first && first < 0.5, "first quarter: {first}");
            assert!(
                first < middle && middle < last && last < 1.,
                "{first}, {middle}, {last}"
            );
            assert!(
                last - middle < middle - first,
                "should slow down before landing"
            );
            for _ in 0..8 {
                rt.frame(0.016);
            }
            assert_eq!(rt.state.page.number, Page(page));
            assert!(matches!(rt.state.swipe, Swipe::Idle));
            assert!(offset(&rt)?.abs() < 1.);
        }
        Ok(())
    }

    #[test]
    fn horizontal_swipes_turn_one_page_in_reading_order() -> Result<()> {
        let state = Reader::new(Box::new(crate::Local), Page(1), Verse::first(Surah(1)))?;
        let mut rt = Runtime::new(state, view, (390., 844.), Env::new(false, 2.));
        rt.frame(0.);
        tap(&mut rt, "resume", 0.05)?;
        for (dx, dy, end, page) in [
            (-100., 0., TouchPhase::Ended, 1),
            (100., 0., TouchPhase::Cancelled, 1),
            (60., 100., TouchPhase::Ended, 1),
            (40., 5., TouchPhase::Ended, 2),
            (-110., 10., TouchPhase::Ended, 1),
        ] {
            swipe(&mut rt, dx, dy, end)?;
            assert_eq!(rt.state.page.number, Page(page), "swipe {dx}, {dy}");
        }
        Ok(())
    }

    #[test]
    fn keyboard_navigation_and_hints_stay_out_of_search() -> Result<()> {
        let state = Reader::new(Box::new(crate::Local), Page(1), Verse::first(Surah(1)))?;
        let mut rt = Runtime::new(state, view, (1024., 720.), Env::new(false, 2.));
        rt.on_key = Some(shortcut);
        rt.frame(0.);
        let mut press = |key, time| {
            rt.key(KeyEvent {
                key,
                mods: Default::default(),
            });
            rt.frame(time);
            (
                rt.state.page.number,
                rt.state.progress.hints.len(),
                rt.state.screen == Screen::Picker,
            )
        };
        assert_eq!(press(Key::Escape, 0.05), (Page(1), 0, false));
        assert_eq!(press(Key::Left, 0.1), (Page(2), 0, false));
        assert_eq!(press(Key::Right, 0.2), (Page(1), 0, false));
        assert_eq!(press(Key::Text("w".into()), 0.3), (Page(1), 1, false));
        assert_eq!(press(Key::Text("l".into()), 0.4), (Page(1), 4, false));
        assert_eq!(press(Key::Command('f'), 0.5), (Page(1), 4, true));
        assert_eq!(press(Key::Text("w".into()), 0.6), (Page(1), 4, true));
        assert_eq!(rt.state.query.text, "w");
        Ok(())
    }

    pub(super) fn tap(rt: &mut Runtime<Reader>, id: &str, t: f64) -> Result<()> {
        let (x, y) = rt.find(id).context("missing control")?;
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(t);
        Ok(())
    }

    #[test]
    fn small_screen_search_keeps_results_visible_and_back_dismisses_input() -> Result<()> {
        for (size, inset) in [((320., 569.), 290.), ((568., 320.), 224.)] {
            let state = Reader::new(Box::new(crate::Local), Page(1), Verse::first(Surah(1)))?;
            let mut rt = Runtime::new(state, view, size, Env::new(false, 2.));
            rt.on_key = Some(shortcut);
            rt.frame(0.);
            tap(&mut rt, "query", 0.01)?;
            rt.set_keyboard_inset(inset);
            rt.frame(0.);
            let press = |rt: &mut Runtime<Reader>, key| {
                rt.key(KeyEvent {
                    key,
                    mods: Default::default(),
                });
                rt.frame(0.01);
            };
            press(&mut rt, Key::Text("605".into()));
            assert!(rt.find("jump").is_none());
            tap(&mut rt, "clear", 0.01)?;
            press(&mut rt, Key::Text("٦٠٤".into()));
            let field = rt.find("query").context("search field")?;
            let jump = rt.find("jump").context("page result")?;
            assert!(field.1 + 24. <= size.1 - inset && jump.1 + 24. <= size.1 - inset);
            assert!((field.0 - jump.0).abs() > 120. || (field.1 - jump.1).abs() > 48.);
            press(&mut rt, Key::Enter);
            rt.set_keyboard_inset(0.);
            rt.frame(0.);
            assert_eq!(rt.state.page.number, Page(604));
            let elements = rt.elements();
            let paper = elements
                .iter()
                .find(|el| el.key.as_deref() == Some("paper"))
                .context("paper")?;
            assert!(paper.rect[3] > 240.);
            press(&mut rt, Key::Escape);
            assert!(rt.state.screen == Screen::Picker);
            assert!(rt.state.query.text.is_empty() && !rt.state.query.focused);
            assert!(rt.find("resume").is_some());
        }
        Ok(())
    }

    #[test]
    fn reader_fits_the_full_page_between_safe_edges_and_controls() -> Result<()> {
        for (size, insets, min_width) in [
            ((390., 844.), [47., 0., 34., 0.], 372.),
            ((320., 569.), [24., 0., 24., 0.], 224.),
            ((844., 390.), [0., 47., 21., 47.], 219.),
            ((1180., 820.), [24., 0., 20., 0.], 471.),
        ] {
            let [top, right, bottom, left] = insets;
            let state = Reader::new(Box::new(TestHost), Page(22), Verse::first(Surah(2)))?;
            let mut rt = Runtime::new(state, view, size, Env::new(false, 2.));
            rt.set_safe_area(insets);
            rt.frame(0.);
            tap(&mut rt, "resume", 0.01)?;
            let elements = rt.elements();
            let rect = |key| {
                elements
                    .iter()
                    .find(|el| el.key.as_deref() == Some(key))
                    .map(|el| el.rect)
                    .context("missing reader element")
            };
            let [x, y, w, h] = rect("paper")?;
            let [_, first, line_width, line_height] = rect("line-0")?;
            let bleed = line_width * BLEED as f32 / WIDTH as f32;
            assert!(line_width >= min_width, "{size:?} has width {line_width}");
            assert!(
                first - bleed >= top && rect("line-14")?[1] + line_height + bleed <= y + h + 1.
            );
            for key in [
                "toggle", "picker", "next", "previous", "word", "line", "ayah", "recite",
            ] {
                let [cx, cy, cw, ch] = rect(key)?;
                assert!(cx >= left && cx + cw <= size.0 - right);
                assert!(cy >= top && cy + ch <= size.1 - bottom && ch >= 48.);
                assert!(
                    cx >= x + w - 1. || cy >= y + h - 1.,
                    "{key} overlaps the page"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn reader_keeps_controls_within_thumb_reach_in_both_languages() -> Result<()> {
        for (w, h) in [(320., 569.), (569., 320.)] {
            let state = Reader::new(Box::new(TestHost), Page(2), Verse::first(Surah(2)))?;
            let mut rt = Runtime::new(state, view, (w, h), Env::new(false, 2.));
            for locale in ["en", "ar"] {
                rt.set_languages([locale]);
                rt.frame(0.);
                tap(&mut rt, "resume", 0.01)?;
                let at = |key| rt.find(key).context("missing reader control");
                let (recite, bottom) = at("recite")?;
                assert!(recite > w - 100. && bottom > h - 60.);
                assert!(at("ayah")?.0 < at("line")?.0);
                assert!(at("line")?.0 < at("word")?.0 && at("word")?.0 < recite);
                let (menu, y) = at("picker")?;
                assert!(at("next")?.0 < menu && menu < at("previous")?.0);
                assert!(y < bottom && bottom - y <= 64.);
                assert!(at("toggle")?.0 > menu);
                tap(&mut rt, "picker", 0.01)?;
                assert!(rt.state.screen == Screen::Picker);
            }
        }
        Ok(())
    }

    #[test]
    fn arabic_mirrors_the_index_but_preserves_mushaf_navigation() -> Result<()> {
        let state = Reader::new(Box::new(crate::Local), Page(1), Verse::first(Surah(1)))?;
        let mut rt = Runtime::new(state, view, (360., 740.), Env::new(false, 2.));
        rt.set_languages(["ar-EG"]);
        rt.frame(0.);
        assert!(rt.find("Surahs").context("surahs")?.0 > rt.find("Juz").context("juz")?.0);
        tap(&mut rt, "resume", 0.01)?;
        assert!(rt.find("next").context("next")?.0 < rt.find("previous").context("previous")?.0);
        swipe(&mut rt, 90., 0., TouchPhase::Ended)?;
        assert_eq!(rt.state.page.number, Page(2));
        tap(&mut rt, "picker", 0.01)?;
        assert!(matches!(rt.state.swipe, Swipe::Idle));
        rt.update(|s, _| s.language = Some(Language::English));
        rt.frame(0.);
        assert!(rt.find("Surahs").context("surahs")?.0 < rt.find("Juz").context("juz")?.0);
        Ok(())
    }

    #[test]
    fn switching_views_replaces_the_previous_tree_on_the_first_frame() -> Result<()> {
        let state = Reader::new(Box::new(crate::Local), Page(1), Verse::first(Surah(1)))?;
        let mut rt = Runtime::new(state, view, (390., 844.), Env::new(false, 2.));
        rt.frame(0.);
        for (control, removed, mounted) in [
            ("resume", "menu-screen", "reader-screen"),
            ("picker", "reader-screen", "menu-screen"),
            ("settings", "menu-screen", "check-updates"),
            ("back", "check-updates", "menu-screen"),
            ("Juz", "list-Surahs-", "list-Juz-"),
            ("Rubʿ", "list-Juz-", "list-Rubʿ-"),
        ] {
            tap(&mut rt, control, 1. / 60.)?;
            let elements = rt.elements();
            let present = |key| elements.iter().any(|el| el.key.as_deref() == Some(key));
            assert!(!present(removed), "{removed} still mounted after {control}");
            assert!(present(mounted), "{mounted} missing after {control}");
        }
        Ok(())
    }

    #[test]
    fn browse_openings_and_reveal_from_the_selected_ayah() -> Result<()> {
        let state = Reader::new(Box::new(crate::Local), Page(1), Verse::first(Surah(1)))?;
        let mut rt = Runtime::new(state, view, (412., 860.), Env::new(false, 2.));
        rt.frame(0.);
        assert!(rt.state.screen == Screen::Picker && rt.state.tab == Tab::Surahs);
        assert!(rt.find("entry-2-142").is_some());
        tap(&mut rt, "Juz", 0.1)?;
        tap(&mut rt, "query", 0.15)?;
        rt.key(KeyEvent {
            key: Key::Text("سيقول السفهاء".into()),
            mods: Default::default(),
        });
        rt.frame(0.2);
        assert!(rt.find("entry-1-1").is_none());
        tap(&mut rt, "entry-2-142", 0.3)?;
        assert_eq!(
            (rt.state.page.number, rt.state.page.selection.first),
            (Page(22), 142)
        );
        tap(&mut rt, "picker", 0.4)?;
        tap(&mut rt, "Rubʿ", 0.5)?;
        tap(&mut rt, "query", 0.55)?;
        rt.key(KeyEvent {
            key: Key::Text("٥".into()),
            mods: Default::default(),
        });
        rt.frame(0.6);
        tap(&mut rt, "entry-2-75", 0.7)?;
        assert_eq!(rt.state.page.number, Page(11));
        tap(&mut rt, "word", 0.8)?;
        let hint = rt.state.progress.hints.first().context("missing hint")?;
        assert_eq!((hint.surah, hint.ayah, hint.word), (Surah(2), 75, 1));
        Ok(())
    }

    #[test]
    fn controls_and_shared_page_selection() -> Result<()> {
        let state = Reader::new(Box::new(crate::Local), Page(604), Verse::first(Surah(114)))?;
        let mut rt = Runtime::new(state, view, (412., 860.), Env::new(false, 2.));
        rt.frame(0.);
        tap(&mut rt, "resume", 0.05)?;
        tap(&mut rt, "word", 0.1)?;
        assert_eq!(rt.state.progress.hints.len(), 1);
        assert!(
            rt.state
                .progress
                .hints
                .iter()
                .all(|at| at.surah == Surah(114))
        );
        tap(&mut rt, "line", 0.2)?;
        assert!(rt.state.progress.hints.len() > 1);
        tap(&mut rt, "picker", 0.3)?;
        tap(&mut rt, "entry-2-1", 0.4)?;
        assert_eq!(rt.state.page.number, Page(2));
        assert_eq!(rt.state.page.selection.surah, Surah(2));
        assert_eq!(rt.state.progress, Progress::default());
        tap(&mut rt, "next", 0.5)?;
        assert_eq!(rt.state.page.number, Page(3));
        Ok(())
    }
}
