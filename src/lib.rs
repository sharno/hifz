mod page;
pub mod practice;
pub mod ui;
use anyhow::Result;
use book::{Page, Surah};
use practice::Selection;

pub trait Host {
    fn read(&self, path: &str) -> Result<Vec<u8>>;
    fn save(&self, page: Page, surah: Surah) -> Result<()>;
    fn microphone(&self) -> Option<&dyn Microphone>;
}

pub trait Microphone {
    fn begin(&self, selection: &Selection) -> Result<()>;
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
    fn save(&self, _: Page, _: Surah) -> Result<()> {
        Ok(())
    }
    fn microphone(&self) -> Option<&dyn Microphone> {
        None
    }
}

#[cfg(not(target_os = "android"))]
pub fn preview() -> Result<()> {
    ui::app(Box::new(Local), Page(1), Surah(1))?.run();
    Ok(())
}

#[cfg(target_os = "android")]
mod android;

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;
    #[test]
    fn every_page_and_opening() -> Result<()> {
        let chapters: Vec<book::Chapter> = serde_json::from_slice(&Local.read("chapters.json")?)?;
        assert_eq!(chapters.len(), 114);
        let mut count = 0;
        for n in 1..=604 {
            let page = page::Sheet::load(&Local, Page(n), None, practice::Display::Read)
                .with_context(|| format!("page {n}"))?;
            count += page.rows.iter().map(page::Row::word_count).sum::<usize>();
            for chapter in chapters.iter().filter(|c| c.page.0 == n) {
                let sheet = page::Sheet::load(
                    &Local,
                    Page(n),
                    Some(chapter.number),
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
