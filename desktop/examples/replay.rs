//! Replays the Yā-Sīn clip through Tilawa and Hifz's reader state, and reports
//! what a reciter would see: how long until the page follows, and which words
//! appear before they are finished or without being recited at all.
//!
//! cargo run --release -p hifz-desktop --example replay -- build/native build/generated/clip/yasin.wav lite full
use anyhow::{Context, Result, ensure};
use book::{Location, Surah};
use hifz::practice::{Event, Lock, Meter, Progress, Selection, Take, Tracking};
use hifz_desktop::engine::{Engine, Model, Passage};
use rune_time::Instant;
use serde::Deserialize;
use std::{cell::Cell, collections::BTreeMap, env, fs, path::Path, time};

const BLOCK: usize = 1600; // 100 ms at 16 kHz
const BLOCK_MS: u64 = 100;
// The clip recites 36:1-5.
const LAST_AYAH: u16 = 5;

#[derive(Deserialize)]
struct Reference {
    ayahs: Vec<Ayah>,
}
#[derive(Deserialize)]
struct Ayah {
    s: u8,
    a: u16,
    w: Vec<String>,
}

const fn word(ayah: u16, word: u16) -> Location {
    Location {
        surah: Surah(36),
        ayah,
        word,
    }
}

/// How the reader enters the passage: where Hifz's selection starts, and which
/// audio blocks the reciter actually says.
struct Scenario {
    name: &'static str,
    start: Location,
    /// The reciter begins just before this word (its onset in the clean take).
    from: Option<Location>,
    /// Blocks removed from the clip, as a reciter skipping them.
    cut: Option<(usize, usize)>,
}

const SCENARIOS: [Scenario; 8] = [
    Scenario {
        name: "clean from 36:1",
        start: word(1, 1),
        from: None,
        cut: None,
    },
    Scenario {
        name: "skips ayah 3",
        start: word(1, 1),
        from: None,
        cut: Some((98, 159)),
    },
    Scenario {
        name: "starts at marked 36:4",
        start: word(4, 1),
        from: Some(word(4, 1)),
        cut: None,
    },
    Scenario {
        name: "marked 36:1, says 36:4",
        start: word(1, 1),
        from: Some(word(4, 1)),
        cut: None,
    },
    Scenario {
        name: "restart mid-ayah 36:3:2",
        start: word(3, 2),
        from: Some(word(3, 2)),
        cut: None,
    },
    Scenario {
        name: "restart mid-ayah 36:5:2",
        start: word(5, 2),
        from: Some(word(5, 2)),
        cut: None,
    },
    Scenario {
        name: "restart 36:3:2, reads in",
        start: word(3, 2),
        from: Some(word(3, 1)),
        cut: None,
    },
    Scenario {
        name: "restart 36:5:2, reads in",
        start: word(5, 2),
        from: Some(word(5, 1)),
        cut: None,
    },
];

/// Onset of each word, in clip milliseconds: when the clean take first locked on it.
type Onsets = BTreeMap<Location, u64>;

#[derive(Default)]
struct Report {
    lock_ms: Option<u64>,
    first_shown_ms: Option<u64>,
    shown: BTreeMap<Location, u64>,
    early: Vec<String>,
    unsaid: Vec<Location>,
    hidden_again: usize,
    marks: Vec<String>,
    events: Vec<(u64, Location)>,
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [root, clip, models @ ..] = args.as_slice() else {
        anyhow::bail!("usage: replay <runtime root> <yasin.wav> [lite] [full]");
    };
    let root = Path::new(root);
    let reference: Reference =
        serde_json::from_slice(&fs::read(root.join("book/offline/reference/ref-v3.json"))?)?;
    let words: Vec<Location> = reference
        .ayahs
        .iter()
        .filter(|a| a.s == 36 && a.a <= LAST_AYAH)
        .flat_map(|a| (1..=a.w.len() as u16).map(move |w| word(a.a, w)))
        .collect();
    let mut reader = hound::WavReader::open(clip)?;
    ensure!(reader.spec().sample_rate == 16000, "Expected a 16 kHz clip");
    let samples = reader
        .samples::<i16>()
        .map(|s| s.map(|v| f32::from(v) / 32768.))
        .collect::<hound::Result<Vec<_>>>()?;
    let blocks: Vec<&[f32]> = samples.chunks(BLOCK).collect();
    let models: Vec<Model> = match models {
        [] => vec![Model::Lite, Model::Full],
        names => names
            .iter()
            .map(|n| match n.as_str() {
                "lite" => Ok(Model::Lite),
                "full" => Ok(Model::Full),
                other => anyhow::bail!("unknown model {other}"),
            })
            .collect::<Result<_>>()?,
    };
    for model in models {
        let loading = time::Instant::now();
        let engine = Engine::load(root, model)?;
        println!(
            "\n== {model:?} (loaded in {:.1} s)",
            loading.elapsed().as_secs_f32()
        );
        let started = time::Instant::now();
        let clean = run(&engine, &words, &blocks, &SCENARIOS[0], None)?;
        let compute = started.elapsed().as_secs_f32() / (blocks.len() as f32 / 10.);
        let onsets: Onsets = clean
            .events
            .iter()
            .fold(Onsets::new(), |mut acc, &(ms, at)| {
                acc.entry(at).or_insert(ms);
                acc
            });
        let list: Vec<String> = onsets
            .iter()
            .map(|(l, ms)| format!("{}:{}@{:.1}", l.ayah, l.word, *ms as f32 / 1000.))
            .collect();
        println!("onsets {}", list.join(" "));
        println!(
            "compute {:.2} s per audio second · onsets found for {}/{} words",
            compute,
            onsets.len(),
            words.len()
        );
        println!(
            "{:<26} {:>6} {:>7} {:>6} {:>7} {:>6} {:>5}  marks",
            "scenario", "lock", "1st", "early", "unsaid", "flick", "shown"
        );
        for scenario in &SCENARIOS {
            let report = run(&engine, &words, &blocks, scenario, Some(&onsets))?;
            let said = recited(&words, &blocks, scenario, &onsets);
            let secs =
                |ms: Option<u64>| ms.map_or("-".into(), |ms| format!("{:.1}s", ms as f32 / 1000.));
            println!(
                "{:<26} {:>6} {:>7} {:>6} {:>7} {:>6} {:>5}  {}",
                scenario.name,
                secs(report.lock_ms),
                secs(report.first_shown_ms),
                report.early.len(),
                report.unsaid.len(),
                report.hidden_again,
                format!("{}/{}", report.shown.len(), said),
                report.marks.join(" "),
            );
            if !report.early.is_empty() {
                println!("{:<26} early: {}", "", report.early.join(" "));
            }
            if !report.unsaid.is_empty() {
                let list: Vec<String> = report
                    .unsaid
                    .iter()
                    .map(|l| format!("{}:{}", l.ayah, l.word))
                    .collect();
                println!("{:<26} unsaid: {}", "", list.join(" "));
            }
        }
    }
    Ok(())
}

/// Clip blocks the scenario keeps, as indices into the original clip.
fn kept(blocks: &[&[f32]], scenario: &Scenario, onsets: Option<&Onsets>) -> Vec<usize> {
    // Begin 300 ms before the onset Tilawa reported, which lags the spoken start.
    let first = scenario
        .from
        .and_then(|at| onsets?.get(&at))
        .map_or(0, |&ms| (ms.saturating_sub(300) / BLOCK_MS) as usize);
    (first..blocks.len())
        .filter(|i| scenario.cut.is_none_or(|(a, b)| !(a..b).contains(i)))
        .collect()
}

/// Whether the block that produced an event at `ms` is part of the replayed audio.
fn kept_at(kept: &[usize], ms: u64) -> bool {
    let block = (ms.saturating_sub(1) / BLOCK_MS) as usize;
    kept.binary_search(&block).is_ok()
}

fn recited(words: &[Location], blocks: &[&[f32]], scenario: &Scenario, onsets: &Onsets) -> usize {
    let kept = kept(blocks, scenario, Some(onsets));
    words
        .iter()
        .filter(|w| **w >= scenario.start)
        .filter(|w| onsets.get(w).is_some_and(|&ms| kept_at(&kept, ms)))
        .count()
}

fn run(
    engine: &Engine,
    words: &[Location],
    blocks: &[&[f32]],
    scenario: &Scenario,
    onsets: Option<&Onsets>,
) -> Result<Report> {
    let selection =
        Selection::from_word(words.iter().map(|&w| (0, w)), scenario.start).context("selection")?;
    let kept = kept(blocks, scenario, onsets);
    let passage = Passage {
        surah: 36,
        first: selection.first,
        last: selection.last,
    };
    // Clip time of the block whose push produced the current events.
    let clock = Cell::new(0u64);
    let offset = kept.first().map_or(0, |&i| i as u64 * BLOCK_MS);
    let audio = kept.iter().map(|&i| {
        clock.set((i as u64 + 1) * BLOCK_MS);
        Ok(blocks[i].to_vec())
    });
    let now = Instant::now();
    let mut take = Take::Listening(now, Tracking::Waiting, Meter::Starting);
    let mut progress = Progress::default();
    let mut report = Report::default();
    // A word's onset is the start of the next word in the clean take: it was finished then.
    let finished = |at: Location| -> Option<u64> {
        let next = words.iter().find(|w| **w > at)?;
        onsets?.get(next).copied()
    };
    let recited_here = |at: Location| -> bool {
        onsets.is_none_or(|o| o.get(&at).is_some_and(|&ms| kept_at(&kept, ms)))
    };
    let mut observe = |event: Event, report: &mut Report| {
        let at_ms = clock.get();
        if let Event::Position {
            state: Lock::Locked,
            observed,
            ..
        } = &event
            && let Some(hit) = observed.first()
        {
            report.events.push((at_ms, hit.word));
            if selection.index(hit.word).is_some() && report.lock_ms.is_none() {
                report.lock_ms = Some(at_ms - offset);
            }
        }
        take = progress.receive(take, &selection, event, now);
        for &(_, at) in &selection.words {
            match (
                progress.shown(&selection, at),
                report.shown.contains_key(&at),
            ) {
                (true, false) => {
                    report.shown.insert(at, at_ms);
                    report.first_shown_ms.get_or_insert(at_ms - offset);
                    // Tilawa's onsets vary by a block or two between runs; ignore that jitter.
                    if let Some(done) = finished(at).filter(|&done| at_ms + 250 < done) {
                        report
                            .early
                            .push(format!("{}:{}-{}ms", at.ayah, at.word, done - at_ms));
                    }
                    if !recited_here(at) {
                        report.unsaid.push(at);
                    }
                }
                (false, true) => {
                    report.shown.remove(&at);
                    report.hidden_again += 1;
                }
                _ => {}
            }
        }
    };
    engine.recite(passage, audio, 16000, |event| observe(event, &mut report))?;
    observe(Event::Finished, &mut report);
    report.marks = progress
        .marks
        .values()
        .map(|(at, c)| format!("{}:{}={}", at.ayah, at.word, c.names().0))
        .collect();
    Ok(report)
}
