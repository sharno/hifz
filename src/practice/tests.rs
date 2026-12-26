use super::*;
use book::Surah;
use rune_time::{Duration, Instant};
use serde_json::json;
use std::collections::BTreeSet;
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
/// Ayahs 1 to 4 of al-Baqarah, two words each, one line per ayah.
fn ayahs() -> Selection {
    Selection::from_verse(
        (1..=4).flat_map(|ayah| (1..=2).map(move |word| (usize::from(ayah), word2(ayah, word)))),
        book::Verse {
            surah: Surah(2),
            ayah: 1,
        },
    )
    .expect("ayahs")
}
fn word2(ayah: u16, word: u16) -> Location {
    Location {
        surah: Surah(2),
        ayah,
        word,
    }
}
fn shown(p: &Progress, sel: &Selection) -> BTreeSet<Location> {
    sel.words
        .iter()
        .map(|(_, w)| *w)
        .filter(|w| p.shown(sel, *w))
        .collect()
}
fn locked(start: Location, end: Location) -> Event {
    Event::Position {
        audio_ms: 0,
        state: Lock::Locked,
        observed: vec![Candidate {
            word: end,
            span: Span { start, end },
        }],
        withdrawn: vec![],
    }
}
fn verdict(id: &str, state: Check, reason: Mistake, location: Location) -> Event {
    Event::Checker(Verdict {
        id: id.into(),
        state,
        location,
        reason,
        confidence: 0.95,
        madd: None,
        due: false,
    })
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
    assert_eq!(
        quiet,
        Take::Listening(start, Tracking::Waiting, Meter::Low(start))
    );
    assert_eq!(
        sample(quiet, 4000, 0.001),
        Take::Listening(start, Tracking::Waiting, Meter::Silent)
    );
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
        assert!(shown(&progress, &sel).is_empty());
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
    assert!(shown(&p, &sel).is_empty());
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
    // The word Tilawa is in is still being said.
    assert_eq!(shown(&p, &sel), BTreeSet::from([at(2)]));
    p.reveal(&sel, Hint::Word);
    assert_eq!(p.hints, BTreeSet::from([at(1)]));
    p.receive(listening, &sel, position("lost", &[at(3)]), now);
    assert_eq!(shown(&p, &sel), BTreeSet::from([at(2)]));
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
            (7, word(4, 3)),
        ],
        None,
    )
    .expect("selection");
    let now = Instant::now();
    let mut p = Progress::default();
    let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    for (start, end) in [(word(2, 2), word(3, 1)), (word(4, 1), word(4, 3))] {
        p.receive(listening, &sel, locked(start, end), now);
    }
    let skipped = |state, due| {
        Event::Checker(Verdict {
            id: "36:3:1#1".into(),
            state,
            location: word(3, 1),
            reason: Mistake::SkippedPassage,
            confidence: 0.95,
            madd: None,
            due,
        })
    };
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
    // Only the word still being said remains.
    assert_eq!(p.remaining(&sel).next(), Some((7, word(4, 3))));
}
#[test]
fn a_selection_ignores_marks_before_its_ayah() {
    let sel = Selection::from_verse(
        ayahs().words.into_iter(),
        book::Verse {
            surah: Surah(2),
            ayah: 2,
        },
    )
    .expect("selection");
    let now = Instant::now();
    let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    let mut p = Progress::default();
    p.receive(
        listening,
        &sel,
        checker("before", "confirmed", false, word2(1, 2)),
        now,
    );
    assert_eq!((sel.first, sel.start()), (2, Some(word2(2, 1))));
    assert!(p.marks.is_empty());
    assert_eq!(p.remaining(&sel).next(), Some((2, word2(2, 1))));
}
#[test]
fn once_following_a_lock_two_ayahs_away_is_ignored() {
    let sel = ayahs();
    let now = Instant::now();
    let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    let following = Take::Listening(
        now,
        Tracking::Update(Place::Following, Duration::ZERO),
        Meter::Starting,
    );
    // The first lock may land anywhere in the passage.
    let mut p = Progress::default();
    assert_eq!(
        p.receive(listening, &sel, locked(word2(3, 1), word2(3, 2)), now),
        following
    );
    assert_eq!(p.following(), Some(word2(3, 2)));
    let mut p = Progress::default();
    p.receive(listening, &sel, locked(word2(1, 1), word2(1, 2)), now);
    // A look-alike two ayahs on leaves the reader where they are.
    assert_eq!(
        p.receive(listening, &sel, locked(word2(3, 1), word2(3, 2)), now),
        following
    );
    assert_eq!(p.following(), Some(word2(1, 2)));
    // The next ayah, and back to the one before, are followed.
    p.receive(listening, &sel, locked(word2(2, 1), word2(2, 2)), now);
    assert_eq!(p.following(), Some(word2(2, 2)));
    p.receive(listening, &sel, locked(word2(1, 1), word2(1, 1)), now);
    assert_eq!(p.following(), Some(word2(1, 1)));
}
#[test]
fn a_pronunciation_mark_clears_when_the_reciter_says_the_word_again() {
    let sel = selection();
    let now = Instant::now();
    let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    let mut p = Progress::default();
    p.receive(listening, &sel, locked(at(1), at(2)), now);
    p.receive(listening, &sel, locked(at(1), at(3)), now);
    p.receive(
        listening,
        &sel,
        verdict("ghunna", Check::Confirmed, Mistake::Ghunna, at(2)),
        now,
    );
    p.receive(
        listening,
        &sel,
        verdict("wrong", Check::Confirmed, Mistake::WrongWord, at(3)),
        now,
    );
    // Reading on keeps the mark.
    p.receive(listening, &sel, locked(at(1), at(4)), now);
    assert!(p.mistaken(at(2)));
    // Going back over the word clears it. A wrong word waits for Tilawa.
    p.receive(listening, &sel, locked(at(1), at(2)), now);
    assert!(!p.mistaken(at(2)) && p.mistaken(at(3)));
    // Saying it wrong again marks it again.
    p.receive(
        listening,
        &sel,
        verdict("again", Check::Confirmed, Mistake::Ghunna, at(2)),
        now,
    );
    assert!(p.mistaken(at(2)));
}
#[test]
fn the_live_mark_is_the_newest_one_near_the_reciter() {
    let sel = ayahs();
    let now = Instant::now();
    let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    let wrong = |id, ayah, word| checker(id, "confirmed", false, word2(ayah, word));
    let mut p = Progress::default();
    let mut feed = |events: Vec<Event>| {
        events.into_iter().for_each(|event| {
            p.receive(listening, &sel, event, now);
        });
        p.live_mark()
    };
    let at = |ayah, word| Some((word2(ayah, word), Correction::Check(Mistake::WrongWord)));
    assert_eq!(
        feed(vec![locked(word2(1, 1), word2(1, 2)), wrong("a", 1, 1)]),
        at(1, 1)
    );
    assert_eq!(
        feed(vec![locked(word2(1, 1), word2(2, 2)), wrong("b", 2, 1)]),
        at(2, 1)
    );
    // Tilawa updating an older mark leaves the newest one reported.
    let update = checker("a", "confirmed", true, word2(1, 1));
    assert_eq!(feed(vec![update]), at(2, 1));
    // Two ayahs on, the mark leaves the status. It stays on the page.
    assert_eq!(feed(vec![locked(word2(3, 1), word2(3, 2))]), at(2, 1));
    assert_eq!(feed(vec![locked(word2(3, 1), word2(4, 1))]), None);
    // A corrected newest mark leaves nothing to report.
    let resolved = checker("c", "resolved", false, word2(4, 1));
    assert_eq!(feed(vec![wrong("c", 4, 1), resolved]), None);
    // A skipped passage stays reported until the reciter goes back.
    let skip = Mistake::SkippedPassage;
    let skipped = verdict("skip", Check::Confirmed, skip, word2(3, 1));
    assert_eq!(
        feed(vec![skipped, wrong("d", 4, 2)]),
        Some((word2(3, 1), Correction::Check(skip)))
    );
    assert!(p.mistaken(word2(2, 1)));
}
#[test]
fn a_new_take_keeps_what_shows_and_continues_with_what_is_left() {
    let sel = ayahs();
    let now = Instant::now();
    let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    let mut p = Progress::default();
    p.receive(listening, &sel, locked(word2(1, 1), word2(2, 1)), now);
    p.receive(
        listening,
        &sel,
        checker("m#1", "confirmed", false, word2(1, 2)),
        now,
    );
    p.receive(listening, &sel, Event::Finished, now);
    let shown_before = shown(&p, &sel);
    let mut next = p.resume(&sel);
    assert_eq!(shown(&next, &sel), shown_before);
    assert!(!next.reached(&sel, word2(2, 1)) && !next.settled());
    assert_eq!(next.passage(&sel).first, 2);
    // Tilawa numbers verdicts per take: a new one with the same id is another mark.
    next.receive(
        listening,
        &sel,
        checker("m#1", "confirmed", false, word2(2, 2)),
        now,
    );
    assert!(next.mistaken(word2(1, 2)) && next.mistaken(word2(2, 2)));
    // A page with nothing left starts over.
    let mut done = Progress::default();
    done.receive(listening, &sel, locked(word2(1, 1), word2(4, 2)), now);
    done.receive(listening, &sel, Event::Finished, now);
    assert_eq!(done.resume(&sel), Progress::default());
}
#[test]
fn resolving_an_omission_restores_the_next_hint() {
    let sel = selection();
    let now = Instant::now();
    let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    let mut p = Progress::default();
    p.reveal(&sel, Hint::Word);
    p.receive(listening, &sel, position("locked", &[]), now);
    let omission = |state| {
        Event::Checker(Verdict {
            id: "missed".into(),
            state,
            location: at(2),
            reason: Mistake::OmittedWord,
            confidence: 0.95,
            madd: None,
            due: true,
        })
    };
    p.receive(listening, &sel, omission(Check::Suspected), now);
    assert_eq!(p.remaining(&sel).next(), Some((0, at(2))));
    p.receive(listening, &sel, omission(Check::Uncertain), now);
    assert_eq!(p.remaining(&sel).next(), Some((0, at(3))));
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
#[test]
fn a_word_shows_once_the_next_word_starts_or_the_take_ends() {
    let sel = selection();
    let now = Instant::now();
    let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    let mut p = Progress::default();
    p.receive(listening, &sel, locked(at(1), at(1)), now);
    assert!(shown(&p, &sel).is_empty());
    p.receive(listening, &sel, locked(at(1), at(2)), now);
    assert_eq!(shown(&p, &sel), BTreeSet::from([at(1)]));
    // A jump over two words holds the page there, and leaves the word it cut off hidden.
    p.receive(listening, &sel, locked(at(4), at(5)), now);
    assert_eq!(shown(&p, &sel), BTreeSet::from([at(1)]));
    assert_eq!(
        p.receive(listening, &sel, Event::Finished, now),
        Take::Review
    );
    assert_eq!(shown(&p, &sel), BTreeSet::from([at(1), at(4), at(5)]));
}
#[test]
fn a_suspected_wrong_word_waits_for_the_verdict() {
    let sel = selection();
    let now = Instant::now();
    let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    let mut p = Progress::default();
    p.receive(listening, &sel, locked(at(1), at(3)), now);
    p.receive(
        listening,
        &sel,
        verdict("w", Check::Suspected, Mistake::WrongWord, at(2)),
        now,
    );
    assert_eq!(shown(&p, &sel), BTreeSet::from([at(1)]));
    let mut confirmed = p.clone();
    confirmed.receive(
        listening,
        &sel,
        verdict("w", Check::Confirmed, Mistake::WrongWord, at(2)),
        now,
    );
    assert_eq!(
        confirmed.mark(at(2)).map(Correction::slip),
        Some(Slip::Wrong)
    );
    // Opening a wrong word reveals it.
    confirmed.inspect(at(2));
    assert!(confirmed.hints.contains(&at(2)));
    p.receive(
        listening,
        &sel,
        verdict("w", Check::Resolved, Mistake::WrongWord, at(2)),
        now,
    );
    assert_eq!(shown(&p, &sel), BTreeSet::from([at(1), at(2)]));
    // The correction shows at once, and stays for the review.
    assert!(p.corrected(at(2)));
    p.receive(listening, &sel, Event::Finished, now);
    assert!(p.corrected(at(2)));
}
#[test]
fn the_followed_word_is_marked_while_live_even_when_already_shown() {
    let sel = selection();
    let now = Instant::now();
    let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    let mut p = Progress::default();
    assert_eq!(p.following(), None);
    p.receive(listening, &sel, locked(at(1), at(4)), now);
    assert_eq!(p.following(), Some(at(4)));
    // Repeating from word 2: it shows already, and the mark moves back to it.
    p.receive(listening, &sel, locked(at(2), at(2)), now);
    assert_eq!(p.following(), Some(at(2)));
    assert!(shown(&p, &sel).contains(&at(2)));
    p.receive(listening, &sel, Event::Finished, now);
    assert_eq!(p.following(), None);
}
#[test]
fn words_after_a_skip_wait_until_the_reciter_stops_and_drop_when_they_go_back() {
    let sel = selection();
    let now = Instant::now();
    let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    let mut p = Progress::default();
    p.receive(listening, &sel, locked(at(1), at(2)), now);
    p.receive(listening, &sel, locked(at(4), at(6)), now);
    let skip = |state| verdict("s", state, Mistake::SkippedPassage, at(2));
    p.receive(listening, &sel, skip(Check::Confirmed), now);
    assert_eq!(shown(&p, &sel), BTreeSet::from([at(1)]));
    // The skipped words are outlined up to where the reciter resumed.
    let missing: Vec<_> = (1..=6).filter(|&i| p.missing(at(i))).collect();
    assert_eq!(missing, [2, 3]);
    let mut review = p.clone();
    review.receive(listening, &sel, Event::Finished, now);
    assert_eq!(
        shown(&review, &sel),
        BTreeSet::from([at(1), at(4), at(5), at(6)])
    );
    p.receive(listening, &sel, locked(at(2), at(3)), now);
    p.receive(listening, &sel, skip(Check::Resolved), now);
    // Going back drops what was said past the skip: it has to be said again.
    assert_eq!(shown(&p, &sel), BTreeSet::from([at(1), at(2)]));
    assert!(!p.missing(at(2)));
    p.receive(listening, &sel, locked(at(3), at(5)), now);
    assert_eq!(
        shown(&p, &sel),
        BTreeSet::from([at(1), at(2), at(3), at(4)])
    );
}
#[test]
fn one_missed_word_does_not_hold_the_page() {
    let sel = selection();
    let now = Instant::now();
    let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    let mut p = Progress::default();
    p.receive(listening, &sel, locked(at(1), at(2)), now);
    p.receive(listening, &sel, locked(at(3), at(5)), now);
    assert_eq!(shown(&p, &sel), BTreeSet::from([at(1), at(3), at(4)]));
    p.receive(
        listening,
        &sel,
        verdict("o", Check::Confirmed, Mistake::OmittedWord, at(2)),
        now,
    );
    assert!(p.missing(at(2)) && !p.missing(at(3)));
}
#[test]
fn a_word_shows_after_a_short_dwell_even_through_a_pause() {
    let sel = selection();
    let now = Instant::now();
    let listening = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    let ms = |ms| now + Duration::from_millis(ms);
    let mut p = Progress::default();
    p.receive(listening, &sel, locked(at(1), at(2)), now);
    // Reporting the same word again keeps when it started.
    p.receive(listening, &sel, locked(at(1), at(2)), ms(300));
    p.receive(listening, &sel, Event::Level { rms: 0. }, ms(399));
    assert_eq!(shown(&p, &sel), BTreeSet::from([at(1)]));
    p.receive(listening, &sel, Event::Level { rms: 0. }, ms(400));
    assert_eq!(shown(&p, &sel), BTreeSet::from([at(1), at(2)]));
    // It stays once the next lock covers it.
    let mut covered = p.clone();
    covered.receive(listening, &sel, locked(at(2), at(3)), ms(450));
    assert_eq!(shown(&covered, &sel), BTreeSet::from([at(1), at(2)]));
    // Tilawa may lock on a word before noticing the reciter skipped past it.
    let mut jumped = p.clone();
    jumped.receive(listening, &sel, locked(at(4), at(5)), ms(450));
    assert_eq!(shown(&jumped, &sel), BTreeSet::from([at(1)]));
    // A withdrawn word hides again.
    p.receive(listening, &sel, position("lost", &[at(2)]), ms(500));
    assert_eq!(shown(&p, &sel), BTreeSet::from([at(1)]));
}
