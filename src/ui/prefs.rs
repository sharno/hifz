//! Choices kept between launches, one small file each in the config directory.
use crate::page::PageStyle;
use anyhow::{Context, Result};

fn dirs() -> Option<rune::dirs::AppDirs> {
    rune::dirs::AppDirs::new("com.sharno.hifz")
}

pub(super) fn load(name: &str) -> Option<String> {
    std::fs::read_to_string(dirs()?.config().join(name)).ok()
}

pub(super) fn save(name: &str, value: &str) -> Result<()> {
    let dirs = dirs().context("Missing config directory")?;
    std::fs::create_dir_all(dirs.config())?;
    std::fs::write(dirs.config().join(name), value)?;
    Ok(())
}

impl PageStyle {
    /// Full pages need room: they go on windows at least this wide on their
    /// short side, which tablets are and phones aren't.
    const WIDE: f32 = 600.;

    pub(super) fn parse(code: &str) -> Option<Self> {
        match code {
            "full" => Some(Self::Full),
            "compact" => Some(Self::Compact),
            _ => None,
        }
    }

    pub(super) fn code(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Compact => "compact",
        }
    }

    /// The chosen style, or the window's default when none was chosen.
    pub(super) fn resolve(choice: Option<Self>, (width, height): (f32, f32)) -> Self {
        choice.unwrap_or(if width.min(height) >= Self::WIDE {
            Self::Full
        } else {
            Self::Compact
        })
    }

    pub(super) fn saved() -> Option<Self> {
        Self::parse(&load("page-style")?)
    }

    pub(super) fn save(self) -> Result<()> {
        save("page-style", self.code())
    }
}

impl crate::practice::Checks {
    /// Words and letters: tajweed marks are for reciters who ask for them.
    pub(super) const DEFAULT: Self = Self::Letters;

    pub(super) fn saved() -> Self {
        load("checks")
            .and_then(|name| Self::parse(&name))
            .unwrap_or(Self::DEFAULT)
    }

    pub(super) fn save(self) -> Result<()> {
        save("checks", self.name())
    }
}
