//! Replays the Yā-Sīn clip through Tilawa and Hifz's reader state, and reports
//! what a reciter would see: how long until the page follows, and which words
//! appear before they are finished or without being recited at all.
//!
//! cargo run --release -p hifz-desktop --example replay -- build/native build/generated/clip/yasin.wav lite full
use anyhow::{Context, Result, ensure};
use book::{Location, Surah};
use hifz::practice::{Event, Lock, Meter, Place, Progress, Selection, Take, Tracking};
use hifz_desktop::engine::{Engine, Model, Passage};
use rune_time::Duration;
use rune_time::Instant;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::Path,
    time,
};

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

/// The reader state a replay feeds, shared by the audio and Tilawa callbacks.
struct Replay {
    take: Take,
    progress: Progress,
    report: Report,
    recording: Recording,
}

#[derive(Default)]
struct Report {
    lock_ms: Option<u64>,
    first_shown_ms: Option<u64>,
    shown: BTreeMap<Location, u64>,
    /// The longest a word took to show after the clean take first reached it.
    wait_ms: u64,
    unsaid: Vec<Location>,
    hidden_again: usize,
    marks: Vec<String>,
    events: Vec<(u64, Location)>,
    recording: Value,
}

fn main() -> Result<()> {
    // --record=<dir> saves the Full model's events and reader states as Elm fixtures.
    let (record, args): (Vec<String>, Vec<String>) = env::args()
        .skip(1)
        .partition(|a| a.starts_with("--record="));
    let record = record
        .first()
        .map(|a| Path::new(&a["--record=".len()..]).to_owned());
    let [root, clip, models @ ..] = args.as_slice() else {
        anyhow::bail!("usage: replay [--record=<dir>] <runtime root> <yasin.wav> [lite] [full]");
    };
    let mut recordings = Vec::new();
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
            "scenario", "lock", "1st", "wait", "unsaid", "flick", "shown"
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
                secs(Some(report.wait_ms)),
                report.unsaid.len(),
                report.hidden_again,
                format!("{}/{}", report.shown.len(), said),
                report.marks.join(" "),
            );
            if !report.unsaid.is_empty() {
                let list: Vec<String> = report
                    .unsaid
                    .iter()
                    .map(|l| format!("{}:{}", l.ayah, l.word))
                    .collect();
                println!("{:<26} unsaid: {}", "", list.join(" "));
            }
            if matches!(model, Model::Full) {
                recordings.push(report.recording);
            }
        }
    }
    if let Some(dir) = record {
        ensure!(!recordings.is_empty(), "--record needs the full model");
        write_fixtures(&dir, &recordings)?;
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
    // Time the reciter spent reciting: the kept audio, without the cut.
    let session = Cell::new(0u64);
    let offset = kept.first().map_or(0, |&i| i as u64 * BLOCK_MS);
    let now = Instant::now();
    let state = RefCell::new(Replay {
        take: Take::Listening(now, Tracking::Waiting, Meter::Starting),
        progress: Progress::default(),
        report: Report::default(),
        recording: Recording::default(),
    });
    let recited_here = |at: Location| -> bool {
        onsets.is_none_or(|o| o.get(&at).is_some_and(|&ms| kept_at(&kept, ms)))
    };
    let observe = |raw: Value, event: Event| {
        let at_ms = clock.get();
        let mut guard = state.borrow_mut();
        let Replay {
            take,
            progress,
            report,
            recording,
        } = &mut *guard;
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
        // Session time, so the reported delay is how far Tilawa lags the audio.
        let session_ms = session.get();
        *take = progress.receive(
            *take,
            &selection,
            event,
            now + Duration::from_millis(session_ms),
        );
        recording.step(session_ms, trim(raw), snapshot(*take, progress, &selection));
        for &(_, at) in &selection.words {
            match (
                progress.shown(&selection, at),
                report.shown.contains_key(&at),
            ) {
                (true, false) => {
                    report.shown.insert(at, at_ms);
                    report.first_shown_ms.get_or_insert(at_ms - offset);
                    if let Some(&onset) = onsets.and_then(|o| o.get(&at)) {
                        report.wait_ms = report.wait_ms.max(at_ms.saturating_sub(onset));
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
    // Like the desktop host, report each block's level before Tilawa hears it.
    let audio = kept.iter().enumerate().map(|(k, &i)| {
        clock.set((i as u64 + 1) * BLOCK_MS);
        session.set((k as u64 + 1) * BLOCK_MS);
        let block = blocks[i];
        let rms = (block.iter().map(|x| x * x).sum::<f32>() / block.len() as f32).sqrt();
        observe(json!({"type": "level", "rms": rms}), Event::Level { rms });
        Ok(block.to_vec())
    });
    engine.recite_raw(passage, audio, 16000, |raw| {
        let event = serde_json::from_value(raw.clone())?;
        observe(raw, event);
        Ok(())
    })?;
    observe(json!({"type": "finished"}), Event::Finished);
    let Replay {
        progress,
        mut report,
        recording,
        ..
    } = state.into_inner();
    report.marks = progress
        .marks
        .values()
        .map(|(at, c)| format!("{}:{}={}", at.ayah, at.word, c.names().0))
        .collect();
    report.recording = json!({
        "name": scenario.name,
        "start": scenario.start,
        "words": selection.words.iter().map(|(_, at)| at).collect::<Vec<_>>(),
        "steps": recording.steps,
        "checkpoints": recording.checkpoints,
    });
    Ok(report)
}

/// What the reader shows after an event. The web app must reach the same state
/// from the same events.
#[derive(PartialEq)]
struct Snapshot {
    stage: String,
    shown: Vec<String>,
    marks: Vec<String>,
}

/// Tilawa's events for one scenario and the reader states they produced.
#[derive(Default)]
struct Recording {
    steps: Vec<Value>,
    checkpoints: Vec<Value>,
    last: Option<Snapshot>,
}

impl Recording {
    /// Keeps a checkpoint only when the state changed, so fixtures stay small.
    fn step(&mut self, ms: u64, event: Value, snapshot: Snapshot) {
        self.steps.push(json!({"ms": ms, "event": event}));
        if self.last.as_ref() != Some(&snapshot) {
            self.checkpoints.push(json!({
                "after": self.steps.len() - 1,
                "stage": snapshot.stage,
                "shown": snapshot.shown,
                "marks": snapshot.marks,
            }));
            self.last = Some(snapshot);
        }
    }
}

fn key(at: Location) -> String {
    format!("{}:{}:{}", at.surah.0, at.ayah, at.word)
}

fn snapshot(take: Take, progress: &Progress, selection: &Selection) -> Snapshot {
    let place = |place: Place| match place {
        Place::Finding => "finding".to_owned(),
        Place::Ambiguous => "ambiguous".to_owned(),
        Place::Elsewhere(at) => format!("elsewhere {}", key(at)),
        Place::Following => "following".to_owned(),
    };
    let stage = match take {
        Take::Ready => "ready".to_owned(),
        Take::Preparing => "preparing".to_owned(),
        Take::Loading => "loading".to_owned(),
        Take::Listening(_, Tracking::Waiting, _) => "waiting".to_owned(),
        Take::Listening(_, Tracking::Update(at, delay), _) => {
            format!("{} {}", place(at), delay.as_millis())
        }
        Take::Finishing(_) => "finishing".to_owned(),
        Take::Review => "review".to_owned(),
        Take::Denied => "denied".to_owned(),
        Take::Failed => "failed".to_owned(),
    };
    // Sorted, so both readers list marks the same way whatever their ids.
    let marks: BTreeSet<String> = progress
        .marks
        .values()
        .map(|(at, c)| format!("{} {}", key(*at), c.names().0))
        .collect();
    Snapshot {
        stage,
        shown: selection
            .words
            .iter()
            .filter(|(_, at)| progress.shown(selection, *at))
            .map(|(_, at)| key(*at))
            .collect(),
        marks: marks.into_iter().collect(),
    }
}

/// Drops what neither reader uses: alternative candidates and diagnostics.
fn trim(event: Value) -> Value {
    match event {
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .filter(|(name, _)| {
                    [
                        "type",
                        "state",
                        "timeMs",
                        "observed",
                        "withdrawn",
                        "id",
                        "errorClass",
                        "confidence",
                        "location",
                        "due",
                        "madd",
                        "rms",
                    ]
                    .contains(&name.as_str())
                })
                .map(|(name, value)| match (name.as_str(), value) {
                    ("observed", Value::Array(candidates)) => (
                        name,
                        Value::Array(
                            candidates
                                .into_iter()
                                .take(1)
                                .map(|c| json!({"word": c["word"], "span": c["span"]}))
                                .collect(),
                        ),
                    ),
                    (_, value) => (name, value),
                })
                .collect(),
        ),
        other => other,
    }
}

/// Writes the recordings as an Elm module, since elm-test cannot read files.
fn write_fixtures(dir: &Path, recordings: &[Value]) -> Result<()> {
    let entries: Vec<String> = recordings
        .iter()
        .map(|r| {
            let text = serde_json::to_string(r)?;
            Ok(format!(
                "\"{}\"",
                text.replace('\\', "\\\\").replace('"', "\\\"")
            ))
        })
        .collect::<Result<_>>()?;
    let module = format!(
        "module Replays exposing (recordings)\n\n{{-| Generated by desktop/examples/replay.rs --record. Do not edit.\n-}}\n\n\nrecordings : List String\nrecordings =\n    [ {}\n    ]\n",
        entries.join("\n    , ")
    );
    fs::write(dir.join("Replays.elm"), module)?;
    Ok(())
}
