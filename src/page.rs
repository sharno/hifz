use crate::{
    Host,
    practice::{Display, Progress, Selection},
};
use anyhow::{Context, Result, ensure};
use book::{Line, Location, Page, Surah, Token};
use rune::Pixels;
use tiny_skia::{Path, PathBuilder};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

mod paint;
use paint::{Geometry, Look, styles};

pub const PAPER: u32 = 0xfaf8f1;
pub const INK: u32 = 0x192d29;
pub const PINE: u32 = 0x10594d;
pub const MUTED: u32 = 0x5e716b;
pub const GOLD: u32 = 0xae813b;
pub const RED: u32 = 0xae382b;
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
    Heading(Surah, Shape),
    Basmala(Shape),
    Text(Vec<Run>),
}

impl Content {
    fn load(line: Line, face: &Face, host: &dyn Host) -> Result<Self> {
        Ok(match line {
            Line::Heading(s) => {
                let bytes = host.read("titles.ttf")?;
                // In this pinned Surahs font the 001..114 ligatures occupy IDs 3..116.
                let title =
                    Shape::build(&Face::parse(&bytes, 0)?, [Ok(GlyphId(u16::from(s.0) + 2))])?;
                Self::Heading(s, title)
            }
            Line::Basmala(glyphs) => Self::Basmala(Shape::read(
                &Face::parse(&host.read("basmala.ttf")?, 0)?,
                &glyphs,
            )?),
            Line::Text(tokens) => Self::Text(
                tokens
                    .into_iter()
                    .map(|token| {
                        let (glyphs, piece) = match token {
                            Token::Marker(c) => (c.to_string(), Piece::Marker),
                            Token::Word { glyphs, at, text } => (glyphs, Piece::Word(at, text)),
                        };
                        Ok(Run {
                            shape: Shape::read(face, &glyphs)?,
                            piece,
                        })
                    })
                    .collect::<Result<_>>()?,
            ),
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
            Content::Heading(s, _) => Some((*s, true)),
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

    pub fn select(&mut self, at: Location) {
        if let Some(selection) =
            Selection::from_word(words(self.rows.iter().map(|row| &row.content)), at)
        {
            self.selection = selection;
        }
    }
    pub fn step(&self) -> f32 {
        self.geometry.step as f32
    }
    pub fn load(
        host: &dyn Host,
        number: Page,
        preferred: Option<book::Verse>,
        display: Display,
    ) -> Result<Self> {
        ensure!((1..=604).contains(&number.0), "unknown page");
        let path = format!("pages/{}", number.0);
        let lines: Vec<Line> = serde_json::from_slice(&host.read(&format!("{path}.json"))?)?;
        let font = rune_text::decode_woff2(&host.read(&format!("{path}.woff2"))?)
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let face = Face::parse(&font, 0)?;
        let content = lines
            .into_iter()
            .map(|line| Content::load(line, &face, host))
            .collect::<Result<Vec<_>>>()?;
        let words: Vec<_> = words(content.iter()).collect();
        let selection = Selection::new(&words, preferred).context("empty page")?;
        let step = if number.0 <= 2 { 178 } else { 124 };
        let em = f32::from(face.units_per_em());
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
