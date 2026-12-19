//! Signs native releases. The apps install an update only when its checksums
//! carry this signature, so the key stays on the publisher's machine and never
//! reaches CI: a stolen GitHub token alone can't ship an update.
use anyhow::{Context, Result, ensure};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde::Deserialize;
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

const ASSETS: [&str; 6] = [
    "Hifz.apk",
    "Hifz-Linux-x64.AppImage",
    "Hifz-Windows-x64.zip",
    "Hifz-macOS.zip",
    "Hifz-iOS-unsigned.ipa",
    "Hifz-iOS-simulator.zip",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Draft {
    is_draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
}

fn key_path() -> Result<PathBuf> {
    env::var_os("HIFZ_RELEASE_KEY")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("HOME").map(|home| Path::new(&home).join(".config/hifz/release-key.pk8"))
        })
        .context("Set HOME or HIFZ_RELEASE_KEY")
}

fn load() -> Result<Ed25519KeyPair> {
    let path = key_path()?;
    let pkcs8 = fs::read(&path).with_context(|| format!("Reading {}", path.display()))?;
    Ed25519KeyPair::from_pkcs8(&pkcs8).map_err(|e| anyhow::anyhow!("Invalid release key: {e}"))
}

/// Creates the signing key once and prints the public half for `src/update.rs`.
pub fn key() -> Result<()> {
    let path = key_path()?;
    ensure!(!path.exists(), "{} already exists", path.display());
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|e| anyhow::anyhow!("Generating the key: {e}"))?;
    fs::create_dir_all(path.parent().context("Key directory")?)?;
    let mut file = fs::OpenOptions::new();
    file.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    file.open(&path)?.write_all(pkcs8.as_ref())?;
    let pair = load()?;
    println!("Wrote {}. Back it up.", path.display());
    println!("PUBLIC_KEY = {:?}", pair.public_key().as_ref());
    Ok(())
}

/// The bytes the apps verify: the tag binds the checksums to one version, so an
/// old signed release can't be replayed under a newer tag.
fn message(tag: &str, sums: &[u8]) -> Vec<u8> {
    [format!("{tag}\n").as_bytes(), sums].concat()
}

fn gh(args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("gh")
        .args(args)
        .args(["--repo", "sharno/hifz"])
        .output()?;
    ensure!(
        output.status.success(),
        "gh {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output.stdout)
}

/// Signs the checksums of a draft release that CI finished, then publishes it.
pub fn publish(tag: &str) -> Result<()> {
    let manifest = fs::read_to_string("Cargo.toml")?;
    let version = manifest
        .lines()
        .find_map(|line| line.strip_prefix("version = \""))
        .and_then(|rest| rest.strip_suffix('"'))
        .context("Cargo.toml version")?;
    ensure!(
        tag == format!("v{version}"),
        "{tag} doesn't match Cargo.toml {version}"
    );
    let pair = load()?;
    let release: Draft =
        serde_json::from_slice(&gh(&["release", "view", tag, "--json", "isDraft,assets"])?)?;
    ensure!(release.is_draft, "{tag} is already published");
    let uploaded: Vec<&str> = release
        .assets
        .iter()
        .filter(|asset| asset.state == "uploaded")
        .map(|asset| asset.name.as_str())
        .collect();
    let missing: Vec<&str> = ASSETS
        .into_iter()
        .chain(["SHA256SUMS"])
        .filter(|name| !uploaded.contains(name))
        .collect();
    ensure!(missing.is_empty(), "{tag} is missing {missing:?}");
    let dir = Path::new("build/release").join(tag);
    fs::create_dir_all(&dir)?;
    let dir_arg = dir.to_str().context("Release directory")?;
    gh(&[
        "release",
        "download",
        tag,
        "--pattern",
        "SHA256SUMS",
        "--dir",
        dir_arg,
        "--clobber",
    ])?;
    let sums = fs::read(dir.join("SHA256SUMS"))?;
    let listed = String::from_utf8(sums.clone())?;
    ensure!(
        ASSETS.iter().all(|name| listed
            .lines()
            .any(|line| line.ends_with(&format!("  {name}")))),
        "SHA256SUMS doesn't list every build"
    );
    let signature = dir.join("SHA256SUMS.sig");
    fs::write(&signature, pair.sign(&message(tag, &sums)).as_ref())?;
    gh(&[
        "release",
        "upload",
        tag,
        signature.to_str().context("Signature path")?,
        "--clobber",
    ])?;
    gh(&["release", "edit", tag, "--draft=false", "--latest"])?;
    println!("Published {tag}");
    Ok(())
}
