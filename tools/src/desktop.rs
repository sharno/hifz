use super::{OUTPUT, assets, download, web::copy_files};
use anyhow::{Result, ensure};
use std::{env, fs, path::Path, process::Command};

pub fn stage() -> Result<()> {
    assets()?;
    let dest = Path::new("build/native");
    if dest.exists() {
        fs::remove_dir_all(dest)?;
    }
    fs::create_dir_all(dest)?;
    copy_tree(Path::new(OUTPUT), &dest.join("book"))?;
    copy_files(Path::new("src/main/assets/notices"), &dest.join("notices"))?;
    let engine = download(
        "tilawa-embedded.js",
        "https://raw.githubusercontent.com/yazinsai/tilawa/e94d37cf0372e156b63f765798d67d61f3ecd34e/packages/tilawa-swift/Sources/Tilawa/Resources/tilawa-embedded.js",
        "4aff28b04da6e3a88f22a588d5bb4bd042f714b63a2f89469648950f398a492b",
    )?;
    fs::copy(engine, dest.join("tilawa-embedded.js"))?;

    // Use the same ONNX Runtime release as the Android app. The Mac target
    // lets us exercise this host locally alongside the shipped Swift app.
    let (platform, ext, library, digest) = match (env::consts::OS, env::consts::ARCH) {
        ("linux", "x86_64") => (
            "linux-x64",
            "tgz",
            "libonnxruntime.so.1.24.3",
            "4c436a280d650f8bf32c921a2bf4de7c42cc32884c51c90e47de991708bbb5a4",
        ),
        ("windows", "x86_64") => (
            "win-x64",
            "zip",
            "onnxruntime.dll",
            "4fbfb85d0e9de9bb6fb8a9866a7cb477cbad404d889b236931bf3f5d547e5f48",
        ),
        ("macos", "aarch64") => (
            "osx-arm64",
            "tgz",
            "libonnxruntime.1.24.3.dylib",
            "c255663d40755f84b1b86373bdb9870bb65f3a2c3d779b3d7ae31aaa00cebb4f",
        ),
        _ => anyhow::bail!("Unsupported desktop target"),
    };
    let root = format!("onnxruntime-{platform}-1.24.3");
    let name = format!("{root}.{ext}");
    let archive = download(
        &name,
        &format!("https://github.com/microsoft/onnxruntime/releases/download/v1.24.3/{name}"),
        digest,
    )?;
    // Windows ships bsdtar, which also extracts ZIP archives.
    let status = Command::new("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg("build/downloads")
        .status()?;
    ensure!(status.success(), "Extracting ONNX Runtime failed");
    let runtime = Path::new("build/downloads").join(root);
    fs::copy(
        runtime.join("lib").join(library),
        dest.join(format!(
            "{}onnxruntime{}",
            env::consts::DLL_PREFIX,
            env::consts::DLL_SUFFIX
        )),
    )?;
    Ok(())
}

fn copy_tree(source: &Path, dest: &Path) -> Result<()> {
    copy_files(source, dest)?;
    fs::read_dir(source)?.try_for_each(|entry| {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &dest.join(entry.file_name()))?;
        }
        Ok(())
    })
}
