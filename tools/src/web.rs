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

/// The commit the web app is built from, shown in Settings. The web deploys
/// from every push to main, so it has no release version of its own.
fn commit() -> Result<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--short=7", "HEAD"])
        .output()?;
    ensure!(output.status.success(), "git rev-parse failed");
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

pub fn build() -> Result<()> {
    let site = Path::new("build/site");
    // Stale bundles would otherwise be included in the download list.
    if site.exists() {
        fs::remove_dir_all(site)?;
    }
    super::prepare_assets(Some(site))?;
    // Generated indexes and the Elm bundle that the TypeScript imports.
    fs::create_dir_all("build/web")?;
    copy_files(Path::new("src/main/assets/notices"), &site.join("notices"))?;
    fs::copy("web/HifzMark.svg", site.join("HifzMark.svg"))?;
    fs::copy(
        "web/manifest.webmanifest",
        site.join("manifest.webmanifest"),
    )?;
    copy_files(Path::new("web/icons"), &site.join("icons"))?;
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
            [
                "book/pages/",
                "book/glyphs/",
                "reference/",
                "models/",
                "ort/",
            ]
            .iter()
            .any(|prefix| f.path.starts_with(prefix))
        });
    write_index("offline", offline)?;

    // A relative program path resolves against the parent directory on Linux but
    // against current_dir on macOS, so pass an absolute one.
    let status = Command::new(fs::canonicalize("web/node_modules/.bin/elm")?)
        .args([
            "make",
            "src/Main.elm",
            "--optimize",
            "--output",
            "../build/web/elm.js",
        ])
        .current_dir("web")
        .status()?;
    ensure!(status.success(), "elm make failed with {status}");
    // Elm's bundle assigns its global through `this`, which is undefined in an ES module.
    let elm = fs::read_to_string("build/web/elm.js")?;
    let end = elm.rfind("}(this));").context("Elm bundle footer")?;
    fs::write(
        "build/web/elm.js",
        format!("{}}}(globalThis));\n", &elm[..end]),
    )?;

    run("bun", &["run", "--cwd", "web", "tsc"])?;
    // Split Tilawa into its own chunk so the reader opens before it downloads.
    run(
        "bun",
        &[
            "build",
            "web/main.ts",
            "--define",
            &format!("COMMIT={}", serde_json::to_string(&commit()?)?),
            "--target",
            "browser",
            "--minify",
            "--splitting",
            "--outdir",
            "build/site",
            "--chunk-naming",
            "chunks/[name]-[hash].[ext]",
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
    shell.extend(catalog(site, &site.join("chunks"))?);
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
