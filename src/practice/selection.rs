use book::{Location, Surah, Verse};

pub struct Selection {
    pub surah: Surah,
    pub first: u16,
    pub last: u16,
    pub words: Vec<(usize, Location)>,
    /// The first word recited from memory. Tilawa can only be told where an
    /// ayah starts, so a restart inside an ayah keeps its earlier words on the
    /// page as a read-in. Reading them aloud lets Tilawa find the reciter at once.
    pub recall: Location,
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
        Self::from_word(
            words.iter().copied(),
            Location {
                surah: start.surah,
                ayah: start.ayah,
                word: 1,
            },
        )
    }
    pub fn from_word(
        words: impl Iterator<Item = (usize, Location)>,
        recall: Location,
    ) -> Option<Self> {
        let opening = Location { word: 1, ..recall };
        let words: Vec<_> = words
            .filter(|(_, at)| at.surah == recall.surah && *at >= opening)
            .collect();
        Some(Self {
            surah: recall.surah,
            first: words.first()?.1.ayah,
            last: words.last()?.1.ayah,
            words,
            recall,
        })
    }
    pub fn index(&self, at: Location) -> Option<usize> {
        self.words.binary_search_by_key(&at, |(_, loc)| *loc).ok()
    }
    /// A read-in word: shown from the start, never hidden or hinted.
    pub fn given(&self, at: Location) -> bool {
        at < self.recall && self.index(at).is_some()
    }
}
