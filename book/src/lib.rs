//! The format written by xtask and read by the offline reader.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq, Ord, PartialOrd)]
pub struct Surah(pub u8);

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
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
