use book::{Location, Surah, Verse};
use rune_time::{Duration, Instant};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Take {
    Ready,
    Preparing,
    Loading,
    Listening(Instant, Tracking),
    Finishing,
    Review,
    Denied,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tracking {
    Waiting,
    Finding(Duration),
    Following(Duration),
}

impl Take {
    pub fn active(self) -> bool {
        matches!(
            self,
            Self::Preparing | Self::Loading | Self::Listening(..) | Self::Finishing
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
            Self::MissingShadda => ("Missing shadda", "شدّة ناقصة"),
            Self::MaddNatural => ("Madd natural", "المد الطبيعي"),
            Self::Tafkheem => ("Tafkheem", "التفخيم"),
            Self::Ghunna => ("Ghunna", "الغنّة"),
            Self::Qalqalah => ("Qalqalah", "القلقلة"),
            Self::Other => ("Check word", "راجع الكلمة"),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Event {
    Loading,
    Starting,
    Listening,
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
        let words: Vec<_> = words
            .iter()
            .copied()
            .filter(|(_, at)| at.surah == start.surah && at.ayah >= start.ayah)
            .collect();
        Some(Self {
            surah: start.surah,
            first: words.first()?.1.ayah,
            last: words.last()?.1.ayah,
            words,
        })
    }
    fn index(&self, at: Location) -> Option<usize> {
        self.words.binary_search_by_key(&at, |(_, loc)| *loc).ok()
    }
}

#[derive(Default, PartialEq, Eq, Debug, Clone)]
pub struct Progress {
    pub heard: BTreeSet<Location>,
    pub hints: BTreeSet<Location>,
    pub marks: BTreeMap<String, (Location, Mistake)>,
}

impl Progress {
    pub fn mistaken(&self, at: Location) -> bool {
        self.marks.values().any(|(loc, _)| *loc == at)
    }
    pub fn visible(&self, at: Location) -> bool {
        self.heard.contains(&at) || self.hints.contains(&at) || self.mistaken(at)
    }
    pub fn remaining<'a>(&self, sel: &'a Selection) -> &'a [(usize, Location)] {
        let start = sel
            .words
            .iter()
            .rposition(|(_, at)| self.visible(*at))
            .map_or(0, |i| i + 1);
        sel.words.split_at(start).1
    }
    pub fn reveal(&mut self, sel: &Selection, hint: Hint) {
        let rest = self.remaining(sel);
        let Some(&(line, first)) = rest.first() else {
            return;
        };
        match hint {
            Hint::Word => {
                self.hints.insert(first);
            }
            Hint::Line => self.hints.extend(
                rest.iter()
                    .take_while(|(l, _)| *l == line)
                    .map(|(_, at)| *at),
            ),
        }
    }
    // A relocation skips words. Only the locked span itself counts as recited.
    fn hear(&mut self, sel: &Selection, candidate: &Candidate) {
        let Span { start, end } = candidate.span;
        match (sel.index(start), sel.index(end)) {
            (Some(a), Some(b)) if a <= b => self
                .heard
                .extend(sel.words[a..=b].iter().map(|(_, loc)| *loc)),
            _ if sel.index(candidate.word).is_some() => {
                self.heard.insert(candidate.word);
            }
            _ => {}
        }
    }
    pub fn receive(&mut self, take: Take, sel: &Selection, event: Event, now: Instant) -> Take {
        use Event::*;
        match (take, event) {
            (Take::Preparing, Loading) => Take::Loading,
            (Take::Loading, Starting) => Take::Preparing,
            (Take::Preparing, Listening) => Take::Listening(now, Tracking::Waiting),
            (Take::Finishing, Loading | Starting | Listening) => Take::Finishing,
            (_, Finished) => Take::Review,
            (_, Denied) => Take::Denied,
            (_, Failed) => Take::Failed,
            (
                _,
                Position {
                    audio_ms,
                    state,
                    observed,
                    withdrawn,
                },
            ) => {
                let candidate = observed
                    .first()
                    .filter(|c| matches!(state, Lock::Locked) && sel.index(c.word).is_some());
                if let Some(candidate) = candidate {
                    self.hear(sel, candidate);
                }
                self.heard.retain(|at| !withdrawn.contains(at));
                let Take::Listening(started, _) = take else {
                    return take;
                };
                // Sample only when Tilawa reports a position. Counting time since
                // the last word would classify a pause in recitation as device lag.
                let delay = now
                    .duration_since(started)
                    .saturating_sub(Duration::from_millis(audio_ms));
                let tracking = match candidate {
                    Some(_) => Tracking::Following(delay),
                    None => Tracking::Finding(delay),
                };
                Take::Listening(started, tracking)
            }
            (
                _,
                Checker {
                    id,
                    state,
                    location,
                    reason,
                    due,
                },
            ) => {
                if matches!(state, Check::Confirmed) || (matches!(state, Check::Suspected) && due) {
                    if sel.index(location).is_some() {
                        self.marks.insert(id, (location, reason));
                    }
                } else {
                    self.marks.remove(&id);
                }
                take
            }
            (_, Other) => take,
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
            "id":id,"location":location,"errorClass":"wrong_word"}))
        .expect("checker payload")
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
        let listening = Take::Listening(now, Tracking::Waiting);
        for state in ["acquiring", "ambiguous", "lost"] {
            p.receive(listening, &sel, position(state, &[]), now);
            assert_eq!(p, Progress::default());
        }
        p.receive(listening, &sel, position("locked", &[]), now);
        assert_eq!(p.heard, BTreeSet::from([at(2), at(3)]));
        p.reveal(&sel, Hint::Word);
        assert_eq!(p.hints, BTreeSet::from([at(4)]));
        p.receive(listening, &sel, position("lost", &[at(3)]), now);
        assert_eq!(p.heard, BTreeSet::from([at(2)]));
    }
    #[test]
    fn checker_updates_only_its_own_mark() {
        let sel = selection();
        let mut p = Progress::default();
        let now = Instant::now();
        let listening = Take::Listening(now, Tracking::Waiting);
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
            assert_eq!(p.visible(at(2)), expected > 0);
        }
    }
    #[test]
    fn stop_during_startup_does_not_restart_listening() {
        let mut p = Progress::default();
        let now = Instant::now();
        let listening = Take::Listening(now, Tracking::Waiting);
        let sel = selection();
        for (take, event, expected) in [
            (Take::Preparing, Event::Loading, Take::Loading),
            (Take::Loading, Event::Starting, Take::Preparing),
            (Take::Preparing, Event::Listening, listening),
            (Take::Finishing, Event::Loading, Take::Finishing),
            (Take::Finishing, Event::Starting, Take::Finishing),
            (Take::Preparing, Event::Denied, Take::Denied),
            (Take::Preparing, Event::Failed, Take::Failed),
            (listening, Event::Finished, Take::Review),
            (Take::Finishing, Event::Listening, Take::Finishing),
            (Take::Finishing, Event::Finished, Take::Review),
        ] {
            assert_eq!(p.receive(take, &sel, event, now), expected);
        }
    }
    #[test]
    fn delay_tracks_audio_positions_and_resets_on_stop() {
        let mut p = Progress::default();
        let sel = selection();
        let start = Instant::now();
        let listening = Take::Listening(start, Tracking::Waiting);
        let locked = p.receive(
            listening,
            &sel,
            position("locked", &[]),
            start + Duration::from_millis(1750),
        );
        assert_eq!(
            locked,
            Take::Listening(start, Tracking::Following(Duration::from_millis(1350)))
        );
        let lost = p.receive(
            locked,
            &sel,
            position("lost", &[]),
            start + Duration::from_millis(1900),
        );
        assert_eq!(
            lost,
            Take::Listening(start, Tracking::Finding(Duration::from_millis(1500)))
        );
        assert_eq!(
            p.receive(listening, &sel, position("locked", &[]), start),
            Take::Listening(start, Tracking::Following(Duration::ZERO))
        );
        assert_eq!(
            p.receive(Take::Finishing, &sel, position("locked", &[]), start),
            Take::Finishing
        );
    }
}
