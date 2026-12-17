use anyhow::{Result, ensure};
use std::{fs, path::Path, process::Command};

fn run(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program).args(args).status()?;
    ensure!(status.success(), "{program} failed with {status}");
    Ok(())
}

fn copy_files(source: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;
    for file in fs::read_dir(source)? {
        let file = file?;
        if file.file_type()?.is_file() {
            fs::copy(file.path(), dest.join(file.file_name()))?;
        }
    }
    Ok(())
}

pub fn build() -> Result<()> {
    let site = Path::new("build/site");
    super::prepare_assets(Some(site))?;
    let book = Path::new(super::OUTPUT);
    copy_files(book, &site.join("book"))?;
    copy_files(&book.join("pages"), &site.join("book/pages"))?;
    copy_files(Path::new("src/main/assets/notices"), &site.join("notices"))?;
    copy_files(&super::rune_path()?.join("assets/web"), site)?;
    fs::copy("macos/Icon.svg", site.join("Icon.svg"))?;
    fs::copy("web/index.html", site.join("index.html"))?;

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
    run("bun", &["run", "--cwd", "web", "tsc"])?;
    run(
        "bun",
        &[
            "build",
            "web/main.ts",
            "--target",
            "browser",
            "--minify",
            "--outfile",
            "build/site/main.js",
        ],
    )?;
    let ort = Path::new("web/node_modules/onnxruntime-web/dist");
    fs::create_dir_all(site.join("ort"))?;
    for ext in ["wasm", "mjs"] {
        let file = format!("ort-wasm-simd-threaded.jsep.{ext}");
        fs::copy(ort.join(&file), site.join("ort").join(file))?;
    }
    Ok(())
}
