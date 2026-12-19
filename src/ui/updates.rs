use super::*;
use crate::update::{self, CURRENT, Declined, Latest, Package, Update};
use std::{fs, path::PathBuf, thread};

#[derive(Debug, PartialEq)]
enum Status {
    Idle,
    Checking,
    Current,
    Available(Update),
    Downloading(Update, u8),
    /// Android's install prompt is showing.
    Confirming(Update),
    Failed(Failure),
}

#[derive(Debug, PartialEq)]
enum Failure {
    Check,
    /// Downloading, verifying, or installing failed. The browser still works.
    Install(Update),
    Browser,
}

/// How this build puts an update in place: the Android host installs it,
/// the desktop preview opens the browser.
#[derive(Clone, Copy)]
enum Delivery {
    Install,
    Browser,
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
        match self.status {
            Status::Available(_)
            | Status::Downloading(..)
            | Status::Confirming(_)
            | Status::Failed(Failure::Install(_)) => true,
            Status::Idle
            | Status::Checking
            | Status::Current
            | Status::Failed(Failure::Check | Failure::Browser) => false,
        }
    }

    pub(super) fn request(&mut self) {
        let app = self.app.clone();
        self.status = match thread::Builder::new()
            .name("release-check".into())
            .spawn(move || {
                let status = match update::check() {
                    Ok(Latest::Current) => Status::Current,
                    Ok(Latest::Newer(update)) => Status::Available(update),
                    Err(_) => Status::Failed(Failure::Check),
                };
                app.update(move |s, _| s.updates.status = status);
            }) {
            Ok(_) => Status::Checking,
            Err(_) => Status::Failed(Failure::Check),
        };
    }

    fn download(&mut self, update: Update, dir: PathBuf) {
        let app = self.app.clone();
        let started = update.clone();
        self.status = match thread::Builder::new()
            .name("release-download".into())
            .spawn(move || {
                let progress = app.clone();
                let mut shown = 0;
                let mut report = |received: u64| {
                    let percent = (received * 100 / update.bytes.max(1)).min(100) as u8;
                    // One redraw per percent keeps a 200 MB download from flooding the UI.
                    if percent != shown {
                        shown = percent;
                        let update = update.clone();
                        progress.update(move |s, _| {
                            if let Status::Downloading(current, _) = &s.updates.status
                                && *current == update
                            {
                                s.updates.status = Status::Downloading(update, percent);
                            }
                        });
                    }
                };
                let result = update::download(
                    update::RELEASES,
                    &update::PUBLIC_KEY,
                    &update,
                    &dir,
                    &mut report,
                );
                app.update(move |s, _| s.downloaded(result));
            }) {
            Ok(_) => Status::Downloading(started, 0),
            Err(_) => Status::Failed(Failure::Install(started)),
        };
    }
}

impl Reader {
    fn delivery(&self) -> Delivery {
        match self.host.installer() {
            Some(_) => Delivery::Install,
            None => Delivery::Browser,
        }
    }

    /// Runs once at launch: drops a package an earlier run left behind, then
    /// looks for a newer release so the picker can show Update on its own.
    pub(super) fn check_for_updates(&mut self) {
        if let Some(dir) = self.host.installer().and_then(|i| i.downloads().ok()) {
            let _ = fs::remove_dir_all(dir);
        }
        self.updates.request();
    }

    fn install_update(&mut self, update: Update) {
        match self.host.installer().map(|i| i.downloads()) {
            Some(Ok(dir)) => self.updates.download(update, dir),
            Some(Err(_)) | None => self.updates.status = Status::Failed(Failure::Install(update)),
        }
    }

    fn downloaded(&mut self, result: Result<Package>) {
        // A result for a download the user no longer waits on changes nothing.
        let update = match &self.updates.status {
            Status::Downloading(update, _) => update.clone(),
            Status::Idle
            | Status::Checking
            | Status::Current
            | Status::Available(_)
            | Status::Confirming(_)
            | Status::Failed(_) => return,
        };
        let installed = result.and_then(|package| match self.host.installer() {
            Some(installer) => installer.install(package),
            None => Err(anyhow::anyhow!("This build can't install updates")),
        });
        self.updates.status = match installed {
            Ok(()) => Status::Confirming(update),
            Err(e) => {
                eprintln!("Hifz update failed: {e:#}");
                Status::Failed(Failure::Install(update))
            }
        };
    }

    /// The system install prompt closed without installing.
    pub fn declined(&mut self, declined: Declined) {
        let update = match &self.updates.status {
            Status::Confirming(update) => update.clone(),
            Status::Idle
            | Status::Checking
            | Status::Current
            | Status::Available(_)
            | Status::Downloading(..)
            | Status::Failed(_) => return,
        };
        self.updates.status = match declined {
            Declined::Cancelled => Status::Available(update),
            Declined::Failed => Status::Failed(Failure::Install(update)),
        };
    }

    pub(super) fn settings(&self, lang: Language, height: f32, style: PageStyle) -> El {
        let delivery = self.delivery();
        let (en, ar) = match (&self.updates.status, delivery) {
            (Status::Idle, _) => ("Tap to check GitHub", "اضغط للتحقّق من GitHub"),
            (Status::Checking, _) => ("Checking for updates…", "جارٍ البحث عن تحديثات…"),
            (Status::Current, _) => ("You’re up to date", "لديك أحدث إصدار"),
            (Status::Available(_), Delivery::Install) => {
                ("A new version is ready", "يتوفّر إصدار جديد")
            }
            (Status::Available(_), Delivery::Browser) => {
                ("Download in your browser", "نزّل التحديث من المتصفّح")
            }
            (Status::Downloading(..), _) => ("Downloading the update…", "جارٍ تنزيل التحديث…"),
            (Status::Confirming(_), _) => ("Confirm to finish updating", "أكّد لإكمال التحديث"),
            (Status::Failed(Failure::Check), _) => {
                ("Couldn’t check. Try again.", "تعذّر التحقّق. أعد المحاولة.")
            }
            (Status::Failed(Failure::Install(_)), _) => (
                "Couldn’t install. Download it in your browser.",
                "تعذّر التثبيت. نزّله من المتصفّح.",
            ),
            (Status::Failed(Failure::Browser), _) => {
                ("Couldn’t open the browser", "تعذّر فتح المتصفّح")
            }
        };
        let sized = |verb: &str, update: &Update| {
            format!(
                "{verb} {} · {} {}",
                update.version,
                update.megabytes(),
                lang.pick("MB", "م.ب")
            )
        };
        let control = match (&self.updates.status, delivery) {
            (Status::Available(update), Delivery::Install) => {
                let chosen = update.clone();
                action(
                    "install-update",
                    sized(lang.pick("Install", "تثبيت"), update),
                )
                .on_press(move |s: &mut Reader| s.install_update(chosen.clone()))
            }
            (Status::Available(update), Delivery::Browser)
            | (Status::Failed(Failure::Install(update)), _) => {
                let url = update.browser_url();
                action(
                    "download-update",
                    sized(lang.pick("Download", "تنزيل"), update),
                )
                .on_press(move |s: &mut Reader, tx: &mut Tx| {
                    let failed = |s: &mut Reader| {
                        s.updates.status = Status::Failed(Failure::Browser);
                    };
                    if tx
                        .open_url_then(&url, move |s: &mut Reader, result, _| {
                            if result.is_err() {
                                failed(s);
                            }
                        })
                        .is_err()
                    {
                        failed(s);
                    }
                })
            }
            (Status::Downloading(_, percent), _) => {
                action("update-progress", format!("{percent}%")).disabled(true)
            }
            (Status::Confirming(_), _) => action(
                "update-progress",
                lang.pick("Installing…", "جارٍ التثبيت…").into(),
            )
            .disabled(true),
            (
                Status::Idle
                | Status::Checking
                | Status::Current
                | Status::Failed(Failure::Check | Failure::Browser),
                _,
            ) => action(
                "check-updates",
                lang.pick("Check for updates", "البحث عن تحديثات").into(),
            )
            .disabled(self.updates.status == Status::Checking)
            .on_press(|s: &mut Reader| s.updates.request()),
        };
        // Each language names itself, in its own script.
        let languages = choices([Language::English, Language::Arabic].map(|choice| Choice {
            key: choice.code(),
            lang: choice.code(),
            title: choice.pick("English", "العربية"),
            selected: choice == lang,
            pick: Box::new(move |s: &mut Reader| {
                s.language = Some(choice);
                if let Err(error) = choice.save() {
                    eprintln!("Could not save language: {error}");
                }
            }),
        }));
        let styles = choices(
            [
                (PageStyle::Full, lang.pick("Mushaf page", "صفحة المصحف")),
                (PageStyle::Compact, lang.pick("Larger text", "خط أكبر")),
            ]
            .map(|(choice, title)| Choice {
                key: choice.code(),
                lang: lang.code(),
                title,
                selected: choice == style,
                pick: Box::new(move |s: &mut Reader| {
                    s.page_style = Some(choice);
                    if let Err(error) = choice.save() {
                        eprintln!("Could not save page style: {error}");
                    }
                }),
            }),
        );
        let checks = choices(
            [
                (Checks::Words, lang.pick("Words", "الكلمات")),
                (Checks::Letters, lang.pick("+ Letters", "+ الحروف")),
                (Checks::Tajweed, lang.pick("+ Tajweed", "+ التجويد")),
            ]
            .map(|(choice, title)| Choice {
                key: choice.name(),
                lang: lang.code(),
                title,
                selected: choice == self.checks,
                pick: Box::new(move |s: &mut Reader| {
                    s.checks = choice;
                    if let Err(error) = choice.save() {
                        eprintln!("Could not save checks: {error}");
                    }
                }),
            }),
        );
        col()
            .w_full()
            .h_full()
            .center()
            .gap(((height - 359.) / 9.).clamp(2., 18.))
            // Takes the free space so every control sits within thumb reach.
            .child(el().grow(1.))
            .child(label(lang.pick("Settings", "الإعدادات"), 20., 600., PINE))
            .child(languages)
            .child(label(
                lang.pick("Page style", "شكل الصفحة"),
                14.,
                500.,
                MUTED,
            ))
            .child(styles)
            .child(label(
                lang.pick("Check recitation for", "تصحيح التلاوة"),
                14.,
                500.,
                MUTED,
            ))
            .child(checks)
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

struct Choice {
    key: &'static str,
    lang: &'static str,
    title: &'static str,
    selected: bool,
    pick: Box<dyn Fn(&mut Reader)>,
}

/// A row of buttons for one setting, the chosen one filled.
fn choices<const N: usize>(options: [Choice; N]) -> El {
    options.into_iter().fold(
        row().dir(rune::Direction::Ltr).w_full().gap(6.),
        |row, choice| {
            let ink = if choice.selected { 0xffffff } else { PINE };
            row.child(
                el().key(choice.key)
                    .lang(choice.lang)
                    .role("button")
                    .label(choice.title)
                    .grow(1.)
                    .h(48.)
                    .radius(16.)
                    .center()
                    .fill(Color::srgb(if choice.selected { PINE } else { 0xe5ede6 }))
                    .child(label(choice.title, 16., 600., ink))
                    .on_press(choice.pick),
            )
        },
    )
}

fn action(key: &'static str, title: String) -> El {
    el().key(key)
        .role("button")
        .label(title.clone())
        .center()
        .child(label(title, 15., 600., 0xffffff))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::tap;
    use rune::{Env, Runtime};
    use semver::Version;
    use std::cell::RefCell;

    struct Installing {
        outcome: fn() -> Result<()>,
        installed: RefCell<Vec<PathBuf>>,
    }

    impl Host for Installing {
        fn read(&self, path: &str) -> Result<Vec<u8>> {
            crate::Local.read(path)
        }
        fn save(&self, _: Page, _: Verse) -> Result<()> {
            Ok(())
        }
        fn microphone(&self) -> Option<&dyn crate::Microphone> {
            None
        }
        fn installer(&self) -> Option<&dyn update::Installer> {
            Some(self)
        }
    }

    impl update::Installer for Installing {
        fn downloads(&self) -> Result<PathBuf> {
            Ok(std::env::temp_dir().join("hifz-ui-test-downloads"))
        }
        fn install(&self, package: Package) -> Result<()> {
            self.installed.borrow_mut().push(package.path().to_owned());
            (self.outcome)()
        }
    }

    fn update() -> Update {
        Update {
            version: Version::new(1, 2, 3),
            bytes: 42_000_000,
        }
    }

    fn settings(host: Box<dyn Host>, status: Status) -> Result<Runtime<Reader>> {
        let state = Reader::new(host, Page(1), Verse::first(Surah(1)))?;
        let mut rt = Runtime::new(state, view, (320., 568.), Env::new(false, 2.));
        rt.state.updates.status = status;
        rt.frame(0.);
        tap(&mut rt, "settings", 0.1)?;
        Ok(rt)
    }

    fn installing(outcome: fn() -> Result<()>) -> Box<Installing> {
        Box::new(Installing {
            outcome,
            installed: RefCell::new(Vec::new()),
        })
    }

    #[test]
    fn browser_builds_download_the_matching_package() -> Result<()> {
        let mut rt = settings(Box::new(crate::Local), Status::Idle)?;
        assert!(rt.find("check-updates").is_some());
        tap(&mut rt, "back", 0.1)?;
        assert!(rt.state.screen == Screen::Picker);
        rt.state.updates.status = Status::Available(update());
        rt.frame(0.);
        tap(&mut rt, "settings", 0.1)?;
        assert!(rt.find("install-update").is_none());
        assert!(rt.take_url_requests().is_empty());
        tap(&mut rt, "download-update", 0.1)?;
        assert_eq!(
            rt.take_url_requests(),
            vec!["https://github.com/sharno/hifz/releases/download/v1.2.3/Hifz.apk".to_owned()]
        );
        Ok(())
    }

    #[test]
    fn a_verified_download_opens_the_install_prompt() -> Result<()> {
        let host = installing(|| Ok(()));
        let mut rt = settings(host, Status::Downloading(update(), 40))?;
        assert!(rt.find("update-progress").is_some());
        rt.update(|s, _| s.downloaded(Ok(Package::verified("Hifz.apk".into()))));
        assert_eq!(rt.state.updates.status, Status::Confirming(update()));
        Ok(())
    }

    #[test]
    fn failed_or_declined_installs_offer_another_way() -> Result<()> {
        // A bad signature never reaches the installer and falls back to the browser.
        let mut rt = settings(installing(|| Ok(())), Status::Downloading(update(), 99))?;
        rt.update(|s, _| s.downloaded(Err(anyhow::anyhow!("unsigned"))));
        assert_eq!(
            rt.state.updates.status,
            Status::Failed(Failure::Install(update()))
        );
        rt.frame(1.);
        assert!(rt.find("download-update").is_some());

        // Android: cancelling the system prompt offers Install again; an error offers the browser.
        let mut rt = settings(installing(|| Ok(())), Status::Downloading(update(), 99))?;
        rt.update(|s, _| s.downloaded(Ok(Package::verified("Hifz.apk".into()))));
        assert_eq!(rt.state.updates.status, Status::Confirming(update()));
        rt.update(|s, _| s.declined(Declined::Cancelled));
        assert_eq!(rt.state.updates.status, Status::Available(update()));
        rt.frame(1.);
        assert!(rt.find("install-update").is_some());
        rt.state.updates.status = Status::Confirming(update());
        rt.update(|s, _| s.declined(Declined::Failed));
        assert_eq!(
            rt.state.updates.status,
            Status::Failed(Failure::Install(update()))
        );

        // A late result from an abandoned step changes nothing.
        rt.state.updates.status = Status::Current;
        rt.update(|s, _| s.downloaded(Ok(Package::verified("Hifz.apk".into()))));
        rt.update(|s, _| s.declined(Declined::Cancelled));
        assert_eq!(rt.state.updates.status, Status::Current);

        let mut rt = settings(
            installing(|| anyhow::bail!("read-only")),
            Status::Downloading(update(), 99),
        )?;
        rt.update(|s, _| s.downloaded(Ok(Package::verified("Hifz.apk".into()))));
        assert_eq!(
            rt.state.updates.status,
            Status::Failed(Failure::Install(update()))
        );
        Ok(())
    }
}
