use super::*;
use rune::{BackGestureEvent, Env, Runtime, TouchPhase};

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
    fn installer(&self) -> Option<&dyn crate::update::Installer> {
        None
    }
}
impl crate::Microphone for TestHost {
    fn begin(&self, _: Passage, _: Checks) -> Result<()> {
        Ok(())
    }
    fn stop(&self) -> Result<()> {
        Ok(())
    }
}

#[test]
fn page_turn_waits_for_recording_then_keeps_listening_on_the_next_page() -> Result<()> {
    let state = Reader::new(Box::new(TestHost), Page(1), Verse::first(Surah(1)))?;
    let mut rt = Runtime::new(state, view, (390., 844.), Env::new(false, 2.));
    rt.frame(0.);
    tap(&mut rt, "resume", 0.05)?;
    tap(&mut rt, "recite", 0.05)?;
    rt.state.hear(Event::Listening);
    swipe(&mut rt, -90., 1., TouchPhase::Ended)?;
    assert!(matches!(rt.state.take, Take::Listening(..)));
    swipe(&mut rt, 90., 1., TouchPhase::Ended)?;
    assert_eq!(rt.state.take, Take::Finishing(AfterStop::Continue(Page(2))));
    assert_eq!(rt.state.page.number, Page(1));
    rt.state.hear(Event::Checker(Verdict {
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
    }));
    assert_eq!(rt.state.progress.marks.len(), 1);
    rt.state.hear(Event::Finished);
    // The next page keeps listening, with a fresh take.
    assert_eq!(rt.state.page.number, Page(2));
    assert_eq!(rt.state.take, Take::Preparing);
    assert_eq!(rt.state.progress, Progress::default());
    // Turning back keeps listening on the first page, with its mark still there.
    swipe(&mut rt, -90., 1., TouchPhase::Ended)?;
    rt.state.hear(Event::Finished);
    assert_eq!(rt.state.page.number, Page(1));
    assert_eq!(rt.state.take, Take::Preparing);
    assert_eq!(rt.state.progress.marks.len(), 1);
    Ok(())
}

#[test]
fn turning_back_to_a_page_keeps_what_was_revealed_there() -> Result<()> {
    let state = Reader::new(Box::new(crate::Local), Page(1), Verse::first(Surah(1)))?;
    let mut rt = Runtime::new(state, view, (390., 844.), Env::new(false, 2.));
    rt.frame(0.);
    tap(&mut rt, "resume", 0.05)?;
    tap(&mut rt, "recite", 0.05)?;
    tap(&mut rt, "line", 0.05)?;
    let revealed = rt.state.progress.clone();
    assert!(!revealed.hints.is_empty());
    swipe(&mut rt, 90., 1., TouchPhase::Ended)?;
    assert_eq!(rt.state.page.number, Page(2));
    assert_eq!(rt.state.progress, Progress::default());
    swipe(&mut rt, -90., 1., TouchPhase::Ended)?;
    assert_eq!(rt.state.page.number, Page(1));
    assert_eq!(rt.state.progress, revealed);
    assert!(rt.state.page.painted(&revealed, rt.state.display));
    // Picking a place from the list starts over there.
    rt.state.open(Page(1), Some(Verse::first(Surah(1))));
    assert_eq!(rt.state.progress, Progress::default());
    Ok(())
}

impl Reader {
    fn hear(&mut self, event: Event) {
        self.deliver(event, rune_time::Instant::now());
    }
}

#[test]
fn a_page_turns_once_its_last_word_ripens_even_with_mistakes_and_keeps_listening() -> Result<()> {
    let state = Reader::new(Box::new(TestHost), Page(1), Verse::first(Surah(1)))?;
    let mut rt = Runtime::new(state, view, (390., 844.), Env::new(false, 2.));
    rt.frame(0.);
    tap(&mut rt, "resume", 0.05)?;
    tap(&mut rt, "recite", 0.05)?;
    let start = rune_time::Instant::now();
    rt.state.deliver(Event::Listening, start);
    let first = book::Location {
        surah: Surah(1),
        ayah: 1,
        word: 1,
    };
    let last = rt
        .state
        .page
        .last_word()
        .context("page 1 ends in the selection")?;
    rt.state.deliver(
        Event::Position {
            audio_ms: 0,
            state: Lock::Locked,
            observed: vec![Candidate {
                word: last,
                span: Span {
                    start: first,
                    end: last,
                },
            }],
            withdrawn: vec![],
        },
        start,
    );
    rt.state.deliver(
        Event::Checker(Verdict {
            id: "slip".into(),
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
        }),
        start,
    );
    assert_eq!(rt.state.progress.marks.len(), 1);
    // Tilawa is on the last word, but it has not shown yet.
    assert!(matches!(rt.state.take, Take::Listening(..)));
    let labels = |r: &Reader| {
        r.page
            .rows
            .iter()
            .map(|row| row.label.clone())
            .collect::<Vec<_>>()
    };
    let painted = labels(&rt.state);
    // A meter reading past the dwell ripens it: the page repaints and turns.
    rt.state.deliver(
        Event::Level { rms: 0.1 },
        start + rune_time::Duration::from_millis(500),
    );
    assert_ne!(labels(&rt.state), painted);
    assert_eq!(rt.state.take, Take::Finishing(AfterStop::Continue(Page(2))));
    rt.state.deliver(
        Event::Finished,
        start + rune_time::Duration::from_millis(600),
    );
    assert_eq!(rt.state.page.number, Page(2));
    assert_eq!(rt.state.take, Take::Preparing);
    Ok(())
}

#[test]
fn back_goes_up_one_screen_and_leaves_the_app_only_from_the_menu() -> Result<()> {
    let state = Reader::new(Box::new(TestHost), Page(1), Verse::first(Surah(1)))?;
    let mut rt = Runtime::new(state, view, (390., 844.), Env::new(false, 2.));
    rt.frame(0.);
    // The menu is the root: Back is left to the platform.
    assert!(!rt.back_gesture(BackGestureEvent::Committed));
    tap(&mut rt, "settings", 0.05)?;
    assert!(rt.state.screen == Screen::Settings);
    assert!(rt.back_gesture(BackGestureEvent::Committed));
    rt.frame(0.1);
    assert!(rt.state.screen == Screen::Picker);
    tap(&mut rt, "resume", 0.05)?;
    tap(&mut rt, "recite", 0.05)?;
    rt.state.hear(Event::Listening);
    // Back first stops a take, then leaves the page.
    assert!(rt.back_gesture(BackGestureEvent::Committed));
    rt.frame(0.1);
    assert!(rt.state.screen == Screen::Reader);
    assert!(matches!(rt.state.take, Take::Finishing(AfterStop::Review)));
    rt.state.hear(Event::Finished);
    assert!(rt.back_gesture(BackGestureEvent::Committed));
    rt.frame(0.1);
    assert!(rt.state.screen == Screen::Picker);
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
            s.hear(Event::Listening);
            s.hear(Event::Level { rms: 0.1 });
            s.hear(mark);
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
        rt.update(|s, _| s.hear(Event::Finished));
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
    rt.state.hear(Event::Listening);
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
    rt.state.hear(Event::Finished);
    rt.frame(0.);
    assert_eq!(rt.state.take, Take::Ready);
    assert_eq!(rt.state.progress, Progress::default());
    assert_eq!(rt.state.page.number, Page(1));
    // Holding a word inside an ayah starts at the ayah.
    let start = rt.state.page.selection.start().context("start")?;
    assert_eq!((start.ayah, start.word), (1, 1));
    tap(&mut rt, "ayah", 0.05)?;
    assert_eq!(rt.state.progress.hints.first(), Some(&start));
    assert_eq!(rt.state.progress.hints.len(), 4);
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
        // Tablets get the full page by default, with its wider margins.
        ((1180., 820.), [24., 0., 20., 0.], 395.),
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
        assert!(first - bleed >= top && rect("line-14")?[1] + line_height + bleed <= y + h + 1.);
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
            let (settings, resume) = (
                rt.find("settings").context("settings")?.0,
                rt.find("resume").context("resume")?.0,
            );
            assert!(
                settings < resume,
                "{locale} {w}: settings {settings} resume {resume}"
            );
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

#[test]
fn stopping_repaints_the_last_word_and_the_review() -> Result<()> {
    let state = Reader::new(Box::new(TestHost), Page(1), Verse::first(Surah(1)))?;
    let mut rt = Runtime::new(state, view, (390., 844.), Env::new(false, 2.));
    rt.frame(0.);
    tap(&mut rt, "resume", 0.05)?;
    tap(&mut rt, "recite", 0.05)?;
    let at = |word| book::Location {
        surah: Surah(1),
        ayah: 1,
        word,
    };
    rt.state.hear(Event::Listening);
    rt.state.hear(Event::Position {
        audio_ms: 0,
        state: Lock::Locked,
        observed: vec![Candidate {
            word: at(4),
            span: Span {
                start: at(1),
                end: at(4),
            },
        }],
        withdrawn: vec![],
    });
    let saying = at(4);
    assert!(!rt.state.progress.shown(&rt.state.page.selection, saying));
    tap(&mut rt, "recite", 0.05)?;
    rt.state.hear(Event::Finished);
    assert_eq!(rt.state.take, Take::Review);
    assert!(rt.state.progress.shown(&rt.state.page.selection, saying));
    assert!(rt.state.page.painted(&rt.state.progress, rt.state.display));
    Ok(())
}

#[test]
fn tablets_get_the_full_page_and_phones_can_choose_it_in_settings() -> Result<()> {
    let header = ["running-surah", "running-juz", "page-number"];
    // A tablet shows the running header, page number and the quarter's badge.
    let state = Reader::new(Box::new(TestHost), Page(5), Verse::first(Surah(2)))?;
    let mut rt = Runtime::new(state, view, (1180., 820.), Env::new(false, 2.));
    rt.frame(0.);
    tap(&mut rt, "resume", 0.05)?;
    assert!(header.iter().all(|key| rt.find(key).is_some()));
    let elements = rt.elements();
    let rect = |key: &str| {
        elements
            .iter()
            .find(|el| el.key.as_deref() == Some(key))
            .map(|el| el.rect)
            .context("missing page element")
    };
    let [badge_x, badge_y, _, badge_h] = rect("badge-2")?;
    let [line_x, line_y, line_w, line_h] = rect("line-3")?;
    // Page 5 is odd, so its badge hangs in the right margin, at ayah 2:26.
    assert_eq!(
        rt.state.page.line_of(Verse {
            surah: Surah(2),
            ayah: 26
        }),
        Some(3)
    );
    assert!(badge_x > line_x + line_w);
    assert!((badge_y + badge_h / 2. - (line_y + line_h / 2.)).abs() < 1.);
    // A phone keeps the text large with the compact frame, until full is chosen.
    let state = Reader::new(Box::new(TestHost), Page(5), Verse::first(Surah(2)))?;
    let mut rt = Runtime::new(state, view, (390., 844.), Env::new(false, 2.));
    rt.frame(0.);
    tap(&mut rt, "resume", 0.05)?;
    assert!(rt.find("sheet").is_some());
    assert!(header.iter().all(|key| rt.find(key).is_none()));
    assert!(rt.back_gesture(BackGestureEvent::Committed));
    rt.frame(0.1);
    tap(&mut rt, "settings", 0.05)?;
    assert!(rt.find("full").is_some() && rt.find("compact").is_some());
    // Pressing the button would also save the choice on this machine.
    rt.update(|s, _| s.page_style = Some(PageStyle::Full));
    assert!(rt.back_gesture(BackGestureEvent::Committed));
    rt.frame(0.1);
    tap(&mut rt, "resume", 0.05)?;
    assert!(header.iter().all(|key| rt.find(key).is_some()));
    Ok(())
}

#[test]
fn settings_fit_a_small_phone_in_both_languages() -> Result<()> {
    let (w, h) = (320., 569.);
    let state = Reader::new(Box::new(TestHost), Page(1), Verse::first(Surah(1)))?;
    let mut rt = Runtime::new(state, view, (w, h), Env::new(false, 2.));
    rt.frame(0.);
    tap(&mut rt, "settings", 0.05)?;
    for language in [Language::English, Language::Arabic] {
        rt.update(|s, _| s.language = Some(language));
        rt.frame(0.1);
        let elements = rt.elements();
        let rects: Vec<_> = ["en", "ar", "full", "compact", "check-updates", "back"]
            .iter()
            .map(|key| {
                elements
                    .iter()
                    .find(|el| el.key.as_deref() == Some(*key))
                    .map(|el| el.rect)
                    .context("missing setting")
            })
            .collect::<Result<_>>()?;
        assert!(
            rects
                .iter()
                .all(|[x, y, rw, rh]| *x >= 0. && *y >= 0. && x + rw <= w && y + rh <= h)
        );
        // Rows go top to bottom without overlapping.
        assert!(rects.windows(2).all(|pair| pair[0][1] <= pair[1][1]));
        assert!(rects[2][1] >= rects[0][1] + rects[0][3]);
        assert!(rects[4][1] >= rects[2][1] + rects[2][3]);
    }
    Ok(())
}
