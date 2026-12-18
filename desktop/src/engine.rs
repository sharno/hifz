//! Native ONNX bridge for Tilawa's embedded SDK, shared by the two desktop hosts.
use anyhow::{Context, Result, bail, ensure};
use hifz::practice::Event;
use ort::{
    session::Session,
    value::{DynValue, Tensor, TensorElementType},
};
use rquickjs::{
    ArrayBuffer, CatchResultExt, Ctx, Exception, Function, Object, Promise, Runtime, TypedArray,
    function::MutFn,
};
use std::{env, fs, path::Path};

const VERIFIER: &str = "tilawa-v5-word-microscope-int8@1/model.onnx";

/// Tilawa's listeners: 25 MB and 68 MB. Both report the same mistake types.
#[derive(Clone, Copy, Debug)]
pub enum Model {
    Lite,
    Full,
}

impl Model {
    pub const SHIPPED: Self = Self::Full;
    fn tier(self) -> &'static str {
        match self {
            Self::Lite => "lite",
            Self::Full => "full",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Lite => "tilawa-v3-lite-c16-l256-int8@1/model.onnx",
            Self::Full => "tilawa-v3-full-c16-l256-int8@1/model.onnx",
        }
    }
}

fn input(feed: Object<'_>) -> Result<(String, DynValue)> {
    let name = feed.get("name")?;
    let shape: Vec<i64> = feed.get("dims")?;
    let data: ArrayBuffer = feed.get("data")?;
    let kind: String = feed.get("type")?;
    // SAFETY: QuickJS only runs on this worker. Copy each slice into Rust
    // storage before calling any JS function or reading another JS property.
    let tensor = match kind.as_str() {
        "float32" => Tensor::from_array((
            shape,
            unsafe { data.as_slice::<f32>() }
                .map_err(|e| anyhow::anyhow!("{e:?}"))?
                .to_vec(),
        ))?
        .into_dyn(),
        "int64" => Tensor::from_array((
            shape,
            unsafe { data.as_slice::<i64>() }
                .map_err(|e| anyhow::anyhow!("{e:?}"))?
                .to_vec(),
        ))?
        .into_dyn(),
        _ => bail!("Unsupported input {kind}"),
    };
    Ok((name, tensor))
}

fn infer<'js>(
    ctx: Ctx<'js>,
    model: &mut Session,
    feeds: Vec<Object<'js>>,
) -> Result<Vec<Object<'js>>> {
    let inputs = feeds.into_iter().map(input).collect::<Result<Vec<_>>>()?;
    model
        .run(inputs)?
        .iter()
        .map(|(name, value)| {
            let (kind, shape, bytes) = match value.dtype().tensor_type() {
                Some(TensorElementType::Float32) => {
                    let (dims, values) = value.try_extract_tensor::<f32>()?;
                    ("float32", dims, ArrayBuffer::new_copy(ctx.clone(), values)?)
                }
                Some(TensorElementType::Int64) => {
                    let (dims, values) = value.try_extract_tensor::<i64>()?;
                    ("int64", dims, ArrayBuffer::new_copy(ctx.clone(), values)?)
                }
                other => bail!("Unsupported output {name}: {other:?}"),
            };
            let out = Object::new(ctx.clone())?;
            out.set("name", name)?;
            out.set("type", kind)?;
            out.set("dims", shape.to_vec())?;
            out.set("data", bytes)?;
            Ok(out)
        })
        .collect()
}

fn backend<'js>(ctx: &Ctx<'js>, path: &Path) -> Result<Function<'js>> {
    let mut model = Session::builder()?
        .with_intra_threads(1)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .commit_from_file(path)?;
    Ok(Function::new(
        ctx.clone(),
        MutFn::new(move |ctx: Ctx<'js>, feeds: Vec<Object<'js>>| {
            infer(ctx.clone(), &mut model, feeds)
                .map_err(|e| Exception::throw_message(&ctx, &e.to_string()))
        }),
    )?)
}

#[derive(Clone, Copy)]
pub struct Passage {
    pub surah: u8,
    pub first: u16,
    pub last: u16,
}

pub struct Engine(rquickjs::Context);

impl Engine {
    pub fn load(root: &Path, model: Model) -> Result<Self> {
        let library = format!(
            "{}onnxruntime{}",
            env::consts::DLL_PREFIX,
            env::consts::DLL_SUFFIX
        );
        ort::init_from(root.join(library))?.commit();
        let rt = Runtime::new()?;
        rt.set_max_stack_size(2 * 1024 * 1024);
        let context = rquickjs::Context::full(&rt)?;
        let offline = root.join("book/offline");
        let sdk = fs::read(root.join("tilawa-embedded.js"))?;
        let reference = fs::read_to_string(offline.join("reference/ref-v3.json"))?;
        context.with(|ctx| -> Result<()> {
            let models = Object::new(ctx.clone())?;
            for key in [model.key(), VERIFIER] {
                models.set(key, backend(&ctx, &offline.join(key))?)?;
            }
            ctx.eval::<(), _>(sdk).catch(&ctx).map_err(|e| anyhow::anyhow!("{e}"))?;
            // Pass a function as the SDK's opaque model handle. Both models
            // are mandatory here, even though the SDK treats v5 as optional.
            let setup: Function = ctx.eval(r#"(async (models, reference, tier) => {
                const loaded = new Set();
                const engine = await Tilawa.create({
                    tier, models: "v3", telemetry: false, recordEvidence: false
                }, {
                    loadText: () => reference,
                    loadModel({key}) {
                        if (!Object.hasOwn(models, key)) throw Error(key);
                        loaded.add(key);
                        return models[key];
                    },
                    run: (model, feeds) => model(feeds),
                    release() {}
                });
                if (loaded.size !== 2) throw Error("Missing Tilawa verifier");
                globalThis.begin = (surah, fromAyah, toAyah) => {
                    const session = engine.startMemorization({surah, fromAyah, toAyah},
                        {confirm: {after: "next-word"}, pronunciation: true});
                    return {
                        push: async (data, rate) => JSON.stringify(await session.pushAudio(data, rate)),
                        end: async () => JSON.stringify(await session.end()),
                        dispose: () => session.dispose()
                    };
                };
            })"#)?;
            setup.call::<_, Promise>((models, reference, model.tier())).and_then(|p| p.finish::<()>())
                .catch(&ctx).map_err(|e| anyhow::anyhow!("{e}"))
        })?;
        Ok(Self(context))
    }

    pub fn recite(
        &self,
        passage: Passage,
        audio: impl Iterator<Item = Result<Vec<f32>>>,
        rate: u32,
        mut deliver: impl FnMut(Event),
    ) -> Result<()> {
        self.recite_raw(passage, audio, rate, |event| {
            deliver(serde_json::from_value(event)?);
            Ok(())
        })
    }

    /// Like `recite`, with each event as Tilawa sent it. The replay records these.
    pub fn recite_raw(
        &self,
        passage: Passage,
        audio: impl Iterator<Item = Result<Vec<f32>>>,
        rate: u32,
        mut deliver: impl FnMut(serde_json::Value) -> Result<()>,
    ) -> Result<()> {
        self.0.with(|ctx| {
            let begin: Function = ctx.globals().get("begin")?;
            let session: Object = begin
                .call((passage.surah, passage.first, passage.last))
                .catch(&ctx)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            let push: Function = session.get("push")?;
            let end: Function = session.get("end")?;
            let dispose: Function = session.get("dispose")?;
            let mut receive = |result: rquickjs::Result<Promise>| -> Result<()> {
                let events = result
                    .and_then(|p| p.finish::<String>())
                    .catch(&ctx)
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
                serde_json::from_str::<Vec<serde_json::Value>>(&events)?
                    .into_iter()
                    .try_for_each(&mut deliver)
            };
            let result = audio
                .into_iter()
                .try_for_each(|block| {
                    let samples = TypedArray::<f32>::new(ctx.clone(), block?)?;
                    receive(push.call((samples, rate)))
                })
                .and_then(|()| receive(end.call(())));
            dispose.call::<_, ()>(())?;
            result
        })
    }
}

pub fn verify(root: &Path, clip: &Path) -> Result<()> {
    use hifz::practice::{Check, Lock, Mistake, Verdict};
    let engine = Engine::load(root, Model::SHIPPED)?;
    let mut reader = hound::WavReader::open(clip)?;
    let spec = reader.spec();
    ensure!(
        spec.sample_rate == 16000 && spec.channels == 1,
        "Invalid clip format"
    );
    let samples = reader
        .samples::<i16>()
        .map(|s| s.map(|v| f32::from(v) / 32768.))
        .collect::<hound::Result<Vec<_>>>()?;
    let blocks = samples.chunks(1600);
    ensure!(blocks.len() > 159, "Incomplete Yā-Sīn clip");
    let passage = Passage {
        surah: 36,
        first: 1,
        last: 12,
    };
    for omit in [false, true] {
        let audio = blocks
            .clone()
            .enumerate()
            .filter(|(i, _)| !omit || !(98..159).contains(i))
            .map(|(_, samples)| Ok(samples.to_vec()));
        let mut aligned = false;
        let mut skipped = false;
        engine
            .recite(passage, audio, spec.sample_rate, |event| match event {
                Event::Position {
                    state: Lock::Locked,
                    observed,
                    ..
                } => {
                    aligned |= observed.first().is_some_and(|c| c.word.ayah == 5);
                }
                Event::Checker(Verdict {
                    location,
                    reason: Mistake::SkippedPassage,
                    state,
                    due,
                    ..
                }) if location.ayah == 3 && location.word == 1 => {
                    skipped |= matches!(state, Check::Confirmed)
                        || (matches!(state, Check::Suspected) && due);
                }
                _ => {}
            })
            .context("checking Yā-Sīn")?;
        ensure!(
            aligned && skipped == omit,
            "Expected omitted={omit}, got aligned={aligned}, skipped={skipped}"
        );
    }
    Ok(())
}
