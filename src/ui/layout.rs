//! The reader screen: the page, its toolbar, and how both fit the window.
use super::*;
use rune::BackGestureEvent;

pub(super) fn label(value: impl Into<String>, size: f32, weight: f32, color: u32) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight))
        .color(Color::srgb(color))
}
pub(super) fn button(key: &str, title: &str, action: impl Fn(&mut Reader) + 'static) -> El {
    el().key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .h(CONTROL_HEIGHT)
        .center()
        .radius(16.)
        .child(label(title, 15., 600., PINE))
        .on_press(action)
}

pub(super) const FRAME: f32 = 2.;
pub(super) const CONTROL_HEIGHT: f32 = 48.;
pub(super) const TOOLBAR_HEIGHT: f32 = 3. * CONTROL_HEIGHT;
pub(super) const SIDE_GAP: f32 = 12.;
pub(super) const SIDE_CONTROLS: f32 = 272.;
// Reserve room for the shorter eight-line opening pages too, so swiping
// between pages 2 and 3 never changes the layout during the animation.
pub(super) const PAGE_WIDTH_RATIO: f32 = 0.80;

pub(super) fn sheet_size(page: &Sheet, width: f32, height: f32) -> (f32, f32) {
    // The line images already include side bearings and space for vowel marks.
    // Fit their full extent uniformly so the hit map and the ink stay aligned.
    let full_height = page.rows.len() as f32 * page.step() + 2. * BLEED as f32;
    let scale = ((width - 2. * FRAME).max(1.) / WIDTH as f32)
        .min((height - 2. * FRAME).max(1.) / full_height);
    (scale * WIDTH as f32, scale * page.step())
}

pub(super) fn sheet_frame(page: &Sheet, width: f32, height: f32) -> El {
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

pub(super) fn paper(s: &Reader, width: f32, height: f32) -> El {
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
pub(super) fn reader(s: &Reader, width: f32, height: f32, lang: Language) -> El {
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
    let stuck = s.stuck();
    let hint = |key: &str, title: &str, arabic: &str, h| {
        // Point a stuck reciter at the smallest hint instead of revealing anything.
        let nudge = stuck && matches!(h, Hint::Word);
        button(key, lang.pick(title, arabic), move |s| s.reveal(h))
            .label(lang.pick(format!("Reveal {key}"), format!("كشف {arabic}")))
            .grow(1.)
            .fill(Color::srgb(if nudge { 0xf3dfb4 } else { 0xe5ede6 }))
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
        Screen::Settings => s.settings(lang, height).key("settings-screen"),
    };
    // Android 13+ delivers system Back only to a screen with a handler. The
    // root has none, so Back there leaves the app as usual.
    let body = match s.screen.parent() {
        Some(_) => body.on_back_gesture(|s: &mut Reader, event, _| match event {
            BackGestureEvent::Committed => s.back(),
            BackGestureEvent::Started { .. }
            | BackGestureEvent::Progressed { .. }
            | BackGestureEvent::Cancelled => true,
        }),
        None => body,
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
