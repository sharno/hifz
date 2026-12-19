#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod audio;
mod install;

use hifz_desktop::engine;

use anyhow::{Context, Result};
use book::{Page, Surah, Verse};
use crossbeam_channel::{Sender, bounded, unbounded};
use hifz::{Host, Microphone, practice::Selection, ui, update::Installer};
use std::{
    cell::Cell,
    env, fs,
    path::{Path, PathBuf},
    thread,
};

struct Desktop {
    root: PathBuf,
    bookmark: PathBuf,
    requests: Sender<audio::Request>,
    stop: Cell<Option<Sender<()>>>,
    updater: Option<install::Updater>,
}

impl Host for Desktop {
    fn read(&self, path: &str) -> Result<Vec<u8>> {
        Ok(fs::read(self.root.join("book").join(path))?)
    }
    fn save(&self, page: Page, verse: Verse) -> Result<()> {
        fs::create_dir_all(self.bookmark.parent().context("Missing data directory")?)?;
        fs::write(&self.bookmark, serde_json::to_vec(&(page, verse))?)?;
        Ok(())
    }
    fn microphone(&self) -> Option<&dyn Microphone> {
        Some(self)
    }
    fn installer(&self) -> Option<&dyn Installer> {
        self.updater.as_ref().map(|u| u as &dyn Installer)
    }
}

impl Microphone for Desktop {
    fn begin(&self, selection: &Selection) -> Result<()> {
        let (cancel, stop) = bounded(1);
        let passage = engine::Passage {
            surah: selection.surah.0,
            first: selection.first,
            last: selection.last,
        };
        self.requests.send(audio::Request { passage, stop })?;
        self.stop.set(Some(cancel));
        Ok(())
    }
    fn stop(&self) -> Result<()> {
        // Disconnecting cancels even if the worker is still loading the models.
        self.stop.take();
        Ok(())
    }
}

fn resume(path: &Path) -> (Page, Verse) {
    fs::read(path)
        .ok()
        .and_then(|data| serde_json::from_slice::<(Page, Verse)>(&data).ok())
        .filter(|(page, verse)| {
            (1..=604).contains(&page.0)
                && (1..=114).contains(&verse.surah.0)
                && (1..=286).contains(&verse.ayah)
        })
        .unwrap_or((Page(1), Verse::first(Surah(1))))
}

fn main() -> Result<()> {
    let exe = env::current_exe()?;
    let root = exe
        .parent()
        .context("Missing application directory")?
        .to_owned();
    let mut args = env::args_os().skip(1);
    let check = args
        .next()
        .filter(|arg| arg == "--check-recitation")
        .map(|_| args.next().context("Missing test recording"))
        .transpose()?;
    let bookmark = dirs::data_local_dir()
        .context("Missing data directory")?
        .join("com.sharno.hifz/bookmark.json");
    let (page, verse) = resume(&bookmark);
    let (requests, worker) = unbounded();
    let updater = install::Updater::detect(&root, env::var_os("APPIMAGE").map(PathBuf::from));
    if let Some(updater) = &updater {
        updater.clean();
    }
    let host = Desktop {
        root: root.clone(),
        bookmark,
        requests,
        stop: Cell::default(),
        updater,
    };
    let app = ui::app(Box::new(host), page, verse)?;
    let handle = app.handle();
    let thread = thread::Builder::new()
        .name("tilawa".into())
        .stack_size(8 * 1024 * 1024);
    if let Some(clip) = check {
        // Rune's window close can exit the process immediately. Finish both
        // recognition checks before letting the first frame request a quit.
        thread
            .spawn(move || engine::verify(&root, Path::new(&clip)))?
            .join()
            .map_err(|_| anyhow::anyhow!("Recognition worker crashed"))??;
        app.on_frame_drawn(move |_| handle.quit()).run();
        return Ok(());
    }
    thread.spawn(move || {
        audio::worker(&root, worker, |event| {
            handle.update(move |reader, _| reader.deliver(event));
        })
    })?;
    app.run();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restores_saved_ayah_and_recovers_from_invalid_data() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let bookmark = directory.path().join("bookmark.json");
        let (requests, _) = unbounded();
        let host = Desktop {
            root: directory.path().to_owned(),
            bookmark: bookmark.clone(),
            requests,
            stop: Cell::default(),
            updater: None,
        };
        let expected = (
            Page(22),
            Verse {
                surah: Surah(2),
                ayah: 142,
            },
        );
        host.save(expected.0, expected.1)?;
        assert_eq!(resume(&bookmark), expected);
        fs::write(&bookmark, "[999,{\"surah\":2,\"ayah\":1}]")?;
        assert_eq!(resume(&bookmark), (Page(1), Verse::first(Surah(1))));
        Ok(())
    }
}
