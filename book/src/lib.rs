//! The format written by xtask and read by the offline reader.
pub mod glyphs;
pub mod ornaments;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq, Ord, PartialOrd)]
pub struct Surah(pub u8);

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq, Ord, PartialOrd)]
pub struct Page(pub u16);

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq, Ord, PartialOrd)]
pub struct Location {
    pub surah: Surah,
    pub ayah: u16,
    pub word: u16,
}

#[derive(Deserialize, Serialize)]
pub struct Chapter {
    pub number: Surah,
    pub page: Page,
    pub arabic: String,
    pub name: String,
}

#[derive(Deserialize, Serialize)]
pub enum Line {
    Heading(Surah),
    Basmala(String),
    Text(Vec<Token>),
}

#[derive(Deserialize, Serialize)]
pub enum Token {
    Word {
        glyphs: String,
        at: Location,
        text: String,
    },
    Marker(char),
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq, Ord, PartialOrd)]
pub struct Verse {
    pub surah: Surah,
    pub ayah: u16,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct Juz(pub u8);
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct Rub(pub u8);

#[derive(Deserialize, Serialize)]
pub struct Section {
    pub start: Verse,
    pub page: Page,
    pub opening: String,
    pub juz: Juz,
    pub rub: Option<Rub>,
}

impl Section {
    pub fn starts_juz(&self) -> bool {
        self.rub.is_some_and(|r| r.0 % 8 == 1)
    }
}

impl Verse {
    pub fn first(surah: Surah) -> Self {
        Self { surah, ayah: 1 }
    }
}
