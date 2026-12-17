use anyhow::{Result, ensure};
use std::{env, fs, process::Command};

const APP: &str = "build/Hifz.app";
const RESOURCES: &str = "build/Hifz.app/Contents/Resources";

fn run(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program).args(args).status()?;
    ensure!(status.success(), "{program} failed with {status}");
    Ok(())
}

fn icon() -> Result<()> {
    let set = "build/Hifz.iconset";
    fs::create_dir_all(set)?;
    for size in [16, 32, 128, 256, 512] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            let name = format!("{set}/icon_{size}x{size}{suffix}.png");
            run(
                "sips",
                &[
                    "-s",
                    "format",
                    "png",
                    "-Z",
                    &(scale * size).to_string(),
                    "macos/Icon.svg",
                    "--out",
                    &name,
                ],
            )?;
        }
    }
    run(
        "iconutil",
        &["-c", "icns", set, "-o", &format!("{RESOURCES}/Hifz.icns")],
    )
}

pub fn build() -> Result<()> {
    ensure!(cfg!(target_os = "macos"), "Build Hifz.app on macOS");
    super::assets()?;
    run(
        "cargo",
        &["build", "--locked", "--release", "-p", "hifz-macos"],
    )?;
    let target = env::var_os("CARGO_TARGET_DIR")
        .map_or_else(|| std::path::PathBuf::from("target"), Into::into);
    let libs = target.join("release").canonicalize()?;
    run(
        "swift",
        &[
            "build",
            "--package-path",
            "macos",
            "--disable-automatic-resolution",
            "-c",
            "release",
            "-Xlinker",
            &format!("-L{}", libs.display()),
        ],
    )?;
    fs::create_dir_all("build/Hifz.app/Contents/MacOS")?;
    fs::create_dir_all(RESOURCES)?;
    fs::copy("macos/Info.plist", "build/Hifz.app/Contents/Info.plist")?;
    fs::copy(
        "macos/.build/release/Hifz",
        "build/Hifz.app/Contents/MacOS/Hifz",
    )?;
    for (src, name) in [
        (super::OUTPUT, "book"),
        ("src/main/assets/notices", "notices"),
        (
            "macos/.build/release/Tilawa_Tilawa.bundle",
            "Tilawa_Tilawa.bundle",
        ),
    ] {
        run("ditto", &[src, &format!("{RESOURCES}/{name}")])?;
    }
    icon()?;
    run(
        "macos/.build/release/RecitationCheck",
        &[
            &format!("{RESOURCES}/book/offline"),
            super::clip()?
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("Invalid clip path"))?,
        ],
    )?;
    run("codesign", &["--force", "--sign", "-", APP])?;
    run("codesign", &["--verify", "--strict", APP])
}
