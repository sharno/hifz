//! Finds, downloads and verifies native releases. Hosts that can replace
//! themselves implement [`Installer`]; the rest open the download in a browser.
use anyhow::{Context, Result, ensure};
use ring::{digest, signature};
use semver::Version;
use serde::Deserialize;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

pub(crate) const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub(crate) const PACKAGE: &str = if cfg!(target_os = "android") {
    "Hifz.apk"
} else if cfg!(all(target_os = "ios", target_abi = "sim")) {
    "Hifz-iOS-simulator.zip"
} else if cfg!(target_os = "ios") {
    "Hifz-iOS-unsigned.ipa"
} else if cfg!(target_os = "macos") {
    "Hifz-macOS.zip"
} else if cfg!(target_os = "windows") {
    "Hifz-Windows-x64.zip"
} else {
    "Hifz-Linux-x64.AppImage"
};
pub(crate) const RELEASES: &str = "https://github.com/sharno/hifz/releases";
const LATEST: &str = "https://api.github.com/repos/sharno/hifz/releases/latest";
/// Signs each release's checksums. `cargo run -p xtask -- publish` holds the
/// private half on the publisher's machine.
pub(crate) const PUBLIC_KEY: [u8; 32] = [
    111, 37, 3, 206, 146, 45, 62, 208, 39, 30, 195, 105, 189, 122, 29, 119, 87, 27, 172, 84, 233,
    159, 148, 42, 17, 137, 165, 96, 154, 19, 78, 251,
];

/// A newer release with a build for this platform.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Update {
    pub(crate) version: Version,
    pub(crate) bytes: u64,
}

impl Update {
    pub(crate) fn megabytes(&self) -> u64 {
        self.bytes.div_ceil(1_000_000)
    }
    fn url(&self, base: &str, file: &str) -> String {
        format!("{base}/download/v{}/{file}", self.version)
    }
    pub(crate) fn browser_url(&self) -> String {
        self.url(RELEASES, PACKAGE)
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Latest {
    Current,
    Newer(Update),
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
}

fn compare(release: Release, installed: &Version) -> Result<Latest> {
    let version = Version::parse(release.tag_name.strip_prefix('v').context("release tag")?)?;
    if version <= *installed || !version.pre.is_empty() {
        return Ok(Latest::Current);
    }
    // The publisher signs and publishes a release only after CI attached every build.
    let asset = release
        .assets
        .into_iter()
        .find(|asset| asset.name == PACKAGE)
        .with_context(|| format!("{} has no {PACKAGE}", release.tag_name))?;
    Ok(Latest::Newer(Update {
        version,
        bytes: asset.size,
    }))
}

pub(crate) fn check() -> Result<Latest> {
    let mut response = ureq::get(LATEST)
        .header("User-Agent", "Hifz")
        .config()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .call()?;
    let body = response
        .body_mut()
        .with_config()
        .limit(1_000_000)
        .read_to_vec()?;
    compare(serde_json::from_slice(&body)?, &Version::parse(CURRENT)?)
}

/// A downloaded package whose SHA-256 matched the release's signed checksums.
/// Only [`download`] makes one, so an installer never sees an unverified file.
#[derive(Debug)]
pub struct Package(PathBuf);

impl Package {
    #[cfg(test)]
    pub(crate) fn verified(path: PathBuf) -> Self {
        Self(path)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}

/// What happens after an installer took the package.
#[derive(Debug, PartialEq)]
pub enum Handoff {
    /// The package replaced this app in place; start it again.
    Relaunch,
    /// The installer already started the new version; quit this one.
    Quit,
    /// The system asks the user to confirm and reports back through
    /// [`crate::ui::Reader::declined`] unless the update succeeds.
    Confirm,
}

/// How a system install prompt ended without installing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Declined {
    Cancelled,
    Failed,
}

pub trait Installer {
    /// A writable folder for the download. The app clears it on launch.
    fn downloads(&self) -> Result<PathBuf>;
    fn install(&self, package: Package) -> Result<Handoff>;
}

/// Moves `new` to `target`, keeping the old `target` at `backup`. Renames keep
/// a running app's open files valid, and a failed swap puts the old one back.
pub fn replace(target: &Path, new: &Path, backup: &Path) -> Result<()> {
    let existed = target.exists();
    if existed {
        fs::rename(target, backup).with_context(|| format!("Moving {} aside", target.display()))?;
    }
    fs::rename(new, target)
        .or_else(|error| {
            if existed {
                fs::rename(backup, target)?;
            }
            Err(error)
        })
        .with_context(|| format!("Replacing {}", target.display()))
}

/// The signed bytes: the tag binds the checksums to one version, so an old
/// release can't be replayed under a newer tag. Matches `tools/src/release.rs`.
fn verify(key: &[u8], tag: &str, sums: &[u8], sig: &[u8]) -> Result<()> {
    let message = [format!("{tag}\n").as_bytes(), sums].concat();
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(&message, sig)
        .map_err(|_| anyhow::anyhow!("The release checksums aren't signed by Hifz"))
}

fn checksum(sums: &[u8], name: &str) -> Result<[u8; 32]> {
    let line = std::str::from_utf8(sums)?
        .lines()
        .find_map(|line| line.strip_suffix(name)?.strip_suffix("  "))
        .with_context(|| format!("SHA256SUMS lists no {name}"))?;
    ensure!(line.len() == 64, "Malformed checksum for {name}");
    let digits = line
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair)?, 16).context("hex"))
        .collect::<Result<Vec<u8>>>()?;
    digits
        .try_into()
        .map_err(|_| anyhow::anyhow!("checksum length"))
}

fn fetch(url: &str, limit: u64) -> Result<Vec<u8>> {
    Ok(ureq::get(url)
        .header("User-Agent", "Hifz")
        .config()
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .call()?
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()?)
}

/// Streams the package to `part`, reporting bytes received, and returns its SHA-256.
fn save(url: &str, part: &Path, bytes: u64, progress: &mut dyn FnMut(u64)) -> Result<[u8; 32]> {
    let response = ureq::get(url)
        .header("User-Agent", "Hifz")
        .config()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build()
        .call()?;
    let mut body = response
        .into_body()
        .into_with_config()
        .limit(bytes)
        .reader();
    let mut file = fs::File::create(part)?;
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut buffer = vec![0; 256 * 1024];
    let mut received = 0;
    loop {
        let read = body.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
        file.write_all(&buffer[..read])?;
        received += read as u64;
        progress(received);
    }
    file.sync_all()?;
    ensure!(
        received == bytes,
        "Download ended at {received} of {bytes} bytes"
    );
    hash.finish().as_ref().try_into().context("SHA-256 length")
}

/// Downloads this platform's build of `update` into `dir` and checks it
/// against the signed checksums before handing it out.
pub(crate) fn download(
    base: &str,
    key: &[u8],
    update: &Update,
    dir: &Path,
    progress: &mut dyn FnMut(u64),
) -> Result<Package> {
    let tag = format!("v{}", update.version);
    let sums = fetch(&update.url(base, "SHA256SUMS"), 64 * 1024)?;
    let sig = fetch(&update.url(base, "SHA256SUMS.sig"), 1024)?;
    verify(key, &tag, &sums, &sig)?;
    let expected = checksum(&sums, PACKAGE)?;
    fs::create_dir_all(dir)?;
    let part = dir.join(format!("{PACKAGE}.part"));
    let actual = save(&update.url(base, PACKAGE), &part, update.bytes, progress)?;
    ensure!(
        actual == expected,
        "{PACKAGE} doesn't match its signed checksum"
    );
    let path = dir.join(PACKAGE);
    fs::rename(&part, &path)?;
    Ok(Package(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use std::{io::BufRead, net::TcpListener, thread};

    fn release(tag: &str, name: &str) -> Release {
        Release {
            tag_name: tag.into(),
            assets: vec![Asset {
                name: name.into(),
                size: 1_000_001,
            }],
        }
    }

    #[test]
    fn only_newer_stable_releases_with_this_build_are_updates() -> Result<()> {
        let installed = Version::new(0, 2, 9);
        for tag in ["v0.2.8", "v0.2.9", "v0.2.10-beta.1"] {
            assert_eq!(compare(release(tag, PACKAGE), &installed)?, Latest::Current);
        }
        assert!(compare(release("v1/../bad", PACKAGE), &installed).is_err());
        assert!(compare(release("v0.2.10", "other"), &installed).is_err());
        let update = Update {
            version: Version::new(0, 2, 10),
            bytes: 1_000_001,
        };
        assert_eq!(update.megabytes(), 2);
        assert_eq!(
            compare(release("v0.2.10", PACKAGE), &installed)?,
            Latest::Newer(update)
        );
        Ok(())
    }

    /// Serves fixed files over HTTP, one connection per request.
    fn serve(files: Vec<(String, Vec<u8>)>) -> Result<String> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let base = format!("http://{}", listener.local_addr()?);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = std::io::BufReader::new(&stream);
                let mut request = String::new();
                let _ = reader.read_line(&mut request);
                let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
                // Drain the headers so the client sees a clean response.
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    line.clear();
                }
                let mut stream = &stream;
                let _ = match files.iter().find(|(name, _)| *name == path) {
                    Some((_, body)) => write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .and_then(|()| stream.write_all(body)),
                    None => stream.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    ),
                };
            }
        });
        Ok(base)
    }

    fn signed_release(pair: &Ed25519KeyPair, tag: &str, package: &[u8]) -> Vec<(String, Vec<u8>)> {
        let hex: String = digest::digest(&digest::SHA256, package)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let sums = format!("{}  other\n{hex}  {PACKAGE}\n", "0".repeat(64)).into_bytes();
        let sig = pair
            .sign(&[format!("{tag}\n").as_bytes(), &sums].concat())
            .as_ref()
            .to_vec();
        let file = |name: &str| format!("/download/v0.9.0/{name}");
        vec![
            (file("SHA256SUMS"), sums),
            (file("SHA256SUMS.sig"), sig),
            (file(PACKAGE), package.to_vec()),
        ]
    }

    #[test]
    fn downloads_only_packages_that_match_the_signed_checksums() -> Result<()> {
        let pair =
            Ed25519KeyPair::from_seed_unchecked(&[7; 32]).map_err(|e| anyhow::anyhow!("{e}"))?;
        let key = pair.public_key().as_ref().to_vec();
        let package = vec![42; 700_000];
        let update = Update {
            version: Version::new(0, 9, 0),
            bytes: package.len() as u64,
        };
        let dir = std::env::temp_dir().join(format!("hifz-update-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let base = serve(signed_release(&pair, "v0.9.0", &package))?;
        let mut seen = Vec::new();
        let downloaded = download(&base, &key, &update, &dir, &mut |n| seen.push(n))?;
        assert_eq!(fs::read(downloaded.path())?, package);
        assert_eq!(seen.last(), Some(&update.bytes));
        assert!(seen.windows(2).all(|w| w[0] < w[1]));

        // Another key, a replayed tag, or a swapped package are all refused.
        let other =
            Ed25519KeyPair::from_seed_unchecked(&[8; 32]).map_err(|e| anyhow::anyhow!("{e}"))?;
        let base = serve(signed_release(&other, "v0.9.0", &package))?;
        assert!(download(&base, &key, &update, &dir, &mut |_| ()).is_err());
        let base = serve(signed_release(&pair, "v0.8.0", &package))?;
        assert!(download(&base, &key, &update, &dir, &mut |_| ()).is_err());
        let mut files = signed_release(&pair, "v0.9.0", &package);
        files[2].1 = vec![43; 700_000];
        let base = serve(files)?;
        assert!(download(&base, &key, &update, &dir, &mut |_| ()).is_err());
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    #[ignore = "requires GitHub"]
    fn check_live_release() -> Result<()> {
        println!("{:?}", check()?);
        Ok(())
    }
}
