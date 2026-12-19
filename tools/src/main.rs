mod ornaments;
mod release;
mod replay;
mod web;
use anyhow::{Context, Result, bail, ensure};
use book::{Chapter, Juz, Line, Location, Page, Rub, Section, Surah, Token, Verse};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

const REV: &str = "d826d1b6640483ae02707a050774e6b0665ffce2";
const BASE: &str = "https://tilawa.dev/v3";
const OUTPUT: &str = "build/generated/book";

fn download(name: &str, url: &str, digest: &str) -> Result<PathBuf> {
    let path = Path::new("build/downloads").join(name);
    let verified = || -> Result<bool> {
        let mut hash = Sha256::new();
        std::io::copy(&mut fs::File::open(&path)?, &mut hash)?;
        Ok(format!("{:x}", hash.finalize()) == digest)
    };
    if !path.exists() || !verified()? {
        fs::create_dir_all("build/downloads")?;
        let status = Command::new("curl")
            .args(["-fsSL", "--retry", "3", "--max-time", "300", url, "-o"])
            .arg(&path)
            .status()?;
        ensure!(
            status.success() && verified()?,
            "Download or checksum failed for {name}"
        );
    }
    Ok(path)
}

#[derive(Deserialize)]
struct Reference {
    ayahs: Vec<Ayah>,
}
#[derive(Deserialize)]
struct Ayah {
    s: Surah,
    a: u16,
    w: Vec<String>,
}
#[derive(Deserialize)]
struct Layout {
    lines: Vec<Row>,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum Row {
    SurahHeader {
        surah: String,
        text: String,
    },
    Basmala {
        #[serde(rename = "qpcV2")]
        glyphs: String,
    },
    Text {
        words: Vec<Word>,
    },
}
#[derive(Deserialize)]
struct Word {
    location: String,
    word: String,
    #[serde(rename = "qpcV2")]
    glyphs: String,
}

struct Alignment<'a> {
    remaining: &'a [Ayah],
    index: usize,
    titles: BTreeMap<Surah, String>,
    chapters: Vec<Chapter>,
    quarters: Vec<Verse>,
    sections: Vec<Section>,
    names: std::str::Lines<'a>,
}

impl Alignment<'_> {
    fn line(&mut self, page: Page, row: Row) -> Result<Line> {
        match row {
            Row::SurahHeader { surah, text } => {
                let id = Surah(surah.parse()?);
                self.titles
                    .insert(id, text.trim_start_matches("سورة ").to_owned());
                Ok(Line::Heading(id))
            }
            Row::Basmala { glyphs } => Ok(Line::Basmala(glyphs)),
            Row::Text { words } => {
                let tokens = words
                    .into_iter()
                    .map(|w| self.align(page, w))
                    .collect::<Result<Vec<_>>>()?;
                Ok(Line::Text(tokens.into_iter().flatten().collect()))
            }
        }
    }

    fn align(&mut self, page: Page, word: Word) -> Result<Vec<Token>> {
        let (ayah, rest) = self.remaining.split_first().context("extra ayah")?;
        let loc = word.location.as_str();
        ensure!(
            loc.starts_with(&format!("{}:{}:", ayah.s.0, ayah.a)),
            "Misaligned ayah at {loc}"
        );
        // A heading sometimes ends the previous page. Index the first spoken word.
        if self.index == 0 {
            let start = Verse {
                surah: ayah.s,
                ayah: ayah.a,
            };
            let before = self.quarters.partition_point(|v| *v < start);
            let quarter = self.quarters.get(before) == Some(&start);
            if quarter || start.ayah == 1 {
                let count = u8::try_from(before + usize::from(quarter))?;
                self.sections.push(Section {
                    start,
                    page,
                    juz: Juz((count - 1) / 8 + 1),
                    rub: quarter.then_some(Rub(count)),
                    opening: ayah.w.iter().take(4).cloned().collect::<Vec<_>>().join(" "),
                });
            }
        }
        if ayah.a == 1 && self.index == 0 {
            self.chapters.push(Chapter {
                number: ayah.s,
                page,
                arabic: self.titles.remove(&ayah.s).context("missing heading")?,
                name: self
                    .names
                    .next()
                    .context("missing English name")?
                    .to_owned(),
            });
        }
        let mut raw = word.glyphs.replace(' ', "");
        let marker = word
            .word
            .chars()
            .any(char::is_numeric)
            .then(|| raw.pop().context("missing ayah marker"))
            .transpose()?;
        // These four joined QPC tokens encode two separate Tilawa words.
        let groups = match loc {
            "2:181:3" | "8:6:4" | "13:37:8" | "37:130:3" => {
                raw.chars().map(|g| g.to_string()).collect()
            }
            _ if raw.is_empty() => Vec::new(),
            _ => vec![raw],
        };
        let end = self.index + groups.len();
        let words = ayah
            .w
            .get(self.index..end)
            .with_context(|| format!("Extra word at {loc}"))?;
        let tokens = groups
            .into_iter()
            .zip(words)
            .enumerate()
            .map(|(i, (glyphs, text))| {
                let at = Location {
                    surah: ayah.s,
                    ayah: ayah.a,
                    word: u16::try_from(self.index + i + 1)?,
                };
                Ok(Token::Word {
                    glyphs,
                    at,
                    text: text.clone(),
                })
            })
            .chain(marker.map(|c| Ok(Token::Marker(c))))
            .collect::<Result<_>>()?;
        self.index = if marker.is_some() {
            ensure!(end == ayah.w.len(), "Word count mismatch at {loc}");
            self.remaining = rest;
            0
        } else {
            end
        };
        Ok(tokens)
    }
}

fn assets() -> Result<()> {
    prepare_assets(None)
}

/// The book with the original QPC V2 page fonts beside each page's JSON,
/// the input mushaf-glyphs builds its archive from. Hifz itself draws pages
/// from that archive.
fn fonts() -> Result<()> {
    prepare_assets(None)?;
    let output = Path::new("build/generated/fonts/pages");
    fs::create_dir_all(output)?;
    let mut archive = zip::ZipArchive::new(fs::File::open(layout()?)?)?;
    for n in 1..=604 {
        let mut font = Vec::new();
        archive
            .by_name(&format!("mushaf-layout-{REV}/fonts/QPC2/p{n:03}.woff2"))?
            .read_to_end(&mut font)?;
        fs::write(output.join(format!("{n}.woff2")), font)?;
        fs::copy(
            Path::new(OUTPUT).join(format!("pages/{n}.json")),
            output.join(format!("{n}.json")),
        )?;
    }
    Ok(())
}

fn layout() -> Result<PathBuf> {
    download(
        "mushaf.zip",
        &format!("https://codeload.github.com/zonetecde/mushaf-layout/zip/{REV}"),
        "802fc02de2f640e7e9e3f7572f42a3248e174f8c7a96a0f523e13dd017f15d67",
    )
}

fn prepare_assets(site: Option<&Path>) -> Result<()> {
    let output = Path::new(OUTPUT);
    // Earlier builds put page fonts here; hosts bundle the whole folder.
    if output.join("pages").exists() {
        fs::remove_dir_all(output.join("pages"))?;
    }
    fs::create_dir_all(output.join("pages"))?;
    // Native and web builds can run together. A concurrent copy can truncate
    // the shared reference while we are reading it to align the pages.
    let lock = fs::File::create("build/generated/book.lock")?;
    lock.lock()?;
    let zip = layout()?;
    let mut archive = zip::ZipArchive::new(fs::File::open(zip)?)?;
    let mut read = |name: &str| -> Result<Vec<u8>> {
        let mut data = Vec::new();
        archive
            .by_name(&format!("mushaf-layout-{REV}/{name}"))?
            .read_to_end(&mut data)?;
        Ok(data)
    };
    // Hosts bundle every model in this folder. Drop any left from a previous tier.
    let offline = output.join("offline");
    if offline.exists() {
        fs::remove_dir_all(&offline)?;
    }
    for (name, path, digest) in [
        (
            "ref-v3.json",
            "reference/ref-v3.json",
            "9e9cdfa8e6cf394306b0980d9a0db33040aa187fbb1ad2c797271eaf555ed077",
        ),
        (
            "tilawa-v3-full-c16-l256-int8.onnx",
            "models/tilawa-v3-full-c16-l256-int8/1/model.onnx",
            "411d8e8b2767953c456bb0fe1daa937b7de8631f8e88e8fbed647c3b09c4f6b0",
        ),
        (
            "tilawa-v5-word-microscope-int8.onnx",
            "models/tilawa-v5-word-microscope-int8/1/model.onnx",
            "419d9d508b8898e015043e64611961d63cbcee956f963f965b62f63827058013",
        ),
    ] {
        let target = output
            .join("offline")
            .join(path.trim_start_matches("models/").replace("/1/", "@1/"));
        fs::create_dir_all(target.parent().context("asset path")?)?;
        let source = download(name, &format!("{BASE}/{path}"), digest)?;
        fs::copy(&source, target)?;
        if let Some(site) = site {
            let file = site.join(path);
            fs::create_dir_all(file.parent().context("model path")?)?;
            fs::copy(source, file)?;
        }
    }
    // Drawn by `xtask ornaments` and kept in the repository.
    fs::copy("book/ornaments.json", output.join("ornaments.json"))?;
    fs::write(output.join("titles.ttf"), read("fonts/Surahs.ttf")?)?;
    fs::write(output.join("basmala.ttf"), read("fonts/QPC2/QPC2BSML.ttf")?)?;
    let reference: Reference = serde_json::from_reader(fs::File::open(
        output.join("offline/reference/ref-v3.json"),
    )?)?;
    ensure!(reference.ayahs.len() == 6236, "Incomplete reference");
    let names = fs::read_to_string("src/main/assets/names.txt")?;
    // One row per juz, eight rub' al-hizb starts each, from Tanzil metadata.
    let divisions: [[Verse; 8]; 30] =
        serde_json::from_str(include_str!("../../book/quarters.json"))?;
    let quarters: Vec<_> = divisions.into_iter().flatten().collect();
    ensure!(
        quarters.first()
            == Some(&Verse {
                surah: Surah(1),
                ayah: 1
            })
            && quarters.is_sorted_by(|a, b| a < b),
        "Invalid rub' boundaries"
    );
    let mut alignment = Alignment {
        remaining: &reference.ayahs,
        index: 0,
        titles: BTreeMap::new(),
        chapters: Vec::new(),
        sections: Vec::new(),
        quarters,
        names: names.lines(),
    };
    for n in 1..=604 {
        let layout: Layout =
            serde_json::from_slice(&read(&format!("mushaf/QPC2/page-{n:03}.json"))?)?;
        let lines = layout
            .lines
            .into_iter()
            .map(|row| alignment.line(Page(n), row))
            .collect::<Result<Vec<_>>>()?;
        fs::write(
            output.join(format!("pages/{n}.json")),
            serde_json::to_vec(&lines)?,
        )?;
    }
    glyphs(output)?;
    ensure!(
        alignment.remaining.is_empty()
            && alignment.chapters.len() == 114
            && alignment.names.next().is_none(),
        "Incomplete Mushaf"
    );
    ensure!(
        alignment.sections.iter().filter_map(|s| s.rub).count() == 240,
        "Missing rub' opening"
    );
    fs::write(
        output.join("sections.json"),
        serde_json::to_vec(&alignment.sections)?,
    )?;
    fs::write(
        output.join("chapters.json"),
        serde_json::to_vec(&alignment.chapters)?,
    )?;
    if let Some(site) = site {
        web::copy_files(output, &site.join("book"))?;
        web::copy_files(&output.join("pages"), &site.join("book/pages"))?;
        web::copy_files(&output.join("glyphs"), &site.join("book/glyphs"))?;
    }
    Ok(())
}

/// The page outlines: a Mushaf Glyphs archive of the QPC V2 page fonts,
/// split into the shared stream and one stream per page so a reader fetches
/// only the pages it shows.
fn glyphs(output: &Path) -> Result<()> {
    let archive = fs::read(download(
        "mushaf-glyphs-faithful.mpa",
        "https://github.com/sharno/hifz/releases/download/glyphs-faithful-1/mushaf-glyphs-faithful.mpa",
        "926a1ee5503506008195872b5b419f5f2a2a9aefdee0f6d55f31233f15a08b2f",
    )?)?;
    let (shared, pages) = book::glyphs::split(&archive)?;
    ensure!(
        pages.len() == 604,
        "Glyph archive has {} pages",
        pages.len()
    );
    let directory = output.join("glyphs");
    fs::create_dir_all(&directory)?;
    fs::write(directory.join("shared.bin"), shared)?;
    for (n, page) in (1..).zip(pages) {
        fs::write(directory.join(format!("{n}.bin")), page)?;
    }
    Ok(())
}

fn rune_path() -> Result<PathBuf> {
    #[derive(Deserialize)]
    struct Metadata {
        packages: Vec<Package>,
    }
    #[derive(Deserialize)]
    struct Package {
        name: String,
        manifest_path: PathBuf,
    }
    // Use the Kotlin host from the same locked Rune revision as the native library.
    let result = Command::new("cargo")
        .args([
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--filter-platform",
            "aarch64-linux-android",
        ])
        .output()?;
    ensure!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let meta: Metadata = serde_json::from_slice(&result.stdout)?;
    let package = meta
        .packages
        .into_iter()
        .find(|p| p.name == "rune")
        .context("Rune dependency")?;
    Ok(package
        .manifest_path
        .parent()
        .context("Rune path")?
        .to_owned())
}

fn host() -> Result<()> {
    let src = rune_path()?.join("android/src/main/java/dev/rune");
    let dest = Path::new("build/generated/rune/dev/rune");
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let file = entry?;
        if file.path().extension().is_some_and(|ext| ext == "kt") {
            fs::copy(file.path(), dest.join(file.file_name()))?;
        }
    }
    Ok(())
}

fn clip() -> Result<PathBuf> {
    download(
        "yasin.wav",
        "https://raw.githubusercontent.com/yazinsai/tilawa/2b798a8af85a3f158fbffaf20c56549d3bf79c46/packages/tilawa-flutter/example/assets/yasin-16k.wav",
        "bf1be2d1d9e444214cc192cecadd2c5ec64daa8d12e134edd36db5f46ccb3dd7",
    )
}

fn main() -> Result<()> {
    match env::args().nth(1).as_deref() {
        Some("host") => host(),
        Some("assets") => assets(),
        Some("fonts") => fonts(),
        Some("ornaments") => ornaments::write(),
        Some("web") => web::build(),
        Some("replay") => replay::stage(),
        Some("release-key") => release::key(),
        Some("publish") => release::publish(&env::args().nth(2).context("usage: publish vX.Y.Z")?),
        Some("clip") => {
            fs::create_dir_all("build/generated/clip")?;
            fs::copy(clip()?, "build/generated/clip/yasin.wav")?;
            Ok(())
        }
        _ => {
            bail!(
                "usage: cargo run -p xtask -- assets|fonts|host|clip|web|replay|release-key|publish"
            )
        }
    }
}
