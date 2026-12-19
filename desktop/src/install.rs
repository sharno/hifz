//! Puts a verified release in place of the running Windows or Linux app.
use anyhow::{Context, Result, ensure};
use hifz::update::{Handoff, Installer, Package, replace};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

/// How this copy of Hifz was installed, when it can replace itself.
pub enum Updater {
    /// Linux: the AppImage file the runtime mounted.
    AppImage(PathBuf),
    /// Windows: the folder unpacked from the release zip.
    Folder(PathBuf),
}

const STAGED: &str = ".update";
const OLD: &str = ".old";

impl Updater {
    /// `appimage` is the `APPIMAGE` variable the AppImage runtime sets.
    pub fn detect(root: &Path, appimage: Option<PathBuf>) -> Option<Self> {
        match (env::consts::OS, appimage) {
            ("linux", Some(path)) => Some(Self::AppImage(path)),
            ("windows", _) => Some(Self::Folder(root.to_owned())),
            _ => None,
        }
    }

    /// Removes what the last update left: Windows can't delete a running
    /// executable, so the old files wait for the next launch.
    pub fn clean(&self) {
        if let Self::Folder(root) = self {
            let _ = fs::remove_dir_all(root.join(OLD));
            let _ = fs::remove_dir_all(root.join(STAGED));
        }
    }
}

impl Installer for Updater {
    fn downloads(&self) -> Result<PathBuf> {
        Ok(env::temp_dir().join("hifz-update"))
    }

    fn install(&self, package: Package) -> Result<Handoff> {
        let started = match self {
            Self::AppImage(path) => {
                let staged = path.with_file_name(".Hifz-update.AppImage");
                fs::copy(package.path(), &staged)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))?;
                }
                let backup = path.with_file_name(".Hifz-old.AppImage");
                replace(path, &staged, &backup)?;
                let _ = fs::remove_file(backup);
                path.clone()
            }
            Self::Folder(root) => {
                let staged = root.join(STAGED);
                let _ = fs::remove_dir_all(&staged);
                fs::create_dir_all(&staged)?;
                // Windows ships bsdtar, which also extracts ZIP archives.
                let status = Command::new("tar")
                    .arg("-xf")
                    .arg(package.path())
                    .arg("-C")
                    .arg(&staged)
                    .status()?;
                ensure!(status.success(), "Extracting the update failed");
                swap(root, &staged, &root.join(OLD))?;
                root.join("Hifz.exe")
            }
        };
        // The AppImage's mount ends with this process, so Rune's relaunch of
        // the current executable can't start the new version; start it here.
        Command::new(&started)
            .current_dir(started.parent().context("App folder")?)
            .spawn()?;
        Ok(Handoff::Quit)
    }
}

/// Replaces each top-level entry of `root` with the one in `staged`, moving the
/// old ones to `old`. Any failure restores the entries already swapped, so the
/// folder never mixes two versions.
fn swap(root: &Path, staged: &Path, old: &Path) -> Result<()> {
    let _ = fs::remove_dir_all(old);
    fs::create_dir_all(old)?;
    let names = fs::read_dir(staged)?
        .map(|entry| Ok(entry?.file_name()))
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        names.iter().any(|name| name == "Hifz.exe"),
        "The update has no Hifz.exe"
    );
    names.iter().enumerate().try_for_each(|(done, name)| {
        replace(&root.join(name), &staged.join(name), &old.join(name)).inspect_err(|_| {
            names[..done].iter().rev().for_each(|name| {
                let _ = fs::rename(root.join(name), staged.join(name));
                if old.join(name).exists() {
                    let _ = fs::rename(old.join(name), root.join(name));
                }
            });
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) -> Result<()> {
        fs::create_dir_all(path.parent().context("parent")?)?;
        Ok(fs::write(path, text)?)
    }

    #[test]
    fn swapping_a_folder_replaces_every_entry_and_keeps_the_old_ones() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (root, staged, old) = (
            dir.path().join("app"),
            dir.path().join("new"),
            dir.path().join("old"),
        );
        write(&root.join("Hifz.exe"), "v1")?;
        write(&root.join("book/1.json"), "v1")?;
        write(&root.join("settings.ini"), "kept")?;
        write(&staged.join("Hifz.exe"), "v2")?;
        write(&staged.join("book/1.json"), "v2")?;
        write(&staged.join("onnxruntime.dll"), "v2")?;
        swap(&root, &staged, &old)?;
        assert_eq!(fs::read_to_string(root.join("Hifz.exe"))?, "v2");
        assert_eq!(fs::read_to_string(root.join("book/1.json"))?, "v2");
        assert_eq!(fs::read_to_string(root.join("onnxruntime.dll"))?, "v2");
        assert_eq!(fs::read_to_string(root.join("settings.ini"))?, "kept");
        assert_eq!(fs::read_to_string(old.join("Hifz.exe"))?, "v1");
        Ok(())
    }

    #[test]
    fn an_update_without_the_app_changes_nothing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (root, staged, old) = (
            dir.path().join("app"),
            dir.path().join("new"),
            dir.path().join("old"),
        );
        write(&root.join("Hifz.exe"), "v1")?;
        write(&staged.join("other.exe"), "v2")?;
        assert!(swap(&root, &staged, &old).is_err());
        assert_eq!(fs::read_to_string(root.join("Hifz.exe"))?, "v1");
        assert!(!root.join("other.exe").exists());
        Ok(())
    }
}
