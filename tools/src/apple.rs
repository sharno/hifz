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
                    "macos/HifzMark.svg",
                    "--out",
                    &name,
                ],
            )?;
        }
    }
    run(
        "iconutil",
        &[
            "-c",
            "icns",
            set,
            "-o",
            &format!("{RESOURCES}/HifzMark.icns"),
        ],
    )
}

pub enum Mac {
    Host,
    Universal,
}
pub enum Ios {
    Device,
    Simulator,
}

fn library(triple: Option<&str>) -> Result<std::path::PathBuf> {
    let target = env::var_os("CARGO_TARGET_DIR")
        .map_or_else(|| std::path::PathBuf::from("target"), Into::into);
    let mut build = Command::new("cargo");
    build.args(["build", "--locked", "--release", "-p", "hifz-macos"]);
    if let Some(triple) = triple {
        build.args(["--target", triple]);
    }
    ensure!(build.status()?.success(), "Apple library build failed");
    Ok(target
        .join(triple.unwrap_or_default())
        .join("release")
        .canonicalize()?)
}

fn resources(dir: &str) -> Result<()> {
    for (src, name) in [
        (super::OUTPUT, "book"),
        ("src/main/assets/notices", "notices"),
        (
            "macos/.build/release/Tilawa_Tilawa.bundle",
            "Tilawa_Tilawa.bundle",
        ),
    ] {
        run("ditto", &[src, &format!("{dir}/{name}")])?;
    }
    Ok(())
}

fn plist(platform: &str, dir: &str) -> Result<()> {
    let path = format!("{dir}/Info.plist");
    fs::copy(format!("{platform}/Info.plist"), &path)?;
    if let Ok(build) = env::var("GITHUB_RUN_NUMBER") {
        run(
            "plutil",
            &["-replace", "CFBundleVersion", "-string", &build, &path],
        )?;
    }
    if let Ok(tag) = env::var("TAG")
        && !tag.is_empty()
    {
        let version = tag
            .trim_start_matches('v')
            .split(['-', '+'])
            .next()
            .unwrap_or_default();
        ensure!(
            version.split('.').all(|n| n.parse::<u32>().is_ok()),
            "Expected a numeric release tag"
        );
        run(
            "plutil",
            &[
                "-replace",
                "CFBundleShortVersionString",
                "-string",
                version,
                &path,
            ],
        )?;
    }
    run("plutil", &["-lint", &path])
}

pub fn macos(platform: Mac) -> Result<()> {
    ensure!(cfg!(target_os = "macos"), "Build Hifz.app on macOS");
    super::assets()?;
    let native = library(None)?;
    let libs = match platform {
        Mac::Host => native,
        Mac::Universal => {
            ensure!(
                cfg!(target_arch = "aarch64"),
                "Build universal on Apple Silicon"
            );
            let intel = library(Some("x86_64-apple-darwin"))?;
            let fat = std::path::Path::new("build/universal");
            fs::create_dir_all(fat)?;
            let status = Command::new("lipo")
                .arg("-create")
                .args([native, intel].map(|dir| dir.join("libhifz_macos.a")))
                .arg("-output")
                .arg(fat.join("libhifz_macos.a"))
                .status()?;
            ensure!(status.success(), "Cannot combine Rust libraries");
            fat.canonicalize()?
        }
    };
    let arch: &[&str] = match platform {
        Mac::Host => &[],
        Mac::Universal => &["--arch", "arm64", "--arch", "x86_64"],
    };
    run(
        "swift",
        &[
            &[
                "build",
                "--package-path",
                "macos",
                "--disable-automatic-resolution",
                "--build-system",
                "swiftbuild",
                "-c",
                "release",
                "-Xlinker",
                &format!("-L{}", libs.display()),
            ][..],
            arch,
        ]
        .concat(),
    )?;
    fs::create_dir_all("build/Hifz.app/Contents/MacOS")?;
    fs::create_dir_all(RESOURCES)?;
    plist("macos", "build/Hifz.app/Contents")?;
    fs::copy(
        "macos/.build/release/Hifz",
        "build/Hifz.app/Contents/MacOS/Hifz",
    )?;
    resources(RESOURCES)?;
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

pub fn ios(platform: Ios) -> Result<()> {
    let (rust, swift, sdk, dir) = match platform {
        Ios::Device => (
            "aarch64-apple-ios",
            "arm64-apple-ios16.0",
            "iphoneos",
            "build/Payload/Hifz.app",
        ),
        Ios::Simulator => (
            "aarch64-apple-ios-sim",
            "arm64-apple-ios16.0-simulator",
            "iphonesimulator",
            "build/simulator/Hifz.app",
        ),
    };
    let output = Command::new("xcrun")
        .args(["--sdk", sdk, "--show-sdk-path"])
        .output()?;
    ensure!(output.status.success(), "Install Xcode with the {sdk} SDK");
    let path = String::from_utf8(output.stdout)?;
    super::assets()?;
    let libs = library(Some(rust))?;
    // SwiftPM compiles Package.swift for macOS before cross-compiling Hifz.
    // Pass the iOS SDK to the target only, leaving the host SDK intact.
    run(
        "swift",
        &[
            "build",
            "--package-path",
            "macos",
            "--disable-automatic-resolution",
            "--build-system",
            "native",
            "--product",
            "Hifz",
            "--triple",
            swift,
            "--sdk",
            path.trim(),
            "-c",
            "release",
            "-Xlinker",
            &format!("-L{}", libs.display()),
        ],
    )?;
    fs::create_dir_all(dir)?;
    fs::copy("macos/.build/release/Hifz", format!("{dir}/Hifz"))?;
    plist("ios", dir)?;
    resources(dir)?;
    for (size, scale) in [("120", "2"), ("180", "3")] {
        run(
            "sips",
            &[
                "-s",
                "format",
                "png",
                "-Z",
                size,
                "web/icons/hifz_mark-180.png",
                "--out",
                &format!("{dir}/Icon@{scale}x.png"),
            ],
        )?;
    }
    match platform {
        Ios::Device => run(
            "ditto",
            &[
                "-c",
                "-k",
                "--keepParent",
                "build/Payload",
                "build/Hifz-iOS-unsigned.ipa",
            ],
        ),
        Ios::Simulator => run("codesign", &["--force", "--sign", "-", dir]),
    }
}
