use book::Chapter;
use rune::Direction;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Language {
    English,
    Arabic,
}

impl Language {
    pub(crate) fn parse(code: &str) -> Option<Self> {
        match code {
            "en" => Some(Self::English),
            "ar" => Some(Self::Arabic),
            _ => None,
        }
    }

    pub(super) fn system(locale: Option<&str>) -> Self {
        match locale.and_then(|s| s.split(['-', '_']).next()) {
            Some(tag) if tag.eq_ignore_ascii_case("ar") => Self::Arabic,
            _ => Self::English,
        }
    }

    pub(super) fn pick<T>(self, english: T, arabic: T) -> T {
        match self {
            Self::English => english,
            Self::Arabic => arabic,
        }
    }

    pub(super) fn code(self) -> &'static str {
        self.pick("en", "ar")
    }

    pub(super) fn direction(self) -> Direction {
        self.pick(Direction::Ltr, Direction::Rtl)
    }

    pub(super) fn chapter(self, chapter: &Chapter) -> &str {
        self.pick(&chapter.name, &chapter.arabic)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn saved() -> Option<Self> {
        let dirs = rune::dirs::AppDirs::new("com.sharno.hifz")?;
        Self::parse(&std::fs::read_to_string(dirs.config().join("language")).ok()?)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn save(self) -> anyhow::Result<()> {
        use anyhow::Context;
        let dirs =
            rune::dirs::AppDirs::new("com.sharno.hifz").context("Missing config directory")?;
        std::fs::create_dir_all(dirs.config())?;
        std::fs::write(dirs.config().join("language"), self.code())?;
        Ok(())
    }
}
