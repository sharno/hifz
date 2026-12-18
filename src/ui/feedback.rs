use super::*;

fn meter(level: Meter, tracking: Tracking, lang: Language) -> El {
    let bars = match level {
        Meter::Signal(n) => n,
        Meter::Starting | Meter::QuietSince(_) | Meter::Low(_) | Meter::Silent => 0,
    };
    let name = lang.pick(
        format!("Mic level {bars} of 5"),
        format!("مستوى الصوت {bars} من 5"),
    );
    let scale = [6., 8., 10., 12., 14.].into_iter().enumerate().fold(
        row()
            .key("meter")
            .label(name)
            .role("img")
            .center_y()
            .gap(2.),
        |row, (index, height)| {
            row.child(
                el().size(4., height)
                    .radius(2.)
                    .fill(Color::srgb(if index < bars { PINE } else { 0xcbd7d1 })),
            )
        },
    );
    let info = row().center_y().gap(7.).child(scale);
    // Once Tilawa follows the reciter, silence is a pause, not a quiet microphone.
    let following = matches!(tracking, Tracking::Update(Place::Following, _));
    let info = if matches!(level, Meter::Low(_) | Meter::Silent) && !following {
        info.child(
            label(
                lang.pick("Low mic level", "الصوت منخفض"),
                11.,
                600.,
                0x945315,
            )
            .key("low-input"),
        )
    } else {
        info
    };
    let delay = match tracking {
        Tracking::Waiting => return info,
        Tracking::Update(_, delay) => delay,
    };
    let seconds = delay.as_secs_f32();
    let color = if seconds >= 1.0 { 0x945315 } else { MUTED };
    info.child(
        label(
            lang.pick(
                format!("{seconds:.1}s delay"),
                format!("تأخير {seconds:.1} ث"),
            ),
            11.,
            500.,
            color,
        )
        .key("delay")
        .dir(lang.direction())
        .label(lang.pick(
            format!("Estimated feedback delay {seconds:.1} seconds"),
            format!("تأخير {seconds:.1} ثانية"),
        )),
    )
}

fn detail(correction: Correction, at: book::Location, lang: Language) -> String {
    match correction {
        Correction::Measured(Madd {
            held,
            expected: Counts { min, max },
            ..
        }) => {
            let range = if min == max {
                min.to_string()
            } else {
                format!("{min}–{max}")
            };
            lang.pick(
                format!("Heard ≈{held:.1} · Aim for {range} counts"),
                format!("نحو {held:.1} حركة · المطلوب {range}"),
            )
        }
        Correction::Check(Mistake::MissingShadda) => lang
            .pick("Hold the doubled sound", "أعطِ الحرف المشدّد حقّه")
            .to_owned(),
        Correction::Check(_) => lang.pick(
            format!("Ayah {} · Word {}", at.ayah, at.word),
            format!("آية {} · الكلمة {}", at.ayah, at.word),
        ),
    }
}

pub(super) fn controls(s: &Reader, lang: Language) -> El {
    let bar = row().w_full().h(CONTROL_HEIGHT).center_y().gap(6.).px(4.);
    if let Some((at, correction)) = s.progress.details()
        && let Some(word) = s.page.word_text(at)
    {
        let (en, ar) = correction.names();
        let title = format!("{} · {word}", lang.pick(en, ar));
        let body = detail(correction, at, lang);
        return bar
            .key("correction")
            .radius(12.)
            .fill(Color::srgb(0xfbeae2))
            .child(
                col()
                    .dir(lang.direction())
                    .grow(1.)
                    .shrink()
                    .px(6.)
                    .gap(1.)
                    .child(label(title, lang.pick(13., 15.), 600., RED))
                    .child(label(body, lang.pick(12., 13.), 500., INK)),
            )
            .child(
                button("close-correction", "×", |s| s.progress.expanded = None)
                    .label(lang.pick("Close correction", "إغلاق الملاحظة"))
                    .w(44.),
            );
    }
    let (en, ar, ink) = s.status();
    let message = lang.pick(en, ar);
    let status = col()
        .dir(lang.direction())
        .grow(1.)
        .shrink()
        .gap(3.)
        .child(label(&message, lang.pick(13., 15.), 500., ink).key("feedback"));
    let status = if let Take::Listening(_, tracking, level) = s.take {
        status.child(meter(level, tracking, lang))
    } else if !s.progress.marks.is_empty() && s.take == Take::Review {
        status.child(label(
            lang.pick("Tap a marked word", "اضغط على كلمة معلّمة"),
            11.,
            500.,
            MUTED,
        ))
    } else {
        status
    };
    let toggle = match s.display {
        Display::Read => lang.pick("Hide", "إخفاء"),
        Display::Recall => lang.pick("Show", "إظهار"),
    };
    let status = if let Some((at, _)) = s.visible_correction() {
        status
            .key("inspect")
            .h(CONTROL_HEIGHT)
            .center_y()
            .role("button")
            .label(message)
            .on_press(move |s: &mut Reader| s.progress.inspect(at))
    } else {
        status
    };
    let bar = bar.child(status);
    let bar = match s.retry() {
        Some(at) => bar.child(
            button("retry", lang.pick("Retry", "أعد"), move |s| {
                s.finish(AfterStop::Restart(at))
            })
            .label(lang.pick(
                format!("Retry from ayah {}", at.ayah),
                format!("أعد من الآية {}", at.ayah),
            ))
            .w(62.),
        ),
        None => bar,
    };
    bar.child(button("toggle", toggle, Reader::toggle).w(62.))
}
