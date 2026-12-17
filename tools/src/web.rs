use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

fn run(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program).args(args).status()?;
    ensure!(status.success(), "{program} failed with {status}");
    Ok(())
}

pub(super) fn copy_files(source: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;
    for file in fs::read_dir(source)? {
        let file = file?;
        if file.file_type()?.is_file() {
            fs::copy(file.path(), dest.join(file.file_name()))?;
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct Asset {
    path: String,
    bytes: u64,
    sha256: String,
}

fn catalog(site: &Path, dir: &Path) -> Result<Vec<Asset>> {
    fs::read_dir(dir)?.try_fold(Vec::new(), |mut files, entry| {
        let path = entry?.path();
        if path.is_dir() {
            files.extend(catalog(site, &path)?);
        } else {
            let mut hash = Sha256::new();
            let bytes = std::io::copy(&mut fs::File::open(&path)?, &mut hash)?;
            files.push(Asset {
                path: path
                    .strip_prefix(site)?
                    .to_str()
                    .context("asset name")?
                    .replace('\\', "/"),
                sha256: format!("{:x}", hash.finalize()),
                bytes,
            });
        }
        Ok(files)
    })
}

fn write_index(name: &str, mut files: Vec<Asset>) -> Result<()> {
    files.sort_by(|a, b| a.path.cmp(&b.path));
    fs::write(
        format!("build/web/{name}.json"),
        serde_json::to_vec(&files)?,
    )?;
    Ok(())
}

pub fn build() -> Result<()> {
    let site = Path::new("build/site");
    // Stale bundles would otherwise be included in the download list.
    if site.exists() {
        fs::remove_dir_all(site)?;
    }
    super::prepare_assets(Some(site))?;
    copy_files(Path::new("src/main/assets/notices"), &site.join("notices"))?;
    copy_files(&super::rune_path()?.join("assets/web"), site)?;
    fs::copy("macos/HifzMark.svg", site.join("HifzMark.svg"))?;
    fs::copy(
        "web/manifest.webmanifest",
        site.join("manifest.webmanifest"),
    )?;
    copy_files(Path::new("web/icons"), &site.join("icons"))?;

    // Keep bindgen's declarations and snippets out of the published directory.
    // Bun resolves the generated imports and bundles them into the browser entry.
    run(
        "cargo",
        &[
            "build",
            "--locked",
            "--release",
            "--target",
            "wasm32-unknown-unknown",
            "--lib",
            "--target-dir",
            "target/web",
        ],
    )?;
    run(
        "wasm-bindgen",
        &[
            "--target",
            "web",
            "--out-dir",
            "build/web",
            "--out-name",
            "app",
            "target/web/wasm32-unknown-unknown/release/hifz.wasm",
        ],
    )?;
    fs::copy("build/web/app_bg.wasm", site.join("app_bg.wasm"))?;
    run("bun", &["install", "--cwd", "web", "--frozen-lockfile"])?;
    let ort = Path::new("web/node_modules/onnxruntime-web/dist");
    fs::create_dir_all(site.join("ort"))?;
    for ext in ["wasm", "mjs"] {
        let file = format!("ort-wasm-simd-threaded.jsep.{ext}");
        fs::copy(ort.join(&file), site.join("ort").join(file))?;
    }
    let (offline, mut shell) = catalog(site, site)?
        .into_iter()
        .filter(|f| !f.path.starts_with("notices/"))
        .partition::<Vec<_>, _>(|f| {
            ["book/pages/", "reference/", "models/", "ort/"]
                .iter()
                .any(|prefix| f.path.starts_with(prefix))
        });
    write_index("offline", offline)?;
    // Use the decoded size for progress and pin both boot requests to this build.
    // Pages may cache compressed JS and Wasm independently across deployments.
    let wasm = shell
        .iter()
        .find(|a| a.path == "app_bg.wasm")
        .context("reader asset")?;
    run("bun", &["run", "--cwd", "web", "tsc"])?;
    run(
        "bun",
        &[
            "build",
            "web/main.ts",
            "--define",
            &format!("READER={}", serde_json::to_string(wasm)?),
            "--target",
            "browser",
            "--minify",
            "--outfile",
            "build/site/main.js",
        ],
    )?;
    let main = fs::read(site.join("main.js"))?;
    let index = fs::read_to_string("web/index.html")?
        .replace("MAIN_SHA256", &format!("{:x}", Sha256::digest(&main)));
    fs::write(site.join("index.html"), &index)?;
    for (path, data) in [
        ("main.js", main.as_slice()),
        ("index.html", index.as_bytes()),
    ] {
        shell.push(Asset {
            path: path.into(),
            bytes: u64::try_from(data.len())?,
            sha256: format!("{:x}", Sha256::digest(data)),
        });
    }
    write_index("shell", shell)?;
    run(
        "bun",
        &["run", "--cwd", "web", "tsc", "-p", "tsconfig.worker.json"],
    )?;
    run(
        "bun",
        &[
            "build",
            "web/sw.ts",
            "--target",
            "browser",
            "--format=iife",
            "--minify",
            "--outfile",
            "build/site/sw.js",
        ],
    )
}
