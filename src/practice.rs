use book::{Location, Page, Surah, Verse};
use rune_time::{Duration, Instant};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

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
    Restart(Location),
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
    Low,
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
            Self::QuietSince(start) if now.duration_since(start) >= Duration::from_secs(2) => {
                Self::Low
            }
            Self::QuietSince(_) | Self::Low => self,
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

#[derive(Deserialize)]
pub struct Span {
    start: Location,
    end: Location,
}
#[derive(Deserialize)]
pub struct Candidate {
    pub word: Location,
    span: Span,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lock {
    Locked,
    Ambiguous,
    #[serde(other)]
    Searching,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Check {
    Confirmed,
    Suspected,
    #[serde(other)]
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mistake {
    WrongWord,
    OmittedWord,
    AddedWord,
    SkippedPassage,
    ShortVowel,
    LongVowel,
    VowelLength,
    ConsonantHHa,
    ConsonantAinHamza,
    ConsonantSadSin,
    ConsonantDadDal,
    ConsonantTaTa,
    ConsonantQafKaf,
    ConsonantDhalZay,
    ConsonantThaSin,
    ConsonantZhaDhal,
    ConsonantKhaHa,
    ConsonantShinSin,
    MissingShadda,
    MaddNatural,
    Tafkheem,
    Ghunna,
    Qalqalah,
    #[serde(other)]
    Other,
}

impl Mistake {
    pub fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::WrongWord => ("Wrong word", "كلمة خاطئة"),
            Self::OmittedWord => ("Omitted word", "كلمة ناقصة"),
            Self::AddedWord => ("Added word", "كلمة زائدة"),
            Self::SkippedPassage => ("Skipped passage", "مقطع متروك"),
            Self::ShortVowel => ("Short vowel", "حركة قصيرة"),
            Self::LongVowel => ("Long vowel", "حرف مد"),
            Self::VowelLength => ("Vowel length", "طول الحركة"),
            Self::ConsonantHHa => ("h / ha", "الهاء والحاء"),
            Self::ConsonantAinHamza => ("ain / hamza", "العين والهمزة"),
            Self::ConsonantSadSin => ("sad / sin", "الصاد والسين"),
            Self::ConsonantDadDal => ("dad / dal", "الضاد والدال"),
            Self::ConsonantTaTa => ("ta / ta", "الطاء والتاء"),
            Self::ConsonantQafKaf => ("qaf / kaf", "القاف والكاف"),
            Self::ConsonantDhalZay => ("dhal / zay", "الذال والزاي"),
            Self::ConsonantThaSin => ("tha / sin", "الثاء والسين"),
            Self::ConsonantZhaDhal => ("zha / dhal", "الظاء والذال"),
            Self::ConsonantKhaHa => ("kha / ha", "الخاء والحاء"),
            Self::ConsonantShinSin => ("shin / sin", "الشين والسين"),
            Self::MissingShadda => ("Double the consonant", "شدّد الحرف"),
            Self::MaddNatural => ("Check the madd", "راجع المدّ"),
            Self::Tafkheem => ("Tafkheem", "التفخيم"),
            Self::Ghunna => ("Ghunna", "الغنّة"),
            Self::Qalqalah => ("Qalqalah", "القلقلة"),
            Self::Other => ("Check word", "راجع الكلمة"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Deserialize)]
pub struct Counts {
    pub min: u8,
    pub max: u8,
}

#[derive(Clone, Copy, PartialEq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Length {
    Short,
    Long,
}

#[derive(Clone, Copy, PartialEq, Debug, Deserialize)]
pub struct Madd {
    pub held: f32,
    pub expected: Counts,
    pub direction: Length,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Correction {
    Measured(Madd),
    Check(Mistake),
}

impl Correction {
    pub fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Check(reason) => reason.names(),
            Self::Measured(madd) => match madd.direction {
                Length::Short => ("Hold longer", "أطِل المدّ"),
                Length::Long => ("Shorten the madd", "قصّر المدّ"),
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Event {
    Loading,
    Starting,
    Listening,
    Level {
        rms: f32,
    },
    Finished,
    Failed,
    Denied,
    Position {
        #[serde(rename = "timeMs")]
        audio_ms: u64,
        state: Lock,
        observed: Vec<Candidate>,
        #[serde(default)]
        withdrawn: Vec<Location>,
    },
    Checker {
        id: String,
        state: Check,
        location: Location,
        #[serde(rename = "errorClass")]
        reason: Mistake,
        confidence: f32,
        madd: Option<Madd>,
        #[serde(default)]
        due: bool,
    },
    #[serde(other)]
    Other,
}

pub struct Selection {
    pub surah: Surah,
    pub first: u16,
    pub last: u16,
    pub words: Vec<(usize, Location)>,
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
        start: Location,
    ) -> Option<Self> {
        let words: Vec<_> = words
            .filter(|(_, at)| at.surah == start.surah && *at >= start)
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
}

#[derive(Default, PartialEq, Debug, Clone)]
pub struct Progress {
    pub heard: BTreeSet<Location>,
    pub hints: BTreeSet<Location>,
    pub marks: BTreeMap<String, (Location, Correction)>,
    pub expanded: Option<Location>,
}

impl Progress {
    pub fn mistaken(&self, at: Location) -> bool {
        self.marks.values().any(|(loc, _)| *loc == at)
    }
    pub fn details(&self) -> Option<(Location, Correction)> {
        let at = self.expanded?;
        self.marks.values().find(|(loc, _)| *loc == at).copied()
    }
    pub fn inspect(&mut self, at: Location) {
        self.expanded = (self.expanded != Some(at) && self.mistaken(at)).then_some(at);
    }
    // A skip can be reported after a provisional lock on its first word.
    // Keep that word eligible even when it is already painted red.
    pub fn remaining(&self, sel: &Selection) -> impl Iterator<Item = (usize, Location)> {
        sel.words.iter().copied().filter(|(_, at)| {
            !self.hints.contains(at)
                && ((!self.heard.contains(at) && !self.mistaken(*at))
                    || self.marks.values().any(|(loc, reason)| {
                        loc == at
                            && matches!(
                                reason,
                                Correction::Check(Mistake::OmittedWord | Mistake::SkippedPassage)
                            )
                    }))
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
    // A relocation skips words. Only the locked span itself counts as recited.
    fn hear(&mut self, sel: &Selection, candidate: &Candidate) {
        let Span { start, end } = candidate.span;
        // Tilawa accepts ayah boundaries. A word-level restart can fall inside its span.
        self.heard.extend(
            sel.words
                .iter()
                .map(|(_, loc)| *loc)
                .filter(|loc| (start..=end).contains(loc)),
        );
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
            (_, Finished) => Take::Review,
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
                        self.hear(sel, hit);
                        Place::Following
                    }
                    (Lock::Ambiguous, _) => Place::Ambiguous,
                    (Lock::Searching, _) | (Lock::Locked, None) => Place::Finding,
                };
                self.heard.retain(|at| !withdrawn.contains(at));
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
            (
                Take::Listening(..) | Take::Finishing(_),
                Checker {
                    id,
                    state,
                    location,
                    reason,
                    confidence,
                    madd,
                    due,
                },
            ) => {
                // Use Tilawa's checker threshold, never its position score. A due
                // omission remains eligible for hints while the reader catches up.
                let show = match state {
                    Check::Confirmed => confidence >= 0.6,
                    Check::Suspected => due,
                    Check::Clear => false,
                };
                if show && sel.index(location).is_some() {
                    let correction = match (reason, madd) {
                        (Mistake::MaddNatural, Some(counts)) => Correction::Measured(counts),
                        (reason, _) => Correction::Check(reason),
                    };
                    self.marks.insert(id, (location, correction));
                } else {
                    self.marks.remove(&id);
                }
                self.expanded = self.expanded.filter(|&at| self.mistaken(at));
                take
            }
            (
                Take::Ready
                | Take::Preparing
                | Take::Loading
                | Take::Review
                | Take::Denied
                | Take::Failed,
                Position { .. } | Checker { .. },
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn at(word: u16) -> Location {
        Location {
            surah: Surah(2),
            ayah: 2,
            word,
        }
    }
    fn selection() -> Selection {
        Selection {
            surah: Surah(2),
            first: 2,
            last: 2,
            words: (1..=6).map(|i| (usize::from((i - 1) / 3), at(i))).collect(),
        }
    }
    fn position(state: &str, withdrawn: &[Location]) -> Event {
        serde_json::from_value(json!({
            "type":"position","state":state,"timeMs":400,
            "observed":[{"word":at(3),"span":{"start":at(2),"end":at(3)}}],
            "withdrawn":withdrawn
        }))
        .expect("position payload")
    }
    fn checker(id: &str, state: &str, due: bool, location: Location) -> Event {
        serde_json::from_value(json!({"type":"checker","state":state,"due":due,
            "id":id,"location":location,"errorClass":"wrong_word","confidence":0.9}))
        .expect("checker payload")
    }
    #[test]
    fn quiet_input_waits_for_a_sustained_pause_and_resets_on_stop() {
        let start = Instant::now();
        let mut progress = Progress::default();
        let sel = selection();
        let waiting = Take::Listening(start, Tracking::Waiting, Meter::Starting);
        let mut sample = |take, ms, rms| {
            progress.receive(
                take,
                &sel,
                Event::Level { rms },
                start + Duration::from_millis(ms),
            )
        };
        let silence = sample(waiting, 0, 0.);
        assert_eq!(sample(silence, 1900, 0.001), silence);
        let quiet = sample(silence, 2000, 0.001);
        assert_eq!(quiet, Take::Listening(start, Tracking::Waiting, Meter::Low));
        let loud = sample(quiet, 2100, 0.4);
        assert_eq!(
            loud,
            Take::Listening(start, Tracking::Waiting, Meter::Signal(5))
        );
        assert!(matches!(
            sample(loud, 2200, 0.),
            Take::Listening(_, _, Meter::QuietSince(_))
        ));
        for take in [
            Take::Preparing,
            Take::Loading,
            Take::Finishing(AfterStop::Review),
            Take::Review,
            Take::Ready,
            Take::Denied,
            Take::Failed,
        ] {
            assert_eq!(sample(take, 2300, 0.5), take);
        }
    }

    #[test]
    fn off_page_and_ambiguous_matches_leave_the_selected_passage_hidden() {
        let now = Instant::now();
        let mut progress = Progress::default();
        let sel = selection();
        let listening = Take::Listening(now, Tracking::Waiting, Meter::Signal(2));
        let other = Location {
            surah: Surah(36),
            ayah: 3,
            word: 1,
        };
        for (state, place) in [
            (Lock::Ambiguous, Place::Ambiguous),
            (Lock::Searching, Place::Finding),
            (Lock::Locked, Place::Elsewhere(other)),
        ] {
            let event = Event::Position {
                audio_ms: 0,
                state,
                withdrawn: vec![],
                observed: vec![Candidate {
                    word: other,
                    span: Span {
                        start: at(1),
                        end: other,
                    },
                }],
            };
            assert_eq!(
                progress.receive(listening, &sel, event, now),
                Take::Listening(
                    now,
                    Tracking::Update(place, Duration::ZERO),
                    Meter::Signal(2)
                )
            );
            assert!(progress.heard.is_empty());
        }
    }

    #[test]
    fn confidence_and_self_correction_control_the_selected_note() -> serde_json::Result<()> {
        let mut p = Progress::default();
        let now = Instant::now();
        let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
        let sel = selection();
        for (state, confidence, visible) in [
            ("confirmed", 0.2, false),
            ("suspected", 0.99, false),
            ("confirmed", 0.95, true),
            ("resolved", 0.95, false),
        ] {
            let event = serde_json::from_value(json!({
                "type":"checker","id":"shadda","state":state,"errorClass":"missing_shadda",
                "confidence":confidence,"location":at(2)
            }))?;
            p.receive(listening, &sel, event, now);
            assert_eq!(p.mistaken(at(2)), visible);
            if visible {
                p.inspect(at(2));
                assert_eq!(
                    p.details(),
                    Some((at(2), Correction::Check(Mistake::MissingShadda)))
                );
            } else {
                assert!(p.expanded.is_none());
            }
        }
        Ok(())
    }

    #[test]
    fn hints_stop_at_the_line_and_the_end() {
        let sel = selection();
        let mut p = Progress::default();
        p.reveal(&sel, Hint::Word);
        assert_eq!(p.hints, BTreeSet::from([at(1)]));
        p.reveal(&sel, Hint::Line);
        assert_eq!(p.hints, BTreeSet::from([at(1), at(2), at(3)]));
        p.reveal(&sel, Hint::Line);
        p.reveal(&sel, Hint::Word);
        assert_eq!(p.hints.len(), 6);
        assert!(p.heard.is_empty());
    }
    #[test]
    fn only_locked_spans_advance_and_withdrawals_hide_words() {
        let sel = selection();
        let mut p = Progress::default();
        let now = Instant::now();
        let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
        for state in ["acquiring", "ambiguous", "lost"] {
            p.receive(listening, &sel, position(state, &[]), now);
            assert_eq!(p, Progress::default());
        }
        p.receive(listening, &sel, position("locked", &[]), now);
        assert_eq!(p.heard, BTreeSet::from([at(2), at(3)]));
        p.reveal(&sel, Hint::Word);
        assert_eq!(p.hints, BTreeSet::from([at(1)]));
        p.receive(listening, &sel, position("lost", &[at(3)]), now);
        assert_eq!(p.heard, BTreeSet::from([at(2)]));
        p.reveal(&sel, Hint::Word);
        assert_eq!(p.hints, BTreeSet::from([at(1), at(3)]));
    }
    #[test]
    fn hints_return_to_skipped_passage_even_after_locking_on_the_last_word() {
        // Yā-Sīn: Tilawa initially locks on 3:1 before reporting the skipped ayah.
        let word = |ayah, word| Location {
            surah: Surah(36),
            ayah,
            word,
        };
        let sel = Selection::new(
            &[
                (5, word(2, 2)),
                (5, word(3, 1)),
                (5, word(3, 2)),
                (6, word(3, 3)),
                (6, word(4, 1)),
                (6, word(4, 2)),
            ],
            None,
        )
        .expect("selection");
        let now = Instant::now();
        let mut p = Progress::default();
        for (start, end) in [(word(2, 2), word(3, 1)), (word(4, 1), word(4, 2))] {
            p.hear(
                &sel,
                &Candidate {
                    word: end,
                    span: Span { start, end },
                },
            );
        }
        let skipped = |state, due| Event::Checker {
            id: "36:3:1#1".into(),
            state,
            location: word(3, 1),
            reason: Mistake::SkippedPassage,
            confidence: 0.95,
            madd: None,
            due,
        };
        let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
        p.receive(listening, &sel, skipped(Check::Suspected, true), now);
        let mut single = p.clone();
        single.reveal(&sel, Hint::Word);
        assert_eq!(single.hints, BTreeSet::from([word(3, 1)]));
        single.receive(listening, &sel, skipped(Check::Confirmed, false), now);
        single.reveal(&sel, Hint::Word);
        assert_eq!(single.hints, BTreeSet::from([word(3, 1), word(3, 2)]));
        let mut ayah = p.clone();
        ayah.reveal(&sel, Hint::Ayah);
        p.reveal(&sel, Hint::Line);
        assert_eq!(p.hints, single.hints);
        p.reveal(&sel, Hint::Line);
        assert_eq!(
            p.hints,
            BTreeSet::from([word(3, 1), word(3, 2), word(3, 3)])
        );
        assert_eq!(p.hints, ayah.hints);
        assert_eq!(p.remaining(&sel).next(), None);
    }
    #[test]
    fn restart_clips_ayah_spans_and_ignores_earlier_marks() {
        let sel = Selection::from_word(selection().words.into_iter(), at(3)).expect("restart");
        let now = Instant::now();
        let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
        let mut p = Progress::default();
        p.receive(listening, &sel, position("locked", &[]), now);
        p.receive(
            listening,
            &sel,
            checker("before", "confirmed", false, at(1)),
            now,
        );
        assert_eq!(p.heard, BTreeSet::from([at(3)]));
        assert!(p.marks.is_empty());
        assert_eq!(p.remaining(&sel).next(), Some((1, at(4))));
    }
    #[test]
    fn resolving_an_omission_restores_the_next_hint() {
        let sel = selection();
        let now = Instant::now();
        let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
        let mut p = Progress::default();
        p.reveal(&sel, Hint::Word);
        p.receive(listening, &sel, position("locked", &[]), now);
        let omission = |state| Event::Checker {
            id: "missed".into(),
            state,
            location: at(2),
            reason: Mistake::OmittedWord,
            confidence: 0.95,
            madd: None,
            due: true,
        };
        p.receive(listening, &sel, omission(Check::Suspected), now);
        assert_eq!(p.remaining(&sel).next(), Some((0, at(2))));
        p.receive(listening, &sel, omission(Check::Clear), now);
        assert_eq!(p.remaining(&sel).next(), Some((1, at(4))));
    }
    #[test]
    fn checker_updates_only_its_own_mark() {
        let sel = selection();
        let mut p = Progress::default();
        let now = Instant::now();
        let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
        for (id, state, due, loc, expected) in [
            ("a", "suspected", false, at(2), 0),
            ("outside", "confirmed", true, at(7), 0),
            ("a", "suspected", true, at(2), 1),
            ("a", "confirmed", true, at(2), 1),
            ("b", "confirmed", true, at(2), 2),
            ("a", "resolved", false, at(2), 1),
            ("b", "uncertain", false, at(2), 0),
        ] {
            p.receive(listening, &sel, checker(id, state, due, loc), now);
            assert_eq!(p.marks.len(), expected);
            assert_eq!(p.mistaken(at(2)), expected > 0);
        }
    }
    #[test]
    fn stop_during_startup_does_not_restart_listening() {
        let mut p = Progress::default();
        let now = Instant::now();
        let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
        let sel = selection();
        let finishing = Take::Finishing(AfterStop::Review);
        for (take, event, expected) in [
            (Take::Preparing, Event::Loading, Take::Loading),
            (Take::Loading, Event::Starting, Take::Preparing),
            (Take::Preparing, Event::Listening, listening),
            (finishing, Event::Loading, finishing),
            (finishing, Event::Starting, finishing),
            (Take::Preparing, Event::Denied, Take::Denied),
            (Take::Preparing, Event::Failed, Take::Failed),
            (listening, Event::Finished, Take::Review),
            (finishing, Event::Listening, finishing),
            (finishing, Event::Finished, Take::Review),
        ] {
            assert_eq!(p.receive(take, &sel, event, now), expected);
        }
    }
    #[test]
    fn delay_tracks_audio_positions_and_resets_on_stop() {
        let mut p = Progress::default();
        let sel = selection();
        let start = Instant::now();
        let listening = Take::Listening(start, Tracking::Waiting, Meter::Starting);
        let finishing = Take::Finishing(AfterStop::Review);
        let locked = p.receive(
            listening,
            &sel,
            position("locked", &[]),
            start + Duration::from_millis(1750),
        );
        assert_eq!(
            locked,
            Take::Listening(
                start,
                Tracking::Update(Place::Following, Duration::from_millis(1350)),
                Meter::Starting
            )
        );
        let lost = p.receive(
            locked,
            &sel,
            position("lost", &[]),
            start + Duration::from_millis(1900),
        );
        assert_eq!(
            lost,
            Take::Listening(
                start,
                Tracking::Update(Place::Finding, Duration::from_millis(1500)),
                Meter::Starting
            )
        );
        assert_eq!(
            p.receive(listening, &sel, position("locked", &[]), start),
            Take::Listening(
                start,
                Tracking::Update(Place::Following, Duration::ZERO),
                Meter::Starting
            )
        );
        assert_eq!(
            p.receive(finishing, &sel, position("locked", &[]), start),
            finishing
        );
    }
}
