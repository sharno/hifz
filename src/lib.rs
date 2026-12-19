mod page;
pub mod practice;
pub mod ui;
pub mod update;
use anyhow::Result;
use book::{Page, Surah, Verse};
use practice::{Checks, Passage};

pub trait Host {
    fn read(&self, path: &str) -> Result<Vec<u8>>;
    fn save(&self, page: Page, verse: Verse) -> Result<()>;
    fn microphone(&self) -> Option<&dyn Microphone>;
    /// Puts verified updates in place, when this build can replace itself.
    fn installer(&self) -> Option<&dyn update::Installer>;
}

pub trait Microphone {
    fn begin(&self, passage: Passage, checks: Checks) -> Result<()>;
    fn stop(&self) -> Result<()>;
}

#[cfg(not(target_os = "android"))]
struct Local;
#[cfg(not(target_os = "android"))]
impl Host for Local {
    fn read(&self, path: &str) -> Result<Vec<u8>> {
        Ok(std::fs::read(
            std::path::Path::new("build/generated/book").join(path),
        )?)
    }
    fn save(&self, _: Page, _: Verse) -> Result<()> {
        Ok(())
    }
    fn microphone(&self) -> Option<&dyn Microphone> {
        None
    }
    fn installer(&self) -> Option<&dyn update::Installer> {
        None
    }
}

#[cfg(not(target_os = "android"))]
pub fn preview() -> Result<()> {
    ui::app(Box::new(Local), Page(1), Verse::first(Surah(1)))?.run();
    Ok(())
}

#[cfg(target_os = "android")]
mod android;

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;
    #[test]
    fn every_menu_opening_matches_the_printed_page() -> Result<()> {
        use book::{Line, Section, Token};
        let sections: Vec<Section> = serde_json::from_slice(&Local.read("sections.json")?)?;
        assert_eq!(sections.iter().filter(|s| s.starts_juz()).count(), 30);
        assert_eq!(sections.iter().filter(|s| s.start.ayah == 1).count(), 114);
        assert!(
            sections
                .iter()
                .filter_map(|s| s.rub.map(|r| r.0))
                .eq(1..=240)
        );
        for section in sections {
            let lines: Vec<Line> =
                serde_json::from_slice(&Local.read(&format!("pages/{}.json", section.page.0))?)?;
            let words = lines
                .into_iter()
                .flat_map(|line| match line {
                    Line::Text(tokens) => tokens,
                    Line::Heading(_) | Line::Basmala(_) => Vec::new(),
                })
                .filter_map(|token| match token {
                    Token::Word { at, text, .. }
                        if at.surah == section.start.surah && at.ayah == section.start.ayah =>
                    {
                        Some((at.word, text))
                    }
                    Token::Word { .. } | Token::Marker(_) => None,
                })
                .take(4)
                .collect::<Vec<_>>();
            assert_eq!(words.first().map(|w| w.0), Some(1), "{:?}", section.start);
            assert!(
                section
                    .opening
                    .starts_with(&words.into_iter().map(|w| w.1).collect::<Vec<_>>().join(" "))
            );
        }
        Ok(())
    }
    #[test]
    fn every_page_and_opening() -> Result<()> {
        let chapters: Vec<book::Chapter> = serde_json::from_slice(&Local.read("chapters.json")?)?;
        assert_eq!(chapters.len(), 114);
        let glyphs = book::glyphs::Glyphs::open(&Local.read("glyphs/shared.bin")?)?;
        let decor = page::Decor::open(&Local)?;
        let mut count = 0;
        for n in 1..=604 {
            let page = page::Sheet::load(
                &Local,
                &glyphs,
                &decor,
                Page(n),
                None,
                practice::Display::Read,
            )
            .with_context(|| format!("page {n}"))?;
            count += page.rows.iter().map(page::Row::word_count).sum::<usize>();
            // The ornament frames are drawn for exactly these line counts.
            assert_eq!(
                page.rows.len(),
                if page.opening() { 8 } else { 15 },
                "page {n}"
            );
            for chapter in chapters.iter().filter(|c| c.page.0 == n) {
                let sheet = page::Sheet::load(
                    &Local,
                    &glyphs,
                    &decor,
                    Page(n),
                    Some(Verse::first(chapter.number)),
                    practice::Display::Recall,
                )?;
                assert_eq!(sheet.selection.surah, chapter.number);
                assert_eq!(sheet.selection.first, 1);
            }
        }
        assert_eq!(count, 77433);
        Ok(())
    }
}
