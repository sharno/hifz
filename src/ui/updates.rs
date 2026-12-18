use super::*;
use semver::Version;
use serde::Deserialize;
use std::{thread, time::Duration};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const PACKAGE: &str = if cfg!(target_os = "android") {
    "Hifz.apk"
} else if cfg!(all(target_os = "ios", target_abi = "sim")) {
    "Hifz-iOS-simulator.zip"
} else if cfg!(target_os = "ios") {
    "Hifz-iOS-unsigned.ipa"
} else if cfg!(target_os = "macos") {
    "Hifz-macOS.zip"
} else if cfg!(target_os = "windows") {
    "Hifz-Windows-x64.zip"
} else {
    "Hifz-Linux-x64.AppImage"
};

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    state: String,
}

#[derive(Debug, PartialEq)]
enum Status {
    Idle,
    Checking,
    Current,
    Packaging(Version),
    Available { version: Version, megabytes: u64 },
    Failed,
    BrowserFailed,
}

fn compare(release: Release, installed: &Version) -> Result<Status> {
    let version = Version::parse(release.tag_name.strip_prefix('v').context("release tag")?)?;
    if version <= *installed || !version.pre.is_empty() {
        return Ok(Status::Current);
    }
    // GitHub publishes the tag before CI has finished signing and attaching the files.
    Ok(
        match release
            .assets
            .iter()
            .find(|asset| asset.name == PACKAGE && asset.state == "uploaded" && asset.size > 0)
        {
            Some(asset) => Status::Available {
                version,
                megabytes: asset.size.div_ceil(1_000_000),
            },
            None => Status::Packaging(version),
        },
    )
}

fn check() -> Result<Status> {
    let mut response = ureq::get("https://api.github.com/repos/sharno/hifz/releases/latest")
        .header("User-Agent", "Hifz")
        .config()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .call()?;
    let body = response
        .body_mut()
        .with_config()
        .limit(1_000_000)
        .read_to_vec()?;
    compare(serde_json::from_slice(&body)?, &Version::parse(CURRENT)?)
}

pub(super) struct Updates {
    app: rune::AppHandle<Reader>,
    status: Status,
}

impl Updates {
    pub(super) fn new(app: rune::AppHandle<Reader>) -> Self {
        Self {
            app,
            status: Status::Idle,
        }
    }

    pub(super) fn available(&self) -> bool {
        matches!(self.status, Status::Available { .. })
    }

    fn request(&mut self) {
        let app = self.app.clone();
        self.status = match thread::Builder::new()
            .name("release-check".into())
            .spawn(move || {
                let result = check().unwrap_or(Status::Failed);
                app.update(move |s, _| s.updates.status = result);
            }) {
            Ok(_) => Status::Checking,
            Err(_) => Status::Failed,
        };
    }

    pub(super) fn settings(&self, lang: Language, height: f32) -> El {
        let (en, ar) = match &self.status {
            Status::Idle => ("Tap to check GitHub", "اضغط للتحقّق من GitHub"),
            Status::Checking => ("Checking for updates…", "جارٍ البحث عن تحديثات…"),
            Status::Current => ("You’re up to date", "لديك أحدث إصدار"),
            Status::Packaging(_) => (
                "Build in progress. Check later.",
                "جارٍ تجهيز التحديث. تحقّق لاحقًا.",
            ),
            Status::Available { .. } if PACKAGE == "Hifz-iOS-unsigned.ipa" => {
                ("Sign the IPA before installing", "وقّع ملف IPA قبل التثبيت")
            }
            Status::Available { .. } => ("Download in your browser", "نزّل التحديث من المتصفّح"),
            Status::Failed => ("Couldn’t check. Try again.", "تعذّر التحقّق. أعد المحاولة."),
            Status::BrowserFailed => ("Couldn’t open the browser", "تعذّر فتح المتصفّح"),
        };
        let control = match &self.status {
            Status::Available { version, megabytes } => {
                let url = format!(
                    "https://github.com/sharno/hifz/releases/download/v{version}/{PACKAGE}"
                );
                let title = format!(
                    "{} {version} · {megabytes} {}",
                    lang.pick("Download", "تنزيل"),
                    lang.pick("MB", "م.ب")
                );
                el().key("download-update")
                    .role("button")
                    .label(title.clone())
                    .center()
                    .child(label(title, 15., 600., 0xffffff))
                    .on_press(move |s: &mut Reader, tx: &mut Tx| {
                        if tx
                            .open_url_then(&url, |s: &mut Reader, result, _| {
                                if result.is_err() {
                                    s.updates.status = Status::BrowserFailed;
                                }
                            })
                            .is_err()
                        {
                            s.updates.status = Status::BrowserFailed;
                        }
                    })
            }
            Status::Idle
            | Status::Checking
            | Status::Current
            | Status::Packaging(_)
            | Status::Failed
            | Status::BrowserFailed => el()
                .key("check-updates")
                .role("button")
                .label(lang.pick("Check for updates", "البحث عن تحديثات"))
                .center()
                .child(label(
                    lang.pick("Check for updates", "البحث عن تحديثات"),
                    15.,
                    600.,
                    0xffffff,
                ))
                .disabled(self.status == Status::Checking)
                .on_press(|s: &mut Reader| s.updates.request()),
        };
        let languages = [Language::English, Language::Arabic].into_iter().fold(
            row().dir(rune::Direction::Ltr).w_full().gap(6.),
            |row, choice| {
                let selected = choice == lang;
                let title = choice.pick("English", "العربية");
                row.child(
                    el().key(choice.code())
                        .lang(choice.code())
                        .role("button")
                        .label(title)
                        .grow(1.)
                        .h(48.)
                        .radius(16.)
                        .center()
                        .fill(Color::srgb(if selected { PINE } else { 0xe5ede6 }))
                        .child(label(
                            title,
                            16.,
                            600.,
                            if selected { 0xffffff } else { PINE },
                        ))
                        .on_press(move |s: &mut Reader| {
                            s.language = Some(choice);
                            if let Err(error) = choice.save() {
                                eprintln!("Could not save language: {error}");
                            }
                        }),
                )
            },
        );
        col()
            .w_full()
            .h_full()
            .center()
            .gap(((height - 225.) / 5.).clamp(2., 18.))
            .child(label(lang.pick("Settings", "الإعدادات"), 20., 600., PINE))
            .child(languages)
            .child(label(
                format!("{}  {CURRENT}", lang.pick("Hifz", "حفظ")),
                16.,
                600.,
                INK,
            ))
            .child(label(lang.pick(en, ar), 14., 500., MUTED))
            .child(control.w_full().h(48.).radius(16.).fill(Color::srgb(PINE)))
            .child(
                button("back", lang.pick("Back", "رجوع"), Reader::show_picker)
                    .w_full()
                    .fill(Color::srgb(0xe5ede6)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::tap;
    use rune::{Env, Runtime};

    #[test]
    fn settings_waits_for_a_tap_and_downloads_the_matching_build() -> Result<()> {
        let state = Reader::new(Box::new(crate::Local), Page(1), Verse::first(Surah(1)))?;
        let mut rt = Runtime::new(state, view, (320., 568.), Env::new(false, 2.));
        rt.frame(0.);
        tap(&mut rt, "settings", 0.1)?;
        assert_eq!(rt.state.updates.status, Status::Idle);
        assert!(rt.find("check-updates").is_some());
        tap(&mut rt, "back", 0.1)?;
        assert!(rt.state.screen == Screen::Picker);
        rt.state.updates.status = Status::Available {
            version: Version::new(1, 2, 3),
            megabytes: 42,
        };
        rt.frame(0.);
        tap(&mut rt, "settings", 0.1)?;
        assert!(rt.take_url_requests().is_empty());
        tap(&mut rt, "download-update", 0.1)?;
        assert_eq!(
            rt.take_url_requests(),
            vec![format!(
                "https://github.com/sharno/hifz/releases/download/v1.2.3/{PACKAGE}"
            )]
        );
        Ok(())
    }

    #[test]
    fn only_newer_complete_platform_packages_can_be_downloaded() -> Result<()> {
        let installed = Version::new(0, 2, 9);
        let release = |tag: &str, name: &str, state: &str| Release {
            tag_name: tag.into(),
            assets: vec![Asset {
                name: name.into(),
                state: state.into(),
                size: 1_000_001,
            }],
        };
        for tag in ["v0.2.8", "v0.2.9", "v0.2.10-beta.1"] {
            assert_eq!(
                compare(release(tag, PACKAGE, "uploaded"), &installed)?,
                Status::Current
            );
        }
        assert!(compare(release("v1/../bad", PACKAGE, "uploaded"), &installed).is_err());
        let version = Version::new(0, 2, 10);
        for (file, state) in [("other", "uploaded"), (PACKAGE, "starter")] {
            assert_eq!(
                compare(release("v0.2.10", file, state), &installed)?,
                Status::Packaging(version.clone())
            );
        }
        assert_eq!(
            compare(release("v0.2.10", PACKAGE, "uploaded"), &installed)?,
            Status::Available {
                version,
                megabytes: 2
            }
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires GitHub"]
    fn check_live_release() -> Result<()> {
        println!("{:?}", check()?);
        Ok(())
    }
}
