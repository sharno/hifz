use super::*;
use book::Location;
use rune_time::{Duration, Instant};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::ControlFlow,
};

/// How long Tilawa stays on a word before it shows. Tilawa reports a word a few
/// hundred milliseconds into it, so this is about when a short word ends.
/// Waiting for the next word instead hid the last word through every pause.
const DWELL: Duration = Duration::from_millis(400);

/// The word Tilawa is on. Tilawa reports a word from its first sound.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Saying {
    /// Tilawa reached the word at this time.
    Started(Location, Instant),
    /// Tilawa stayed on it for `DWELL`, so it shows. It counts as recited only
    /// once the next lock covers it or the take ends: Tilawa sometimes locks on
    /// a word briefly before noticing the reciter skipped past it.
    Ripe(Location),
}

impl Saying {
    fn at(self) -> Location {
        match self {
            Self::Started(at, _) | Self::Ripe(at) => at,
        }
    }
}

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
    /// Which take of the page this is, from 0. Tilawa numbers its verdicts per
    /// take, so marks kept from an earlier take are keyed apart from new ones.
    take: u32,
    /// Words shown when an earlier take of this page ended. They stay shown.
    kept: BTreeSet<Location>,
    /// Words said and moved past.
    recited: BTreeSet<Location>,
    saying: Option<Saying>,
    /// Open wrong- and extra-word suspicions. Their words wait for Tilawa's verdict.
    suspected: BTreeMap<String, Location>,
    /// Words the reciter corrected on their own.
    corrected: BTreeSet<Location>,
    pub hints: BTreeSet<Location>,
    pub marks: BTreeMap<(u32, String), (Location, Correction)>,
    /// The key of the newest mark. It names nothing once that mark is withdrawn.
    newest: Option<(u32, String)>,
    pub expanded: Option<Location>,
    phase: Phase,
}

impl Progress {
    /// Whether the page shows this word as recited. While live, the page fills
    /// in reading order: words recited after a skipped passage stay hidden. They
    /// show if the reciter stops there, and are dropped if they go back.
    pub fn shown(&self, sel: &Selection, at: Location) -> bool {
        self.kept.contains(&at) || self.reached(sel, at)
    }
    /// Whether this take shows the word: the reciter said it now, not in an
    /// earlier take.
    pub fn reached(&self, sel: &Selection, at: Location) -> bool {
        self.said(at)
            && !self.suspected.values().any(|loc| *loc == at)
            && (self.phase == Phase::Review || self.frontier(sel).is_none_or(|end| at < end))
    }
    /// The take ended, and its words show as they were heard.
    pub fn settled(&self) -> bool {
        self.phase == Phase::Review
    }
    /// The progress a new take of this page starts from. What already shows
    /// stays shown, with its marks, and the take continues with what is left.
    /// A page with nothing left starts over.
    pub fn resume(&self, sel: &Selection) -> Self {
        if *self == Self::default() || self.remaining(sel).next().is_none() {
            return Self::default();
        }
        Self {
            take: self.take + 1,
            kept: sel
                .words
                .iter()
                .map(|(_, at)| *at)
                .filter(|at| self.shown(sel, *at))
                .collect(),
            corrected: self.corrected.clone(),
            hints: self.hints.clone(),
            marks: self.marks.clone(),
            ..Self::default()
        }
    }
    /// The ayahs to listen for: from the first word left to the selection's end.
    pub fn passage(&self, sel: &Selection) -> Passage {
        Passage {
            surah: sel.surah,
            first: self
                .remaining(sel)
                .next()
                .map_or(sel.first, |(_, at)| at.ayah),
            last: sel.last,
        }
    }
    fn said(&self, at: Location) -> bool {
        self.recited.contains(&at) || self.saying == Some(Saying::Ripe(at))
    }
    /// The first recited word after a skip, if any. A skip is a run of two or more
    /// unsaid words, or one Tilawa reported. Tilawa takes a few words to report
    /// one, and a single missed word is outlined instead of holding the page.
    fn frontier(&self, sel: &Selection) -> Option<Location> {
        let skip = Correction::Check(Mistake::SkippedPassage);
        // The unsaid run since the last said word: its length, and whether Tilawa
        // flagged it. None until the first said word, where the reciter began.
        let gap =
            sel.words
                .iter()
                .map(|(_, at)| *at)
                .try_fold(None, |run: Option<(usize, bool)>, at| {
                    let said = self.said(at) || self.hints.contains(&at) || self.kept.contains(&at);
                    match (said, run) {
                        (true, Some((n, flagged))) if n >= 2 || flagged => ControlFlow::Break(at),
                        (true, _) => ControlFlow::Continue(Some((0, false))),
                        (false, None) => ControlFlow::Continue(None),
                        (false, Some((n, flagged))) => ControlFlow::Continue(Some((
                            n + 1,
                            flagged || self.mark(at) == Some(skip),
                        ))),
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
                    && self.kept.range(*loc..=at).next().is_none()
            })
    }
    /// A word the reciter said right after a mistake on it.
    pub fn corrected(&self, at: Location) -> bool {
        self.corrected.contains(&at)
    }
    /// The word Tilawa follows the reciter on, while the take is live. On a
    /// repeat it marks a word that already shows.
    pub fn following(&self) -> Option<Location> {
        match self.phase {
            Phase::Live => self.saying.map(Saying::at),
            Phase::Review => None,
        }
    }
    pub fn shown_count(&self, sel: &Selection) -> usize {
        sel.words
            .iter()
            .filter(|(_, at)| self.shown(sel, *at))
            .count()
    }
    pub fn mark(&self, at: Location) -> Option<Correction> {
        self.marks
            .values()
            .find(|(loc, _)| *loc == at)
            .map(|(_, correction)| *correction)
    }
    /// The mark to report while the take is live: an open skipped passage,
    /// which the reciter must go back to, else the newest mark while the
    /// reciter is still near it. An older mark stays on the page, not here.
    pub fn live_mark(&self) -> Option<(Location, Correction)> {
        let skip = Correction::Check(Mistake::SkippedPassage);
        let skipped = self.marks.values().find(|(_, c)| *c == skip);
        let newest = self
            .newest
            .as_ref()
            .and_then(|key| self.marks.get(key))
            .filter(|(at, _)| self.near(*at));
        skipped.or(newest).copied()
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
            !self.hints.contains(at)
                && !self.kept.contains(at)
                && ((!self.said(*at) && !self.mistaken(*at))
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
    /// Whether a lock on `at` stays with the reciter: once Tilawa follows them,
    /// it may move within the ayah they are on and the ones either side. A
    /// farther lock is a look-alike elsewhere in the passage, so it is ignored.
    fn near(&self, at: Location) -> bool {
        self.saying
            .is_none_or(|saying| saying.at().ayah.abs_diff(at.ayah) <= 1)
    }
    // A relocation skips words: only the locked run itself counts as recited,
    // and the word it ends in is still being said.
    fn follow(&mut self, sel: &Selection, hit: &Candidate, now: Instant) {
        let Span { start, .. } = hit.span;
        // Tilawa never takes back a pronunciation mark, so one clears when Tilawa
        // follows the reciter onto its word again. Saying it wrong again brings
        // a new mark. Reading on covers the words after the last one followed;
        // a move back or a first lock covers its run.
        let was = self.saying.map(Saying::at);
        let reheard = |at: Location| match was {
            Some(was) if was <= hit.word => was < at && at <= hit.word,
            Some(_) | None => start <= at && at <= hit.word,
        };
        self.marks
            .retain(|_, (at, c)| c.slip() != Slip::Sound || !reheard(*at));
        self.expanded = self.expanded.filter(|&at| self.mistaken(at));
        // Going back into a skipped passage restarts the recitation there: what
        // was said past the skip has to be said again, in order.
        if let Some(end) = self.frontier(sel).filter(|end| start < *end) {
            self.recited.retain(|at| *at < end);
        }
        self.recited.extend(
            sel.words
                .iter()
                .map(|(_, loc)| *loc)
                .filter(|loc| (start..hit.word).contains(loc)),
        );
        self.saying = match self.saying {
            Some(saying) if saying.at() == hit.word => Some(saying),
            _ => Some(Saying::Started(hit.word, now)),
        };
    }
    fn ripen(&mut self, now: Instant) {
        if let Some(Saying::Started(at, since)) = self.saying
            && now.duration_since(since) >= DWELL
        {
            self.saying = Some(Saying::Ripe(at));
        }
    }
    fn settle(&mut self) {
        self.recited.extend(self.saying.take().map(Saying::at));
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
        let ours = sel.index(location).is_some();
        if matches!(state, Check::Suspected) && !due && matches!(slip, Slip::Wrong | Slip::Extra) {
            self.suspected.insert(id.clone(), location);
        } else {
            self.suspected.remove(&id);
        }
        if matches!(state, Check::Resolved) && ours && slip != Slip::Sound {
            self.corrected.insert(location);
        }
        let key = (self.take, id);
        // Use Tilawa's checker threshold, never its position score. A due
        // omission remains eligible for hints while the reader catches up.
        let show = match state {
            Check::Confirmed => confidence >= 0.6,
            Check::Suspected => due,
            Check::Resolved | Check::Uncertain => false,
        };
        if show && ours {
            // An update to a shown mark keeps its age.
            if !self.marks.contains_key(&key) {
                self.newest = Some(key.clone());
            }
            self.marks.insert(key, (location, correction));
        } else {
            self.marks.remove(&key);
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
                // Microphone levels arrive steadily, so they time the dwell.
                self.ripen(now);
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
                // Withdrawn words go first: they are where Tilawa was before it
                // moved to where the reciter started, not where the reciter is.
                self.recited.retain(|at| !withdrawn.contains(at));
                self.saying = self.saying.filter(|s| !withdrawn.contains(&s.at()));
                let place = match (state, observed.first()) {
                    (Lock::Locked, Some(hit)) if sel.index(hit.word).is_none() => {
                        Place::Elsewhere(hit.word)
                    }
                    (Lock::Locked, Some(hit)) if !self.near(hit.word) => Place::Following,
                    (Lock::Locked, Some(hit)) => {
                        self.follow(sel, hit, now);
                        Place::Following
                    }
                    (Lock::Ambiguous, _) => Place::Ambiguous,
                    (Lock::Searching, _) | (Lock::Locked, None) => Place::Finding,
                };
                self.ripen(now);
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
