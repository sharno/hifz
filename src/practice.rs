use book::{Location, Surah, Verse};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Take {
    Ready,
    Preparing,
    Listening,
    Finishing,
    Review,
    Denied,
    Failed,
}

impl Take {
    pub fn active(self) -> bool {
        matches!(self, Self::Preparing | Self::Listening | Self::Finishing)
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
    word: Location,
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

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Event {
    Listening,
    Finished,
    Failed,
    Denied,
    Position {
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
        reason: String,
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
    pub marks: BTreeMap<String, (Location, String)>,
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
    pub fn receive(&mut self, take: Take, sel: &Selection, event: Event) -> Take {
        use Event::*;
        match (take, event) {
            (Take::Preparing, Listening) => Take::Listening,
            (Take::Finishing, Listening) => Take::Finishing,
            (_, Finished) => Take::Review,
            (_, Denied) => Take::Denied,
            (_, Failed) => Take::Failed,
            (
                _,
                Position {
                    state,
                    observed,
                    withdrawn,
                },
            ) => {
                if let (Lock::Locked, Some(candidate)) = (state, observed.first()) {
                    self.hear(sel, candidate);
                }
                self.heard.retain(|at| !withdrawn.contains(at));
                take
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
                Take::Ready | Take::Listening | Take::Review | Take::Denied | Take::Failed,
                Listening,
            ) => Take::Failed,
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
            "type":"position","state":state,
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
        for state in ["acquiring", "ambiguous", "lost"] {
            p.receive(Take::Listening, &sel, position(state, &[]));
            assert_eq!(p, Progress::default());
        }
        p.receive(Take::Listening, &sel, position("locked", &[]));
        assert_eq!(p.heard, BTreeSet::from([at(2), at(3)]));
        p.reveal(&sel, Hint::Word);
        assert_eq!(p.hints, BTreeSet::from([at(4)]));
        p.receive(Take::Listening, &sel, position("lost", &[at(3)]));
        assert_eq!(p.heard, BTreeSet::from([at(2)]));
    }
    #[test]
    fn checker_updates_only_its_own_mark() {
        let sel = selection();
        let mut p = Progress::default();
        for (id, state, due, loc, expected) in [
            ("a", "suspected", false, at(2), 0),
            ("outside", "confirmed", true, at(7), 0),
            ("a", "suspected", true, at(2), 1),
            ("a", "confirmed", true, at(2), 1),
            ("b", "confirmed", true, at(2), 2),
            ("a", "resolved", false, at(2), 1),
            ("b", "uncertain", false, at(2), 0),
        ] {
            p.receive(Take::Listening, &sel, checker(id, state, due, loc));
            assert_eq!(p.marks.len(), expected);
            assert_eq!(p.visible(at(2)), expected > 0);
        }
    }
    #[test]
    fn stop_during_startup_does_not_restart_listening() {
        let mut p = Progress::default();
        let sel = selection();
        for (take, event, expected) in [
            (Take::Preparing, Event::Listening, Take::Listening),
            (Take::Preparing, Event::Denied, Take::Denied),
            (Take::Preparing, Event::Failed, Take::Failed),
            (Take::Listening, Event::Finished, Take::Review),
            (Take::Finishing, Event::Listening, Take::Finishing),
            (Take::Finishing, Event::Finished, Take::Review),
        ] {
            assert_eq!(p.receive(take, &sel, event), expected);
        }
    }
}
