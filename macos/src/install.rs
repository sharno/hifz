//! Puts a verified release in place of the running Mac app bundle.
use anyhow::{Context, Result, ensure};
use hifz::update::{Handoff, Installer, Package, replace};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

/// The `.app` folder this process runs from.
pub struct Bundle(PathBuf);

impl Bundle {
    pub fn detect(exe: &Path) -> Option<Self> {
        let bundle = exe.ancestors().nth(3)?;
        // Gatekeeper runs quarantined downloads from a read-only random copy,
        // which can't be replaced. Those keep the browser download.
        let movable = bundle.extension().is_some_and(|ext| ext == "app")
            && !bundle.to_string_lossy().contains("/AppTranslocation/");
        movable.then(|| {
            let bundle = Self(bundle.to_owned());
            let _ = fs::remove_dir_all(bundle.staging());
            bundle
        })
    }

    /// Beside the bundle, so the swap is a rename on one volume.
    fn staging(&self) -> PathBuf {
        self.0.with_file_name(".Hifz-update")
    }
}

impl Installer for Bundle {
    fn downloads(&self) -> Result<PathBuf> {
        Ok(env::temp_dir().join("hifz-update"))
    }

    fn install(&self, package: Package) -> Result<Handoff> {
        self.unpack(package.path())?;
        Ok(Handoff::Relaunch)
    }
}

impl Bundle {
    /// Swaps this bundle for the one in the release zip.
    fn unpack(&self, zip: &Path) -> Result<()> {
        let staging = self.staging();
        let _ = fs::remove_dir_all(&staging);
        fs::create_dir_all(&staging)?;
        // The app downloaded the zip itself, so it carries no quarantine flag
        // and the new bundle opens without a Gatekeeper prompt.
        let status = Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(zip)
            .arg(&staging)
            .status()?;
        ensure!(status.success(), "Extracting the update failed");
        let new = staging.join("Hifz.app");
        ensure!(
            new.join("Contents/MacOS/Hifz").is_file(),
            "The update has no Hifz.app"
        );
        let status = Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(&new)
            .status()?;
        ensure!(
            status.success(),
            "The new bundle's code signature is broken"
        );
        replace(&self.0, &new, &staging.join("Hifz-old.app")).context("Swapping Hifz.app")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(program: &str, args: &[&Path]) -> Result<()> {
        ensure!(
            Command::new(program).args(args).status()?.success(),
            "{program} failed"
        );
        Ok(())
    }

    /// An ad hoc signed bundle whose executable records its version.
    fn bundle(at: &Path, version: &str) -> Result<()> {
        let exe = at.join("Contents/MacOS/Hifz");
        fs::create_dir_all(exe.parent().context("MacOS")?)?;
        fs::copy("/usr/bin/true", &exe)?;
        fs::create_dir_all(at.join("Contents/Resources"))?;
        fs::write(at.join("Contents/Resources/version.txt"), version)?;
        run(
            "/usr/bin/codesign",
            &[
                Path::new("--force"),
                Path::new("--sign"),
                Path::new("-"),
                at,
            ],
        )
    }

    #[test]
    fn replaces_the_bundle_and_keeps_it_when_the_update_is_broken() -> Result<()> {
        let dir = env::temp_dir().join(format!("hifz-bundle-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let installed = dir.join("Applications/Hifz.app");
        bundle(&installed, "old")?;
        let release = dir.join("release/Hifz.app");
        bundle(&release, "new")?;
        let zip = dir.join("Hifz-macOS.zip");
        run(
            "/usr/bin/ditto",
            &[
                Path::new("-c"),
                Path::new("-k"),
                Path::new("--keepParent"),
                &release,
                &zip,
            ],
        )?;

        let app = Bundle::detect(&installed.join("Contents/MacOS/Hifz")).context("bundle")?;
        app.unpack(&zip)?;
        assert_eq!(
            fs::read_to_string(installed.join("Contents/Resources/version.txt"))?,
            "new"
        );
        run(
            "/usr/bin/codesign",
            &[Path::new("--verify"), Path::new("--strict"), &installed],
        )?;

        // A zip without a bundle leaves the installed app alone.
        let empty = dir.join("empty.zip");
        run(
            "/usr/bin/ditto",
            &[
                Path::new("-c"),
                Path::new("-k"),
                &dir.join("release/Hifz.app/Contents/MacOS"),
                &empty,
            ],
        )?;
        assert!(app.unpack(&empty).is_err());
        assert_eq!(
            fs::read_to_string(installed.join("Contents/Resources/version.txt"))?,
            "new"
        );

        // The next launch clears what the swap left beside the bundle.
        assert!(Bundle::detect(&installed.join("Contents/MacOS/Hifz")).is_some());
        assert!(!dir.join("Applications/.Hifz-update").exists());
        assert!(
            Bundle::detect(Path::new(
                "/private/var/folders/x/AppTranslocation/y/Hifz.app/Contents/MacOS/Hifz"
            ))
            .is_none()
        );
        fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
