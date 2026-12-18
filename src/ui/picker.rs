use super::*;
use rune::text_input;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Tab {
    Surahs,
    Juz,
    Rub,
}

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Self::Surahs => "Surahs",
            Self::Juz => "Juz",
            Self::Rub => "Rubʿ",
        }
    }

    fn arabic(self) -> &'static str {
        match self {
            Self::Surahs => "السور",
            Self::Juz => "الأجزاء",
            Self::Rub => "الأرباع",
        }
    }

    fn number(self, section: &Section) -> Option<u8> {
        match self {
            Self::Surahs => {
                (section.start.ayah == 1 || section.starts_juz()).then_some(section.start.surah.0)
            }
            Self::Juz => section.starts_juz().then_some(section.juz.0),
            Self::Rub => section.rub.map(|r| r.0),
        }
    }
}

// Normalize only the search key. The displayed words retain every Quranic sign.
fn normalize(value: &str) -> String {
    value
        .chars()
        .filter_map(|c| match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => Some('ا'),
            'ى' => Some('ي'),
            '٠'..='٩' => char::from_digit(u32::from(c) - u32::from('٠'), 10),
            '۰'..='۹' => char::from_digit(u32::from(c) - u32::from('۰'), 10),
            'ـ' | 'ً'..='ٟ' | 'ٰ' | 'ۖ'..='ۭ' => None,
            c if c.is_alphanumeric() => Some(c.to_ascii_lowercase()),
            _ => None,
        })
        .collect()
}

fn entry(section: &Section, chapter: &Chapter, number: u8, width: f32, lang: Language) -> El {
    let Section {
        page,
        start,
        opening,
        ..
    } = section;
    let (page, start) = (*page, *start);
    let name = lang.chapter(chapter);
    let subtitle = format!(
        "{} {} · {} {}",
        lang.pick("Ayah", "آية"),
        start.ayah,
        lang.pick("p.", "ص"),
        page.0
    );
    let size = if width < 350. { 14. } else { 16. };
    let preview = if width < 375. {
        opening
            .split_whitespace()
            .take(3)
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        opening.clone()
    };
    row()
        .key(format!("entry-{}-{}", start.surah.0, start.ayah))
        .role("button")
        .label(format!("{number}  {name}  {subtitle}  {opening}"))
        .h(62.)
        .w_full()
        .center_y()
        .gap(10.)
        .px(10.)
        .radius(13.)
        .fill(Color::srgb(0xfffefa))
        .child(
            el().size(34., 34.)
                .radius(17.)
                .center()
                .fill(Color::srgb(0xe9f1eb))
                .child(label(number.to_string(), 13., 600., PINE)),
        )
        .child(
            col()
                .grow(1.)
                .shrink()
                .gap(4.)
                .child(
                    row()
                        .center_y()
                        .w_full()
                        .child(label(name, lang.pick(size, 18.), 600., INK))
                        .child(el().grow(1.))
                        .child(label(subtitle, lang.pick(12., 14.), 400., MUTED)),
                )
                .child(
                    row()
                        .center_y()
                        .w_full()
                        .dir(rune::Direction::Rtl)
                        .child(label(preview, size, 400., PINE).lang("ar")),
                ),
        )
        .on_press(move |s: &mut Reader| s.open(page, Some(start)))
}

fn list(s: &Reader, width: f32, query: &str, lang: Language) -> El {
    let page = query.parse::<u16>().ok().filter(|n| (1..=604).contains(n));
    let items = s
        .sections
        .iter()
        .filter_map(|section| {
            let number = s.tab.number(section)?;
            let chapter = s.chapter(section.start.surah)?;
            (query.is_empty()
                || number.to_string() == query
                || [&chapter.name, &chapter.arabic, &section.opening]
                    .iter()
                    .any(|v| normalize(v).contains(query)))
            .then_some((section, chapter, number))
        })
        .collect::<Vec<_>>();
    let rows = col().w_full().gap(5.);
    let rows = if let Some(n) = page {
        rows.child(
            button(
                "jump",
                &format!("{} {n}", lang.pick("Open page", "افتح الصفحة")),
                move |s| s.open(Page(n), None),
            )
            .w_full()
            .fill(Color::srgb(0xe1ece4)),
        )
    } else if items.is_empty() {
        rows.child(el().h(90.).w_full().center().child(label(
            lang.pick("No matches", "لا توجد نتائج"),
            16.,
            500.,
            MUTED,
        )))
    } else {
        rows
    };
    items
        .chunk_by(|a, b| a.0.juz == b.0.juz)
        .fold(rows, |rows, group| {
            let rows = match (s.tab, group.first()) {
                (Tab::Surahs | Tab::Rub, Some((section, _, _))) => rows.child(
                    row()
                        .h(30.)
                        .gap(12.)
                        .center_y()
                        .px(4.)
                        .w_full()
                        .child(label(
                            format!("{} {}", lang.pick("JUZ", "الجزء"), section.juz.0),
                            lang.pick(12., 14.),
                            700.,
                            PINE,
                        ))
                        .child(el().h(1.).grow(1.).fill(Color::srgb(0xdde2d7))),
                ),
                _ => rows,
            };
            group.iter().fold(rows, |rows, (section, c, n)| {
                rows.child(entry(section, c, *n, width, lang))
            })
        })
}

pub(super) fn picker(s: &Reader, width: f32, lang: Language) -> El {
    let query = normalize(&s.query.text);
    let search = text_input(&s.query, TextStyle::new(14., 400.))
        .key("query")
        .label(lang.pick(
            "Search by name, opening words, number or page",
            "بحث بالاسم أو أول الكلمات أو الرقم أو الصفحة",
        ))
        .placeholder(
            lang.pick(
                "Name, opening words or page",
                "اسم السورة أو مطلع الآية أو الصفحة",
            ),
            Color::srgb(MUTED),
        )
        .h(50.)
        .padding(12.)
        .grow(1.)
        .shrink()
        .radius(15.)
        .fill(Color::WHITE)
        .color(Color::srgb(INK))
        .on_edit(|s: &mut Reader| &mut s.query);
    let bar = row().center_y().gap(6.).w_full().child(search);
    let bar = if s.query.text.is_empty() {
        bar
    } else {
        bar.child(
            button("clear", "×", |s| s.query.clear())
                .w(40.)
                .label(lang.pick("Clear search", "مسح البحث")),
        )
    };
    let tabs = [Tab::Surahs, Tab::Juz, Tab::Rub].into_iter().fold(
        row()
            .w_full()
            .gap(4.)
            .padding(4.)
            .radius(16.)
            .fill(Color::srgb(0xe5ede6)),
        |tabs, tab| {
            let active = tab == s.tab;
            let title = lang.pick(tab.title(), tab.arabic());
            tabs.child(
                el().key(tab.title())
                    .role("button")
                    .label(title)
                    .grow(1.)
                    .h(44.)
                    .radius(13.)
                    .center()
                    .fill(Color::srgb(if active { PINE } else { 0xe5ede6 }))
                    .child(label(
                        title,
                        lang.pick(14., 16.),
                        600.,
                        if active { 0xffffff } else { PINE },
                    ))
                    .on_press(move |s: &mut Reader| s.tab = tab),
            )
        },
    );
    let selection = &s.page.selection;
    let name = s
        .chapter(selection.surah)
        .map_or(lang.pick("Mushaf", "المصحف"), |c| lang.chapter(c));
    let resume = format!("{name}  {}:{}", selection.surah.0, selection.first);
    let header =
        row()
            .center_y()
            .w_full()
            .px(5.)
            .child(label(lang.pick("Hifz", "حفظ"), 20., 700., PINE));
    #[cfg(target_arch = "wasm32")]
    let update = s.update_ready;
    #[cfg(not(target_arch = "wasm32"))]
    let update = s.updates.available();
    let (en, ar) = if update {
        ("Update", "تحديث")
    } else {
        ("Settings", "الإعدادات")
    };
    let header = header.child(el().w(10.)).child(
        button("settings", lang.pick(en, ar), |_s| {
            #[cfg(target_arch = "wasm32")]
            crate::web::open_settings();
            #[cfg(not(target_arch = "wasm32"))]
            {
                _s.screen = Screen::Settings;
            }
        })
        .w(82.)
        .h(44.)
        .fill(Color::srgb(if update { 0xf6dfb0 } else { 0xe5ede6 })),
    );
    let header = header.child(el().grow(1.)).child(
        col()
            .key("resume")
            .role("button")
            .label(lang.pick(
                format!(
                    "Continue {name}, page {}, ayah {}",
                    s.page.number.0, selection.first
                ),
                format!(
                    "تابع من سورة {name} صفحة {}، آية {}",
                    s.page.number.0, selection.first
                ),
            ))
            .h(48.)
            .center()
            .gap(2.)
            .child(label(
                format!(
                    "{} {}",
                    lang.pick("Continue on page", "تابع من صفحة"),
                    s.page.number.0
                ),
                lang.pick(12., 14.),
                500.,
                MUTED,
            ))
            .child(label(
                resume,
                if width < 360. { 11. } else { 13. },
                600.,
                PINE,
            ))
            .on_press(|s: &mut Reader| {
                s.query.clear();
                s.screen = Screen::Reader;
            }),
    );
    col()
        .w_full()
        .h_full()
        .gap(10.)
        .pt(if cfg!(target_os = "macos") { 22. } else { 0. })
        .child(header)
        .child(tabs)
        .child(
            col()
                .key(format!("list-{}-{query}", s.tab.title()))
                .w_full()
                .grow(1.)
                .shrink()
                .scroll(ScrollSpec::default())
                .child(list(s, width, &query, lang)),
        )
        .child(bar)
}
