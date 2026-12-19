//! The printed page around the text: the Madinah frame and, on a full page,
//! the juz and surah names above it, the page number below and hizb badges
//! in the outer margin.
use super::*;
use book::{Rub, ornaments::Frame};

/// The page's frame in `style` and the scale that fits it in `width` by
/// `height`.
fn fit<'a>(
    s: &'a Reader,
    page: &Sheet,
    style: PageStyle,
    width: f32,
    height: f32,
) -> (&'a Frame, f32) {
    let frame = s.decor.frame(style, page.opening());
    let [w, h] = frame.size;
    (frame, (width / w).min(height / h).max(0.))
}

/// One line's width and height on screen.
pub(super) fn line_size(
    s: &Reader,
    page: &Sheet,
    style: PageStyle,
    width: f32,
    height: f32,
) -> (f32, f32) {
    let (_, scale) = fit(s, page, style, width, height);
    (scale * WIDTH as f32, scale * page.step())
}

/// The widest a page gets for its height in `style`, over both layouts, so
/// turning between pages 2 and 3 never changes the reader's layout.
pub(super) fn page_ratio(s: &Reader, style: PageStyle) -> f32 {
    [true, false]
        .map(|opening| {
            let [w, h] = s.decor.frame(style, opening).size;
            w / h
        })
        .into_iter()
        .fold(0., f32::max)
}

pub(super) fn sheet(s: &Reader, page: &Sheet, style: PageStyle, width: f32, height: f32) -> El {
    let (frame, scale) = fit(s, page, style, width, height);
    let [w, h] = frame.size.map(|v| v * scale);
    let (line_w, line_h) = (scale * WIDTH as f32, scale * page.step());
    let bleed = scale * BLEED as f32;
    // Keep the physical line coordinates aligned with the right-to-left hit map.
    let body = page.rows.iter().enumerate().fold(
        col()
            .dir(rune::Direction::Ltr)
            .lang("ar")
            .w(line_w)
            .absolute(frame.text[0] * scale, frame.text[1] * scale + bleed),
        |body, (index, line)| {
            body.child(
                el().key(format!("line-{index}"))
                    .size(line_w, line_h)
                    .role("img")
                    .label(line.label.clone())
                    .child(
                        el().absolute(0., -bleed)
                            .size(line_w, line_h + 2. * bleed)
                            .pixels_fit(&line.pixels, SurfaceFit::Fill),
                    ),
            )
        },
    );
    let paper = s.decor.frame_pixels(style, page.opening()).map(|pixels| {
        el().absolute(0., 0.)
            .size(w, h)
            .pixels_fit(&pixels, SurfaceFit::Fill)
    });
    let sheet = el()
        .key("sheet")
        .size(w, h)
        .dir(rune::Direction::Ltr)
        .children(paper)
        .child(body);
    match style {
        PageStyle::Full => sheet.children(surroundings(s, page, frame, scale)),
        PageStyle::Compact => sheet,
    }
}

/// The running header, page number and hizb badges of a full page.
fn surroundings(s: &Reader, page: &Sheet, frame: &Frame, scale: f32) -> Vec<El> {
    let m = s.decor.margins(page.opening());
    let size = m.text * scale;
    let line = |key: &str, value: String| {
        label(value, size, 500., INK)
            .key(key.to_owned())
            .lang("ar")
            .dir(rune::Direction::Rtl)
    };
    // Text boxes sit a little taller than the font; centre them on the baseline's line.
    let row_at = |baseline: f32| {
        row()
            .dir(rune::Direction::Ltr)
            .absolute(m.edges[0] * scale, (baseline - m.text * 0.95) * scale)
            .w((m.edges[1] - m.edges[0]) * scale)
            .h(m.text * 1.3 * scale)
            .center_y()
    };
    let first = page.first_word();
    let surah = first
        .and_then(|at| s.chapter(at.surah))
        .map(|c| format!("سورة {}", c.arabic));
    let juz = first.and_then(|at| {
        let verse = Verse {
            surah: at.surah,
            ayah: at.ayah,
        };
        s.sections
            .iter()
            .take_while(|section| section.start <= verse)
            .last()
            .and_then(|section| juz_name(section.juz.0))
    });
    let header = row_at(m.header)
        .children(surah.map(|name| line("running-surah", name)))
        .child(el().grow(1.))
        .children(juz.map(|name| line("running-juz", name)));
    let number = row_at(m.footer)
        .child(el().grow(1.))
        .child(line("page-number", arabic_digits(page.number.0)))
        .child(el().grow(1.));
    // Badges go in the outer margin: right on odd pages, left on even ones.
    let column = m.badge[usize::from(page.number.0 % 2 == 1)];
    let ([bw, bh], [tx, ty, tw, th]) = s.decor.badge_box();
    let unit = m.badge_width / bw * scale;
    let badges = s
        .sections
        .iter()
        .filter(|section| section.page == page.number)
        .filter_map(|section| Some((page.line_of(section.start)?, section.rub?)))
        .filter_map(|(index, rub)| {
            let pixels = s.decor.badge_pixels()?;
            let middle =
                (frame.text[1] + BLEED as f32 + (index as f32 + 0.5) * page.step()) * scale;
            let words = quarter(rub);
            let lines = words.len() as f32;
            Some(
                el().key(format!("badge-{}", rub.0))
                    .role("img")
                    .label(words.join(" "))
                    .absolute(column * scale, middle - bh * unit / 2.)
                    .size(bw * unit, bh * unit)
                    .pixels_fit(&pixels, SurfaceFit::Fill)
                    .child(
                        words.into_iter().fold(
                            col()
                                .absolute(tx * unit, ty * unit)
                                .size(tw * unit, th * unit)
                                .center(),
                            |box_, word| {
                                box_.child(
                                    label(word, th * unit / (lines + 0.6), 600., INK).lang("ar"),
                                )
                            },
                        ),
                    ),
            )
        });
    [header, number].into_iter().chain(badges).collect()
}

/// The badge's words for the quarter `rub` begins, one per line.
fn quarter(rub: Rub) -> Vec<String> {
    let n = u16::from(rub.0.saturating_sub(1));
    let (hizb, part) = (n / 4 + 1, n % 4);
    let number = arabic_digits(hizb);
    match part {
        0 if hizb % 2 == 1 => vec!["الجزء".into(), arabic_digits(hizb / 2 + 1)],
        0 => vec!["الحزب".into(), number],
        1 => vec!["ربع".into(), "الحزب".into(), number],
        2 => vec!["نصف".into(), "الحزب".into(), number],
        _ => vec!["ثلاثة أرباع".into(), "الحزب".into(), number],
    }
}

fn arabic_digits(n: u16) -> String {
    n.to_string()
        .chars()
        .map(|c| match c.to_digit(10) {
            Some(d) => char::from_u32(0x0660 + d).unwrap_or(c),
            None => c,
        })
        .collect()
}

fn juz_name(n: u8) -> Option<String> {
    const ORDINALS: [&str; 30] = [
        "الأول",
        "الثاني",
        "الثالث",
        "الرابع",
        "الخامس",
        "السادس",
        "السابع",
        "الثامن",
        "التاسع",
        "العاشر",
        "الحادي عشر",
        "الثاني عشر",
        "الثالث عشر",
        "الرابع عشر",
        "الخامس عشر",
        "السادس عشر",
        "السابع عشر",
        "الثامن عشر",
        "التاسع عشر",
        "العشرون",
        "الحادي والعشرون",
        "الثاني والعشرون",
        "الثالث والعشرون",
        "الرابع والعشرون",
        "الخامس والعشرون",
        "السادس والعشرون",
        "السابع والعشرون",
        "الثامن والعشرون",
        "التاسع والعشرون",
        "الثلاثون",
    ];
    let ordinal = ORDINALS.get(usize::from(n.checked_sub(1)?))?;
    Some(format!("الجزء {ordinal}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_name_each_quarter_and_juz_starts() {
        let words = |n| quarter(Rub(n)).join(" ");
        assert_eq!(words(1), "الجزء ١");
        assert_eq!(words(2), "ربع الحزب ١");
        assert_eq!(words(3), "نصف الحزب ١");
        assert_eq!(words(4), "ثلاثة أرباع الحزب ١");
        assert_eq!(words(5), "الحزب ٢");
        assert_eq!(words(9), "الجزء ٢");
        assert_eq!(words(240), "ثلاثة أرباع الحزب ٦٠");
        assert_eq!(juz_name(3).as_deref(), Some("الجزء الثالث"));
        assert_eq!(juz_name(31), None);
        assert_eq!(arabic_digits(604), "٦٠٤");
    }
}
