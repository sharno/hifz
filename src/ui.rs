use crate::{Host, page::*, practice::*};
mod picker;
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
    #[cfg(target_arch = "wasm32")]
    Loading(Page, Option<Verse>),
}

pub struct Reader {
    host: Box<dyn Host>,
    chapters: Vec<Chapter>,
    sections: Vec<Section>,
    tab: Tab,
    page: Sheet,
    screen: Screen,
    query: TextEdit,
    take: Take,
    progress: Progress,
    display: Display,
}

impl Reader {
    pub fn new(host: Box<dyn Host>, page: Page, verse: Verse) -> Result<Self> {
        let chapters = serde_json::from_slice(&host.read("chapters.json")?)?;
        let page = Sheet::load(host.as_ref(), page, Some(verse), Display::Read)?;
        Ok(Self {
            chapters,
            page,
            screen: Screen::Picker,
            tab: Tab::Surahs,
            sections: serde_json::from_slice(&host.read("sections.json")?)?,
            host,
            query: TextEdit::new(""),
            take: Take::Ready,
            progress: Progress::default(),
            display: Display::Read,
        })
    }
    fn chapter(&self, s: Surah) -> Option<&Chapter> {
        self.chapters.iter().find(|c| c.number == s)
    }
    fn open(&mut self, page: Page, verse: Option<Verse>) {
        if self.take.active() || !(1..=604).contains(&page.0) {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        if !crate::web::ready(page.0) {
            self.screen = Screen::Loading(page, verse);
            crate::web::fetch_page(page.0);
            return;
        }
        self.screen = Screen::Reader;
        self.query.clear();
        match Sheet::load(self.host.as_ref(), page, verse, self.display) {
            Ok(sheet) => {
                self.progress = Progress::default();
                self.take = Take::Ready;
                self.page = sheet;
                if self
                    .host
                    .save(
                        page,
                        Verse {
                            surah: self.page.selection.surah,
                            ayah: self.page.selection.first,
                        },
                    )
                    .is_err()
                {
                    self.take = Take::Failed;
                }
            }
            Err(_) => self.take = Take::Failed,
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
                self.screen = Screen::Picker;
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
        self.progress.reveal(&self.page.selection, hint);
        self.display = Display::Recall;
        self.redraw();
    }
    fn recite(&mut self) {
        let Some(mic) = self.host.microphone() else {
            self.display = Display::Recall;
            self.progress = Progress::default();
            self.redraw();
            return;
        };
        match self.take {
            Take::Preparing | Take::Loading | Take::Listening(..) => {
                self.take = if mic.stop().is_ok() {
                    Take::Finishing
                } else {
                    Take::Failed
                };
            }
            Take::Finishing => {}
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
        let previous = self.progress.clone();
        self.take = self.progress.receive(
            self.take,
            &self.page.selection,
            event,
            rune_time::Instant::now(),
        );
        if self.progress != previous {
            self.redraw();
        }
    }

    fn status(&self) -> (String, String, u32) {
        let (en, ar, ink) = match self.take {
            Take::Preparing => ("Starting microphone…", "جارٍ تشغيل الميكروفون…", MUTED),
            Take::Loading => ("Loading models…", "جارٍ تحميل نماذج التلاوة…", MUTED),
            Take::Listening(_, Tracking::Waiting) => (
                "Listening · Start reciting",
                "أستمع إليك · ابدأ التلاوة",
                PINE,
            ),
            Take::Listening(_, Tracking::Finding(_)) => {
                ("Finding your place…", "جارٍ تحديد موضعك…", MUTED)
            }
            Take::Finishing => ("Checking recitation…", "جارٍ مراجعة التلاوة…", MUTED),
            Take::Failed => ("Please try again", "تعذّر الإكمال، حاول مجددًا", RED),
            Take::Denied => ("Allow microphone access", "اسمح باستخدام الميكروفون", RED),
            Take::Ready if self.host.microphone().is_none() => {
                ("Manual practice", "تدريب يدوي", MUTED)
            }
            Take::Ready => match self.display {
                Display::Read => (
                    "Tap Recite to hide the words",
                    "اضغط «تسميع» لإخفاء الكلمات",
                    MUTED,
                ),
                Display::Recall => (
                    "Recite or use a hint",
                    "سمّع من حفظك أو استخدم تلميحًا",
                    MUTED,
                ),
            },
            Take::Listening(_, Tracking::Following(_)) | Take::Review => {
                if let Some((at, reason)) = self.progress.marks.values().max_by_key(|(at, _)| *at) {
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
fn stacked(en: &str, ar: &str, size: f32, ink: u32) -> El {
    col()
        .center()
        .gap(1.)
        .child(label(en, size, 600., ink))
        .child(label(ar, size + 1., 500., ink))
}

fn bilingual(key: &str, en: &str, ar: &str, action: impl Fn(&mut Reader) + 'static) -> El {
    el().key(key.to_owned())
        .role("button")
        .label(format!("{en} · {ar}"))
        .h(48.)
        .center()
        .radius(16.)
        .child(stacked(en, ar, 13., PINE))
        .on_press(action)
}

fn button(key: &str, title: &str, action: impl Fn(&mut Reader) + 'static) -> El {
    el().key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .h(48.)
        .center()
        .radius(16.)
        .child(label(title, 15., 600., PINE))
        .on_press(action)
}

fn paper(s: &Reader, width: f32, height: f32) -> El {
    let aspect = s.page.rows.len() as f32 * s.page.step() / WIDTH as f32;
    let w = (width - 20.)
        .min((height - 6.) / (aspect + 2. * BLEED as f32 / WIDTH as f32))
        .max(1.);
    let h = w * s.page.step() / WIDTH as f32;
    let bleed = w * BLEED as f32 / WIDTH as f32;
    let body = s
        .page
        .rows
        .iter()
        .enumerate()
        .fold(col().w(w), |body, (index, line)| {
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
        });
    let frame = el().padding(3.).border(1., Color::srgb(PINE)).child(
        el().px(5.)
            .py(bleed)
            .border(0.7, Color::srgb(GOLD))
            .child(body),
    );
    el().w_full()
        .h(height)
        .center()
        .child(frame)
        .on_drag(move |s: &mut Reader, drag, _| {
            if !matches!(drag.phase, Phase::Up) || drag.cancelled || s.take.active() {
                return;
            }
            if drag.dx.abs() > 48. && drag.dx.abs() > drag.dy.abs() {
                let n = s.page.number.0;
                s.open(Page(if drag.dx > 0. { n + 1 } else { n - 1 }), None);
            } else if drag.dx.abs() < 10. && drag.dy.abs() < 10. {
                let y = drag.y - (drag.h - h * s.page.rows.len() as f32) * 0.5;
                if y >= 0.
                    && let Some((id, heading)) =
                        s.page.rows.get((y / h) as usize).and_then(Row::target)
                {
                    if heading && let Some(chapter) = s.chapter(id) {
                        s.open(chapter.page, Some(Verse::first(id)));
                    } else if id != s.page.selection.surah {
                        s.open(s.page.number, Some(Verse::first(id)));
                    }
                }
            }
        })
}
fn reader(s: &Reader, width: f32, height: f32) -> El {
    let selection = &s.page.selection;
    let chapter = s.chapter(selection.surah).map_or_else(
        || "Hifz · حفظ".into(),
        |c| format!("{}  ·  {}", c.name, c.arabic),
    );
    let n = s.page.number.0;
    let busy = s.take.active();
    let title = col()
        .key("picker")
        .role("button")
        .label("Choose surah or page · اختر سورة أو صفحة")
        .grow(1.)
        .center()
        .gap(4.)
        .h(56.)
        .disabled(busy)
        .child(label(
            format!("{chapter}  ▾"),
            if width < 360. { 15. } else { 17. },
            600.,
            PINE,
        ))
        .child(label(
            format!(
                "Page {n} · صفحة   |   Ayah {}–{} · آية",
                selection.first, selection.last
            ),
            12.,
            400.,
            MUTED,
        ))
        .on_press(|s: &mut Reader| s.screen = Screen::Picker);
    let header = row()
        .w_full()
        .center_y()
        .child(
            button("next", "‹", move |s| s.open(Page(n + 1), None))
                .label("Next page · الصفحة التالية")
                .w(48.)
                .disabled(busy || n == 604),
        )
        .child(title)
        .child(
            button("previous", "›", move |s| s.open(Page(n - 1), None))
                .label("Previous page · الصفحة السابقة")
                .w(48.)
                .disabled(busy || n == 1),
        );
    let (en, ar, ink) = s.status();
    let (toggle, toggle_ar) = if s.display == Display::Read {
        ("Hide", "إخفاء")
    } else {
        ("Show", "إظهار")
    };
    let controls = row().w_full().center_y().gap(6.).px(4.).child(
        col()
            .grow(1.)
            .shrink()
            .gap(1.)
            .child(label(en, 12., 500., ink))
            .child(label(ar, 14., 500., ink)),
    );
    let controls = match s.take {
        Take::Listening(_, Tracking::Finding(delay) | Tracking::Following(delay)) => {
            let seconds = delay.as_secs_f32();
            let color = if seconds >= 1.0 { 0x945315 } else { MUTED };
            controls.child(
                stacked(
                    &format!("{seconds:.1}s delay"),
                    &format!("تأخير {seconds:.1} ث"),
                    10.,
                    color,
                )
                .key("delay")
                .label(format!(
                    "Estimated feedback delay {seconds:.1} seconds · تأخير {seconds:.1} ثانية"
                )),
            )
        }
        Take::Ready
        | Take::Preparing
        | Take::Loading
        | Take::Listening(_, Tracking::Waiting)
        | Take::Finishing
        | Take::Review
        | Take::Denied
        | Take::Failed => controls,
    };
    let controls = controls.child(bilingual("toggle", toggle, toggle_ar, Reader::toggle).w(62.));
    let done = s.progress.remaining(selection).is_empty();
    let hint = |key: &str, title: &str, arabic: &str, h| {
        bilingual(key, title, arabic, move |s| s.reveal(h))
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
        .child(hint("word", "Reveal word", "كشف كلمة", Hint::Word))
        .child(
            el().key("recite")
                .role("button")
                .label(format!("{mic} · {mic_ar}"))
                .h(52.)
                .grow(1.)
                .radius(24.)
                .center()
                .fill(Color::srgb(if busy { RED } else { PINE }))
                .disabled(s.take == Take::Finishing)
                .child(stacked(mic, mic_ar, 14., 0xffffff))
                .on_press(Reader::recite),
        )
        .child(hint("line", "Reveal line", "كشف سطر", Hint::Line));
    col()
        .w_full()
        .h_full()
        .child(header)
        .child(paper(s, width, (height - 156.).max(1.)))
        .child(controls)
        .child(actions)
}

pub fn view(s: &Reader, cx: &mut Cx<Reader>) -> El {
    let (w, h) = cx.window_size();
    let [top, right, bottom, left] = cx.safe_area();
    let bottom = bottom.max(cx.keyboard_inset()) + 12.;
    let top = top + 6.;
    let available = w - left - right - 24.;
    let width = available.min(720.);
    let margin = (available - width) / 2.;
    let body = match s.screen {
        Screen::Reader => reader(s, width, h - top - bottom).key("reader-screen"),
        Screen::Picker => picker(s, width).key("menu-screen"),
        #[cfg(target_arch = "wasm32")]
        Screen::Loading(page, _) => el().w_full().h_full().center().child(label(
            format!("Loading page {}… · جارٍ تحميل الصفحة {}", page.0, page.0),
            16.,
            500.,
            PINE,
        )),
    };
    col()
        .w_full()
        .h_full()
        .fill(Color::srgb(PAPER))
        .pt(top)
        .pl(left + 12. + margin)
        .pr(right + 12. + margin)
        .pb(bottom)
        .child(body)
}

fn shortcut(s: &mut Reader, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match (s.screen, &ev.key) {
        (Screen::Picker, Key::Escape) => {
            tx.blur();
            s.query.clear();
            s.screen = Screen::Reader;
        }
        (Screen::Reader | Screen::Picker, Key::Command('f')) if !s.take.active() => {
            s.screen = Screen::Picker;
            tx.focus("query", true);
        }
        (Screen::Reader, Key::Left | Key::PageDown) => s.open(Page(s.page.number.0 + 1), None),
        (Screen::Reader, Key::Right | Key::PageUp) => s.open(Page(s.page.number.0 - 1), None),
        (Screen::Reader, Key::Text(key)) if !tx.key_repeat() => match key.as_str() {
            "w" => s.reveal(Hint::Word),
            "l" => s.reveal(Hint::Line),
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
    let state = Reader::new(host, page, verse).context("opening the Mushaf")?;
    let mut spec = AppSpec::without_init("Hifz · حفظ", (560., 780.), view);
    spec.on_key = Some(shortcut);
    let app = spec.with_state(state);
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
    use rune::{Env, Runtime};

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

    fn tap(rt: &mut Runtime<Reader>, id: &str, t: f64) -> Result<()> {
        let (x, y) = rt.find(id).context("missing control")?;
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(t);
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
