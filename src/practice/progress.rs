use super::*;
use book::Location;
use rune_time::{Duration, Instant};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::ControlFlow,
};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Phase {
    #[default]
    Live,
    /// The take ended: every recited word shows, including those after a skip.
    Review,
}

/// What the reciter has said of the selection, and what the page may show of it.
#[derive(Default, PartialEq, Debug, Clone)]
pub struct Progress {
    /// Words said and moved past.
    recited: BTreeSet<Location>,
    /// The word being said. Tilawa reports a word from its first sound, so it
    /// shows only once the next word starts or the take ends.
    saying: Option<Location>,
    /// Open wrong- and extra-word suspicions. Their words wait for Tilawa's verdict.
    suspected: BTreeMap<String, Location>,
    /// Words the reciter corrected on their own.
    corrected: BTreeSet<Location>,
    pub hints: BTreeSet<Location>,
    pub marks: BTreeMap<String, (Location, Correction)>,
    pub expanded: Option<Location>,
    phase: Phase,
}

impl Progress {
    /// Whether the page shows this word as recited. While live, the page fills
    /// in reading order: words recited after a skipped passage wait until the
    /// reciter goes back or stops, so nothing flashes up and hides again.
    pub fn shown(&self, sel: &Selection, at: Location) -> bool {
        self.recited.contains(&at)
            && !self.suspected.values().any(|loc| *loc == at)
            && (self.phase == Phase::Review || self.frontier(sel).is_none_or(|end| at < end))
    }
    /// The first recited word after a skip, if any. A skip is a run of two or more
    /// unsaid words, or one Tilawa reported. Tilawa takes a few words to report
    /// one, and a single missed word is outlined instead of holding the page.
    fn frontier(&self, sel: &Selection) -> Option<Location> {
        let skip = Correction::Check(Mistake::SkippedPassage);
        // The unsaid run since the last said word: its length, and whether Tilawa
        // flagged it. None until the first said word, where the reciter began.
        let gap = sel
            .words
            .iter()
            .map(|(_, at)| *at)
            .filter(|at| *at >= sel.recall)
            .try_fold(None, |run: Option<(usize, bool)>, at| {
                let said = self.recited.contains(&at) || self.hints.contains(&at);
                match (said, run) {
                    (true, Some((n, flagged))) if n >= 2 || flagged => ControlFlow::Break(at),
                    (true, _) => ControlFlow::Continue(Some((0, false))),
                    (false, None) => ControlFlow::Continue(None),
                    (false, Some((n, flagged))) => {
                        ControlFlow::Continue(Some((n + 1, flagged || self.mark(at) == Some(skip))))
                    }
                }
            });
        match gap {
            ControlFlow::Break(at) => Some(at),
            ControlFlow::Continue(_) => None,
        }
    }
    /// A word inside an omission or skipped passage, up to where the reciter resumed.
    pub fn missing(&self, at: Location) -> bool {
        !self.hints.contains(&at)
            && self.marks.values().any(|(loc, correction)| {
                correction.slip() == Slip::Missing
                    && *loc <= at
                    && self.recited.range(*loc..=at).next().is_none()
            })
    }
    /// A self-correction, marked only once the take ends.
    pub fn corrected(&self, at: Location) -> bool {
        self.phase == Phase::Review && self.corrected.contains(&at)
    }
    pub fn shown_count(&self, sel: &Selection) -> usize {
        sel.words
            .iter()
            .filter(|(_, at)| *at >= sel.recall && self.shown(sel, *at))
            .count()
    }
    pub fn mark(&self, at: Location) -> Option<Correction> {
        self.marks
            .values()
            .find(|(loc, _)| *loc == at)
            .map(|(_, correction)| *correction)
    }
    pub fn mistaken(&self, at: Location) -> bool {
        self.mark(at).is_some()
    }
    pub fn details(&self) -> Option<(Location, Correction)> {
        let at = self.expanded?;
        Some((at, self.mark(at)?))
    }
    /// Opens a correction. A wrong or missing word is revealed by opening it.
    pub fn inspect(&mut self, at: Location) {
        if self
            .mark(at)
            .is_some_and(|c| matches!(c.slip(), Slip::Wrong | Slip::Missing))
        {
            self.hints.insert(at);
        }
        self.expanded = (self.expanded != Some(at) && self.mistaken(at)).then_some(at);
    }
    // A skip can be reported after a provisional lock on its first word.
    // Keep that word eligible even when it is already painted red.
    pub fn remaining(&self, sel: &Selection) -> impl Iterator<Item = (usize, Location)> {
        sel.words.iter().copied().filter(|(_, at)| {
            *at >= sel.recall
                && !self.hints.contains(at)
                && ((!self.recited.contains(at) && !self.mistaken(*at))
                    || self.mark(*at).is_some_and(|c| c.slip() == Slip::Missing))
        })
    }
    pub fn reveal(&mut self, sel: &Selection, hint: Hint) -> bool {
        let mut rest = self.remaining(sel).peekable();
        let Some(&(line, first)) = rest.peek() else {
            return false;
        };
        let revealed = rest
            .take_while(|(l, at)| match hint {
                Hint::Word => *at == first,
                Hint::Line => *l == line,
                Hint::Ayah => at.ayah == first.ayah,
            })
            .map(|(_, at)| at)
            .collect::<Vec<_>>();
        self.hints.extend(revealed);
        true
    }
    // A relocation skips words: only the locked run itself counts as recited,
    // and the word it ends in is still being said.
    fn follow(&mut self, sel: &Selection, hit: &Candidate) {
        let Span { start, .. } = hit.span;
        self.recited.extend(
            sel.words
                .iter()
                .map(|(_, loc)| *loc)
                .filter(|loc| (start..hit.word).contains(loc) && *loc >= sel.recall),
        );
        self.saying = Some(hit.word);
    }
    fn settle(&mut self) {
        self.recited.extend(self.saying.take());
        self.suspected.clear();
        self.phase = Phase::Review;
    }
    fn check(&mut self, sel: &Selection, verdict: Verdict) {
        let correction = verdict.correction();
        let Verdict {
            id,
            state,
            location,
            confidence,
            due,
            ..
        } = verdict;
        let slip = correction.slip();
        let ours = location >= sel.recall && sel.index(location).is_some();
        if matches!(state, Check::Suspected) && !due && matches!(slip, Slip::Wrong | Slip::Extra) {
            self.suspected.insert(id.clone(), location);
        } else {
            self.suspected.remove(&id);
        }
        if matches!(state, Check::Resolved) && ours && slip != Slip::Sound {
            self.corrected.insert(location);
        }
        // Use Tilawa's checker threshold, never its position score. A due
        // omission remains eligible for hints while the reader catches up.
        let show = match state {
            Check::Confirmed => confidence >= 0.6,
            Check::Suspected => due,
            Check::Resolved | Check::Uncertain => false,
        };
        if show && ours {
            self.marks.insert(id, (location, correction));
        } else {
            self.marks.remove(&id);
        }
        self.expanded = self.expanded.filter(|&at| self.mistaken(at));
    }
    pub fn receive(&mut self, take: Take, sel: &Selection, event: Event, now: Instant) -> Take {
        use Event::*;
        match (take, event) {
            (Take::Preparing, Loading) => Take::Loading,
            (Take::Loading, Starting) => Take::Preparing,
            (Take::Preparing, Listening) => {
                Take::Listening(now, Tracking::Waiting, Meter::Starting)
            }
            (Take::Listening(start, tracking, meter), Level { rms }) => {
                Take::Listening(start, tracking, meter.sample(rms, now))
            }
            (
                Take::Ready
                | Take::Preparing
                | Take::Loading
                | Take::Finishing(_)
                | Take::Review
                | Take::Denied
                | Take::Failed,
                Level { .. },
            ) => take,
            (Take::Finishing(_), Loading | Starting | Listening) => take,
            (_, Finished) => {
                self.settle();
                Take::Review
            }
            (_, Denied) => Take::Denied,
            (_, Failed) => Take::Failed,
            (
                Take::Listening(..) | Take::Finishing(_),
                Position {
                    audio_ms,
                    state,
                    observed,
                    withdrawn,
                },
            ) => {
                let place = match (state, observed.first()) {
                    (Lock::Locked, Some(hit)) if sel.index(hit.word).is_none() => {
                        Place::Elsewhere(hit.word)
                    }
                    (Lock::Locked, Some(hit)) => {
                        self.follow(sel, hit);
                        Place::Following
                    }
                    (Lock::Ambiguous, _) => Place::Ambiguous,
                    (Lock::Searching, _) | (Lock::Locked, None) => Place::Finding,
                };
                self.recited.retain(|at| !withdrawn.contains(at));
                self.saying = self.saying.filter(|at| !withdrawn.contains(at));
                let Take::Listening(started, _, meter) = take else {
                    return take;
                };
                // Sample only when Tilawa reports a position. Counting time since
                // the last word would classify a pause in recitation as device lag.
                let delay = now
                    .duration_since(started)
                    .saturating_sub(Duration::from_millis(audio_ms));
                Take::Listening(started, Tracking::Update(place, delay), meter)
            }
            (Take::Listening(..) | Take::Finishing(_), Checker(verdict)) => {
                self.check(sel, verdict);
                take
            }
            (
                Take::Ready
                | Take::Preparing
                | Take::Loading
                | Take::Review
                | Take::Denied
                | Take::Failed,
                Position { .. } | Checker(_),
            )
            | (_, Other) => take,
            (
                Take::Ready | Take::Listening(..) | Take::Review | Take::Denied | Take::Failed,
                Loading | Starting | Listening,
            )
            | (Take::Loading, Loading | Listening)
            | (Take::Preparing, Starting) => Take::Failed,
        }
    }
}
