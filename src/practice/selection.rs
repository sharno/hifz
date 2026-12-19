use book::{Location, Surah, Verse};

/// The ayahs of one surah on a page that a take recites, from where the reader
/// starts to the page's end. A take always starts at an ayah's first word:
/// Tilawa is told where an ayah starts, and the page shows the same start.
pub struct Selection {
    pub surah: Surah,
    pub first: u16,
    pub last: u16,
    pub words: Vec<(usize, Location)>,
}

/// The ayahs Tilawa listens for in one take.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Passage {
    pub surah: Surah,
    pub first: u16,
    pub last: u16,
}

impl Selection {
    pub fn new(words: &[(usize, Location)], preferred: Option<Verse>) -> Option<Self> {
        let start = preferred
            .filter(|v| {
                words
                    .iter()
                    .any(|(_, at)| at.surah == v.surah && at.ayah >= v.ayah)
            })
            .unwrap_or(Verse::first(words.first()?.1.surah));
        Self::from_verse(words.iter().copied(), start)
    }
    /// The selection from `start` to the page's end.
    pub fn from_verse(
        words: impl Iterator<Item = (usize, Location)>,
        start: Verse,
    ) -> Option<Self> {
        let words: Vec<_> = words
            .filter(|(_, at)| at.surah == start.surah && at.ayah >= start.ayah)
            .collect();
        Some(Self {
            surah: start.surah,
            first: words.first()?.1.ayah,
            last: words.last()?.1.ayah,
            words,
        })
    }
    pub fn index(&self, at: Location) -> Option<usize> {
        self.words.binary_search_by_key(&at, |(_, loc)| *loc).ok()
    }
    /// Where the selection starts: the first word recited from memory.
    pub fn start(&self) -> Option<Location> {
        self.words.first().map(|(_, at)| *at)
    }
    pub fn verse(&self) -> Verse {
        Verse {
            surah: self.surah,
            ayah: self.first,
        }
    }
}
