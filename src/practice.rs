//! A recitation take: its lifecycle, Tilawa's decoded events, and what the reader has revealed.
mod events;
mod progress;
mod selection;
#[cfg(test)]
mod tests;

use book::{Location, Page, Verse};
pub use events::*;
pub use progress::Progress;
use rune_time::{Duration, Instant};
pub use selection::{Passage, Selection};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Take {
    Ready,
    Preparing,
    Loading,
    Listening(Instant, Tracking, Meter),
    Finishing(AfterStop),
    Review,
    Denied,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AfterStop {
    Review,
    Turn(Page),
    /// Turned while listening: open the page and keep listening there.
    Continue(Page),
    /// Start over at this ayah.
    Restart(Verse),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tracking {
    Waiting,
    Update(Place, Duration),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Finding,
    Ambiguous,
    Elsewhere(Location),
    Following,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Meter {
    Starting,
    QuietSince(Instant),
    /// Quiet for 2 s. Before Tilawa finds the reciter, the mic may be too quiet.
    Low(Instant),
    /// Quiet for 4 s. A reciter Tilawa is following is probably stuck.
    Silent,
    Signal(usize),
}

impl Meter {
    fn sample(self, rms: f32, now: Instant) -> Self {
        // Roughly -50 dBFS. A short pause between words should only lower the bars.
        let bars = [0.003, 0.01, 0.03, 0.1, 0.3]
            .into_iter()
            .filter(|&min| rms >= min)
            .count();
        if bars > 0 {
            return Self::Signal(bars);
        }
        match self {
            Self::Starting | Self::Signal(_) => Self::QuietSince(now),
            Self::QuietSince(start) | Self::Low(start)
                if now.duration_since(start) >= Duration::from_secs(4) =>
            {
                Self::Silent
            }
            Self::QuietSince(start) if now.duration_since(start) >= Duration::from_secs(2) => {
                Self::Low(start)
            }
            Self::QuietSince(_) | Self::Low(_) | Self::Silent => self,
        }
    }
}

impl Take {
    pub fn active(self) -> bool {
        matches!(
            self,
            Self::Preparing | Self::Loading | Self::Listening(..) | Self::Finishing(_)
        )
    }
}

/// What a take marks besides wrong, missing and added words.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Checks {
    Words,
    /// Also vowels, letters that sound alike, and shadda.
    Letters,
    /// Also madd, ghunna, qalqalah and tafkheem.
    Tajweed,
}

impl Checks {
    pub const ALL: [Self; 3] = [Self::Words, Self::Letters, Self::Tajweed];
    /// The name hosts use for it, the same in Kotlin.
    pub fn name(self) -> &'static str {
        match self {
            Self::Words => "Words",
            Self::Letters => "Letters",
            Self::Tajweed => "Tajweed",
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Display {
    Read,
    Recall,
}
#[derive(Clone, Copy)]
pub enum Hint {
    Word,
    Line,
    Ayah,
}
