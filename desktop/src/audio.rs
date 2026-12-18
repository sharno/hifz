use anyhow::{Context, Result, bail};
use cpal::{
    Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use crossbeam_channel::{Receiver, Sender, TryRecvError, bounded, select_biased};
use hifz::practice::Event;
use hifz_desktop::engine::{Engine, Model, Passage};
use std::{cell::OnceCell, path::Path};

pub struct Request {
    pub passage: Passage,
    pub stop: Receiver<()>,
}

pub fn worker(root: &Path, requests: Receiver<Request>, deliver: impl Fn(Event)) {
    // QuickJS and both ONNX sessions live exclusively on this worker. The
    // worker holds no Rune state and never blocks the window or audio thread.
    let loaded = OnceCell::new();
    for request in requests {
        let result = listen(&request, root, &loaded, &deliver);
        match result {
            Ok(()) => deliver(Event::Finished),
            Err(e) => {
                eprintln!("Recitation: {e:#}");
                deliver(
                    if e.downcast_ref::<cpal::Error>()
                        .is_some_and(|e| e.kind() == ErrorKind::PermissionDenied)
                    {
                        Event::Denied
                    } else {
                        Event::Failed
                    },
                );
            }
        }
    }
}

fn listen(
    request: &Request,
    root: &Path,
    loaded: &OnceCell<Engine>,
    deliver: impl Fn(Event),
) -> Result<()> {
    let engine = match loaded.get() {
        Some(engine) => engine,
        None => {
            deliver(Event::Loading);
            let engine = Engine::load(root, Model::SHIPPED)?;
            deliver(Event::Starting);
            loaded.get_or_init(|| engine)
        }
    };
    // Stop may have been pressed while loading. Never open the mic afterwards.
    if !matches!(request.stop.try_recv(), Err(TryRecvError::Empty)) {
        return Ok(());
    }
    let (stream, rate, blocks, errors) = microphone()?;
    stream.play()?;
    deliver(Event::Listening);
    let mut energy = 0.;
    let mut count = 0;
    let measured = audio(stream, &request.stop, blocks, errors).inspect(|block| {
        if let Ok(samples) = block {
            energy += samples.iter().map(|x| x * x).sum::<f32>();
            count += samples.len();
            if count >= rate as usize / 10 {
                deliver(Event::Level {
                    rms: (energy / count as f32).sqrt(),
                });
                energy = 0.;
                count = 0;
            }
        }
    });
    engine.recite(request.passage, measured, rate, &deliver)
}

type Samples = Receiver<Vec<f32>>;
type Failures = Receiver<anyhow::Error>;

fn microphone() -> Result<(Stream, u32, Samples, Failures)> {
    let device = cpal::default_host()
        .default_input_device()
        .context("No microphone")?;
    let config = device.default_input_config()?;
    let rate = config.sample_rate();
    let (samples, blocks) = bounded(128);
    let (failure, errors) = bounded(1);
    let stream = match config.sample_format() {
        SampleFormat::I16 => capture::<i16>(&device, config.into(), samples, failure),
        SampleFormat::I32 => capture::<i32>(&device, config.into(), samples, failure),
        SampleFormat::F32 => capture::<f32>(&device, config.into(), samples, failure),
        SampleFormat::U16 => capture::<u16>(&device, config.into(), samples, failure),
        other => bail!("Unsupported microphone format {other}"),
    }?;
    Ok((stream, rate, blocks, errors))
}

// Drop capture as soon as Stop arrives, but finish processing the last
// few blocks already recorded so the final word isn't cut off on slow PCs.
fn audio(
    stream: impl Sized,
    stop: &Receiver<()>,
    blocks: Samples,
    errors: Failures,
) -> impl Iterator<Item = Result<Vec<f32>>> {
    let mut capture = Some(stream);
    std::iter::from_fn(move || {
        if capture.is_some() {
            select_biased! {
                recv(errors) -> error => return Some(Err(error.unwrap_or_else(|_| anyhow::anyhow!("Microphone disconnected")))),
                recv(stop) -> _ => drop(capture.take()),
                recv(blocks) -> samples => return Some(samples.context("Microphone disconnected")),
            }
        }
        blocks.try_recv().ok().map(Ok)
    })
}

fn mono<T: SizedSample>(frames: &[T], channels: usize) -> Vec<f32>
where
    f32: FromSample<T>,
{
    frames
        .chunks_exact(channels)
        .map(|frame| frame.iter().map(|&v| v.to_sample::<f32>()).sum::<f32>() / channels as f32)
        .collect()
}

fn capture<T: SizedSample>(
    device: &Device,
    config: StreamConfig,
    samples: Sender<Vec<f32>>,
    failure: Sender<anyhow::Error>,
) -> Result<Stream>
where
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels);
    let overload = failure.clone();
    Ok(device.build_input_stream(
        config,
        move |data: &[T], _| {
            // Never wait on inference or silently turn dropped audio into an omission.
            if samples.try_send(mono(data, channels)).is_err() {
                let _ = overload.try_send(anyhow::anyhow!("Audio queue full"));
            }
        },
        move |error| {
            if !matches!(
                error.kind(),
                ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied
            ) {
                let _ = failure.try_send(error.into());
            }
        },
        None,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_closes_capture_and_drains_the_recorded_tail() -> Result<()> {
        let (cancel, stop) = bounded(1);
        let (samples, blocks) = bounded(2);
        let (failure, errors) = bounded(1);
        samples.send(vec![0.25])?;
        samples.send(vec![0.75])?;
        drop(cancel);
        let mut audio = audio((samples, failure), &stop, blocks, errors);
        assert_eq!(audio.next().transpose()?, Some(vec![0.25]));
        assert_eq!(audio.next().transpose()?, Some(vec![0.75]));
        assert!(audio.next().is_none());
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires the CI virtual microphone"]
    fn virtual_microphone() -> Result<()> {
        anyhow::ensure!(std::env::var("PULSE_SOURCE")? == "hifz.monitor");
        let (stream, rate, blocks, errors) = microphone()?;
        let (_cancel, stop) = bounded(1);
        stream.play()?;
        let data = audio(stream, &stop, blocks, errors)
            .next()
            .context("No capture")??;
        anyhow::ensure!(rate > 0 && !data.is_empty());
        Ok(())
    }

    #[test]
    fn downmixes_and_normalizes_microphone_frames() {
        assert_eq!(mono(&[0.5_f32, 0.25, -0.5, 0.5], 2), [0.375, 0.0]);
        assert_eq!(mono(&[i16::MIN, 0, 16384], 1), [-1., 0., 0.5]);
    }
}
