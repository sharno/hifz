use crate::{
    Host,
    practice::{Display, Progress, Selection},
};
use anyhow::{Context, Result, ensure};
use book::{
    Line, Location, Page, Surah, Token,
    glyphs::{Contour, Glyphs, Segment},
};
use rune::Pixels;
use tiny_skia::{Path, PathBuilder};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

mod decor;
mod paint;
use decor::Cartouche;
pub use decor::{Decor, PageStyle};
use paint::{Geometry, Look, styles};
use std::sync::Arc;

pub const PAPER: u32 = 0xfaf8f1;
pub const INK: u32 = 0x192d29;
pub const PINE: u32 = 0x10594d;
pub const MUTED: u32 = 0x5e716b;
pub const GOLD: u32 = 0xae813b;
pub const RED: u32 = 0xae382b;
/// The Madinah Mushaf's ayah marker colors.
const PINK: u32 = 0xd966a8;
const MARKER: u32 = 0x33492d;
const MARKER_DISC: u32 = 0xe3e8db;
/// The printed page's paper, whiter than the app around it.
const SHEET: u32 = 0xfdfdfb;
pub const WIDTH: u32 = 1200;
// Harakat and waqf signs can cross the line box. Give them transparent space
// above and below the baseline without changing the printed line spacing.
pub const BLEED: u32 = 40;
const CENTER: f32 = 600.;
const MEASURE: f32 = 1120.;

#[derive(Default)]
struct Outline {
    path: PathBuilder,
    x: f32,
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(x + self.x, y)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(x + self.x, y)
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.path.quad_to(a + self.x, b, x + self.x, y)
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.path
            .cubic_to(a + self.x, b, c + self.x, d, x + self.x, y)
    }
    fn close(&mut self) {
        self.path.close()
    }
}

struct Shape {
    path: Path,
    advance: f32,
}
impl Shape {
    fn read(face: &Face, glyphs: &str) -> Result<Self> {
        let ids = glyphs.chars().rev().map(|c| {
            face.glyph_index(c)
                .with_context(|| format!("missing glyph {c:?}"))
        });
        Self::build(face, ids)
    }
    /// A token from the glyph archive, in font units like a font's glyphs.
    fn traced(advance: u32, contours: &[Contour]) -> Result<Self> {
        let path = contours.iter().fold(PathBuilder::new(), |mut path, c| {
            path.move_to(c.start.0, c.start.1);
            for segment in &c.segments {
                match *segment {
                    Segment::Line((x, y)) => path.line_to(x, y),
                    Segment::Quad((a, b), (x, y)) => path.quad_to(a, b, x, y),
                }
            }
            path.close();
            path
        });
        Ok(Self {
            path: path.finish().context("empty outline")?,
            advance: advance as f32,
        })
    }
    fn build(face: &Face, ids: impl IntoIterator<Item = Result<GlyphId>>) -> Result<Self> {
        let mut outline = Outline::default();
        for glyph in ids {
            let id = glyph?;
            ensure!(id.0 != 0, "missing outline");
            face.outline_glyph(id, &mut outline)
                .with_context(|| format!("no outline for {id:?}"))?;
            // Several waqf signs intentionally have no advance.
            outline.x += f32::from(face.glyph_hor_advance(id).context("missing advance")?);
        }
        Ok(Self {
            path: outline.path.finish().context("empty outline")?,
            advance: outline.x,
        })
    }
}

enum Piece {
    Marker,
    Word(Location, String),
}
struct Run {
    shape: Shape,
    piece: Piece,
}
enum Content {
    /// The surah's calligraphic name, drawn on its cartouche.
    Heading(Surah, Shape, Arc<Cartouche>),
    Basmala(Shape),
    Text(Vec<Run>),
}

impl Content {
    /// `traced` holds the next text rows' outlines from the glyph archive.
    fn load(
        line: Line,
        traced: &mut impl Iterator<Item = Vec<(u32, Vec<Contour>)>>,
        host: &dyn Host,
        decor: &Decor,
    ) -> Result<Self> {
        Ok(match line {
            Line::Heading(s) => {
                let bytes = host.read("titles.ttf")?;
                // In this pinned Surahs font the 001..114 ligatures occupy IDs 3..116.
                let title =
                    Shape::build(&Face::parse(&bytes, 0)?, [Ok(GlyphId(u16::from(s.0) + 2))])?;
                Self::Heading(s, title, decor.cartouche.clone())
            }
            Line::Basmala(glyphs) => Self::Basmala(Shape::read(
                &Face::parse(&host.read("basmala.ttf")?, 0)?,
                &glyphs,
            )?),
            Line::Text(tokens) => {
                let shapes = traced.next().context("missing glyph row")?;
                ensure!(shapes.len() == tokens.len(), "glyph row length");
                Self::Text(
                    tokens
                        .into_iter()
                        .zip(shapes)
                        .map(|(token, (advance, contours))| {
                            let piece = match token {
                                Token::Marker(_) => Piece::Marker,
                                Token::Word { at, text, .. } => Piece::Word(at, text),
                            };
                            Ok(Run {
                                shape: Shape::traced(advance, &contours)?,
                                piece,
                            })
                        })
                        .collect::<Result<_>>()?,
                )
            }
        })
    }
    fn runs(&self) -> &[Run] {
        match self {
            Self::Text(runs) => runs,
            Self::Heading(..) | Self::Basmala(..) => &[],
        }
    }
    fn width(&self) -> f32 {
        self.runs().iter().map(|r| r.shape.advance).sum()
    }
}

pub struct Row {
    content: Content,
    styles: Vec<Look>,
    pub label: String,
    pub pixels: Pixels,
}

impl Row {
    #[cfg(test)]
    pub fn word_count(&self) -> usize {
        self.content
            .runs()
            .iter()
            .filter(|r| matches!(r.piece, Piece::Word(..)))
            .count()
    }
    pub fn target(&self) -> Option<(Surah, bool)> {
        match &self.content {
            Content::Heading(s, ..) => Some((*s, true)),
            Content::Basmala(_) => None,
            Content::Text(runs) => runs.iter().find_map(|r| match r.piece {
                Piece::Word(at, _) => Some((at.surah, false)),
                Piece::Marker => None,
            }),
        }
    }
}

pub struct Sheet {
    pub number: Page,
    pub rows: Vec<Row>,
    pub selection: Selection,
    geometry: Geometry,
}

impl Sheet {
    pub fn word_text(&self, at: Location) -> Option<&str> {
        let index = self.selection.index(at)?;
        let (line, _) = self.selection.words.get(index)?;
        self.rows
            .get(*line)?
            .content
            .runs()
            .iter()
            .find_map(|run| match &run.piece {
                Piece::Word(loc, text) if *loc == at => Some(text.as_str()),
                Piece::Word(..) | Piece::Marker => None,
            })
    }
    pub fn word_at(&self, line: usize, x: f32) -> Option<Location> {
        let content = &self.rows.get(line)?.content;
        self.geometry
            .positions(content)
            .find_map(|(run, left, right)| match run.piece {
                Piece::Word(at, _) if (left..right).contains(&x) => Some(at),
                Piece::Word(..) | Piece::Marker => None,
            })
    }

    pub fn select(&mut self, start: book::Verse) {
        if let Some(selection) =
            Selection::from_verse(words(self.rows.iter().map(|row| &row.content)), start)
        {
            self.selection = selection;
        }
    }
    /// The page's last word, when the selection runs to it.
    pub fn last_word(&self) -> Option<Location> {
        let last = words(self.rows.iter().map(|row| &row.content)).last()?.1;
        self.selection.index(last).map(|_| last)
    }
    pub fn step(&self) -> f32 {
        self.geometry.step as f32
    }
    /// Pages 1 and 2, laid out in eight taller lines.
    pub fn opening(&self) -> bool {
        self.geometry.opening
    }
    pub fn first_word(&self) -> Option<Location> {
        words(self.rows.iter().map(|row| &row.content))
            .next()
            .map(|(_, at)| at)
    }
    /// The line where `verse` starts, when it starts on this page.
    pub fn line_of(&self, verse: book::Verse) -> Option<usize> {
        words(self.rows.iter().map(|row| &row.content))
            .find(|(_, at)| at.surah == verse.surah && at.ayah == verse.ayah)
            .map(|(line, _)| line)
    }
    pub fn load(
        host: &dyn Host,
        glyphs: &Glyphs,
        decor: &Decor,
        number: Page,
        preferred: Option<book::Verse>,
        display: Display,
    ) -> Result<Self> {
        ensure!((1..=604).contains(&number.0), "unknown page");
        let path = format!("pages/{}", number.0);
        let lines: Vec<Line> = serde_json::from_slice(&host.read(&format!("{path}.json"))?)?;
        let traced = glyphs.page(&host.read(&format!("glyphs/{}.bin", number.0))?)?;
        let mut rows = traced.outlines(number.0).into_iter();
        let content = lines
            .into_iter()
            .map(|line| Content::load(line, &mut rows, host, decor))
            .collect::<Result<Vec<_>>>()?;
        ensure!(rows.next().is_none(), "extra glyph rows");
        let words: Vec<_> = words(content.iter()).collect();
        let selection = Selection::new(&words, preferred).context("empty page")?;
        let step = if number.0 <= 2 { 178 } else { 124 };
        let em = f32::from(traced.em);
        let scale = (MEASURE / content.iter().map(Content::width).fold(0., f32::max))
            .min(step as f32 * 0.76 / em);
        let geometry = Geometry {
            step,
            scale,
            em,
            opening: number.0 <= 2,
        };
        let progress = Progress::default();
        let rows = content
            .into_iter()
            .map(|content| {
                let styles = styles(&content, &selection, &progress, display);
                let (pixels, label) = geometry.draw(&content, &styles)?;
                Ok(Row {
                    content,
                    styles,
                    pixels,
                    label,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            number,
            rows,
            selection,
            geometry,
        })
    }

    pub fn paint(&mut self, progress: &Progress, display: Display) -> Result<()> {
        // Keep unchanged line textures resident while Tilawa sends partial updates.
        for row in &mut self.rows {
            let next = styles(&row.content, &self.selection, progress, display);
            if row.styles != next {
                (row.pixels, row.label) = self.geometry.draw(&row.content, &next)?;
                row.styles = next;
            }
        }
        Ok(())
    }
}

fn words<'a>(rows: impl Iterator<Item = &'a Content>) -> impl Iterator<Item = (usize, Location)> {
    rows.enumerate().flat_map(|(i, c)| {
        c.runs().iter().filter_map(move |r| match r.piece {
            Piece::Word(at, _) => Some((i, at)),
            Piece::Marker => None,
        })
    })
}

#[cfg(test)]
impl Sheet {
    /// Whether every line shows what `progress` says, so tests catch missed repaints.
    pub(crate) fn painted(&self, progress: &Progress, display: Display) -> bool {
        self.rows
            .iter()
            .all(|row| row.styles == styles(&row.content, &self.selection, progress, display))
    }
}

/// Renders pages from the original fonts and from the glyph archive side by
/// side. Run `cargo run -p xtask -- fonts` first.
/// PAGES="3 226" cargo test -p hifz compare_glyphs -- --ignored
#[cfg(test)]
#[test]
#[ignore]
fn compare_glyphs() -> Result<()> {
    use tiny_skia::{Pixmap, PixmapPaint, Transform};
    struct Local;
    impl Host for Local {
        fn read(&self, path: &str) -> Result<Vec<u8>> {
            Ok(std::fs::read(
                std::path::Path::new("build/generated/book").join(path),
            )?)
        }
        fn save(&self, _: Page, _: book::Verse) -> Result<()> {
            Ok(())
        }
        fn microphone(&self) -> Option<&dyn crate::Microphone> {
            None
        }
        fn installer(&self) -> Option<&dyn crate::update::Installer> {
            None
        }
    }
    let glyphs = Glyphs::open(&Local.read("glyphs/shared.bin")?)?;
    let out = std::env::var("OUT").unwrap_or_else(|_| "build/compare".into());
    std::fs::create_dir_all(&out)?;
    for n in std::env::var("PAGES")?.split_whitespace() {
        let n: u16 = n.parse()?;
        let decor = Decor::open(&Local)?;
        let sheet = Sheet::load(&Local, &glyphs, &decor, Page(n), None, Display::Read)?;
        let font = rune_text::decode_woff2(&std::fs::read(format!(
            "build/generated/fonts/pages/{n}.woff2"
        ))?)
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let face = Face::parse(&font, 0)?;
        let lines: Vec<Line> = serde_json::from_slice(&Local.read(&format!("pages/{n}.json"))?)?;
        let row_height = sheet.geometry.step + 2 * BLEED;
        let mut page =
            Pixmap::new(WIDTH * 3, row_height * sheet.rows.len() as u32).context("page")?;
        page.fill(tiny_skia::Color::WHITE);
        for (i, (row, line)) in sheet.rows.iter().zip(lines).enumerate() {
            let original = match line {
                Line::Text(tokens) => Content::Text(
                    tokens
                        .into_iter()
                        .map(|t| {
                            let glyphs = match t {
                                Token::Marker(c) => c.to_string(),
                                Token::Word { glyphs, .. } => glyphs,
                            };
                            Ok(Run {
                                shape: Shape::read(&face, &glyphs)?,
                                piece: Piece::Marker,
                            })
                        })
                        .collect::<Result<_>>()?,
                ),
                Line::Heading(_) | Line::Basmala(_) => continue,
            };
            let (a, _) = sheet.geometry.raster(&original, &row.styles)?;
            let (b, _) = sheet.geometry.raster(&row.content, &row.styles)?;
            let y = (i as u32 * row_height) as i32;
            let paint = PixmapPaint::default();
            page.draw_pixmap(0, y, a.as_ref(), &paint, Transform::identity(), None);
            page.draw_pixmap(
                WIDTH as i32,
                y,
                b.as_ref(),
                &paint,
                Transform::identity(),
                None,
            );
            // Red: only the original inks it. Blue: only the archive does.
            let diff: Vec<u8> = a
                .pixels()
                .iter()
                .zip(b.pixels())
                .flat_map(|(p, q)| {
                    let (x, y) = (p.alpha(), q.alpha());
                    [
                        255 - y.saturating_sub(x),
                        255 - x.abs_diff(y),
                        255 - x.saturating_sub(y),
                        255,
                    ]
                })
                .collect();
            let diff = Pixmap::from_vec(
                diff,
                tiny_skia::IntSize::from_wh(WIDTH, row_height).context("size")?,
            )
            .context("diff")?;
            page.draw_pixmap(
                (2 * WIDTH) as i32,
                y,
                diff.as_ref(),
                &paint,
                Transform::identity(),
                None,
            );
        }
        std::fs::write(
            format!("{out}/{n}-{}x{}.rgba", page.width(), page.height()),
            page.data(),
        )?;
    }
    Ok(())
}
