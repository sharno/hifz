use crate::{
    Host,
    practice::{Display, Progress, Selection},
};
use anyhow::{Context, Result, ensure};
use book::{Line, Location, Page, Surah, Token};
use rune::Pixels;
use tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, Rect, Transform};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Marker,
    Hidden,
    OutsideHidden,
    Plain,
    Outside,
    Mistake,
    HintedMistake,
    Start,
    Heard,
    Hint,
}
impl Style {
    fn for_piece(piece: &Piece, sel: &Selection, progress: &Progress, display: Display) -> Self {
        let Piece::Word(at, _) = piece else {
            return Self::Marker;
        };
        match () {
            () if progress.mistaken(*at) && progress.hints.contains(at) => Self::HintedMistake,
            () if progress.mistaken(*at) => Self::Mistake,
            () if progress.hints.contains(at) => Self::Hint,
            () if progress.heard.contains(at) => Self::Heard,
            () => match (display, sel.index(*at)) {
                (Display::Read, Some(_)) => Self::Plain,
                (Display::Read, None) => Self::Outside,
                (Display::Recall, Some(0)) => Self::Start,
                (Display::Recall, Some(_)) => Self::Hidden,
                (Display::Recall, None) => Self::OutsideHidden,
            },
        }
    }
}

pub struct Row {
    content: Content,
    styles: Vec<Style>,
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

fn styles(content: &Content, sel: &Selection, progress: &Progress, display: Display) -> Vec<Style> {
    content
        .runs()
        .iter()
        .map(|r| Style::for_piece(&r.piece, sel, progress, display))
        .collect()
}

struct Geometry {
    step: u32,
    scale: f32,
    em: f32,
    opening: bool,
}
impl Geometry {
    // Use the same right-to-left advances for painting and hit testing, including markers.
    fn positions<'a>(&self, content: &'a Content) -> impl Iterator<Item = (&'a Run, f32, f32)> {
        let length = content.width() * self.scale;
        let gaps = content.runs().len().saturating_sub(1) as f32;
        let space = if !self.opening && length > MEASURE * 0.82 && gaps > 0. {
            (MEASURE - length) / gaps
        } else {
            0.
        };
        let right = CENTER + (length + space * gaps) / 2.;
        content.runs().iter().scan(right, move |right, run| {
            let left = *right - run.shape.advance * self.scale;
            let bounds = (run, left, *right);
            *right = left - space;
            Some(bounds)
        })
    }
    fn draw(&self, content: &Content, styles: &[Style]) -> Result<(Pixels, String)> {
        let height = self.step + 2 * BLEED;
        let mut pix = Pixmap::new(WIDTH, height).context("line size")?;
        let y = self.step as f32 / 2.;
        let mut label = String::new();
        match content {
            Content::Heading(s, shape) => {
                label = format!("Surah {} · سورة {}", s.0, s.0);
                pill(&mut pix, 12., 1188., y, y * 0.84, 0xe1ece4);
                for x in [158., 1042.] {
                    for (radius, ink) in [(0.31, GOLD), (0.22, PINE), (0.09, PAPER)] {
                        if let Some(circle) = PathBuilder::from_circle(x, y, y * radius) {
                            fill(&mut pix, &circle, ink, Transform::identity());
                        }
                    }
                }
                centered(&mut pix, shape, y, 1.38 * y);
            }
            Content::Basmala(shape) => centered(&mut pix, shape, y, 1.6 * y),
            Content::Text(_) => {
                for ((run, left, right), style) in self.positions(content).zip(styles) {
                    let width = right - left;
                    let pad = (width * 0.1).min(y * 0.11);
                    let ink = match style {
                        Style::Hidden | Style::OutsideHidden => {
                            pill(
                                &mut pix,
                                left + pad,
                                right - pad,
                                y,
                                y * 0.26,
                                if *style == Style::Hidden {
                                    0xd8e2db
                                } else {
                                    0xeae7df
                                },
                            );
                            None
                        }
                        Style::Start => {
                            pill(&mut pix, left + pad, right - pad, y, y * 0.26, PINE);
                            None
                        }
                        Style::Mistake | Style::HintedMistake => {
                            pill(&mut pix, left + pad, right - pad, y, y * 0.86, 0xfbe1d9);
                            let underline = if *style == Style::HintedMistake {
                                GOLD
                            } else {
                                RED
                            };
                            pill(
                                &mut pix,
                                left + pad,
                                right - pad,
                                y * 1.89,
                                y * 0.055,
                                underline,
                            );
                            Some(RED)
                        }
                        Style::Plain => Some(INK),
                        Style::Outside => Some(MUTED),
                        Style::Heard => Some(PINE),
                        Style::Hint => Some(0x936019),
                        Style::Marker => Some(GOLD),
                    };
                    if let Some(ink) = ink {
                        if let Piece::Word(_, text) = &run.piece {
                            label.push_str(text);
                            label.push(' ');
                        }
                        let baseline = y + self.em * self.scale * 0.34;
                        #[cfg(test)]
                        {
                            let b = run.shape.path.bounds();
                            assert!(baseline - b.bottom() * self.scale >= -(BLEED as f32));
                            assert!(baseline - b.top() * self.scale <= 2. * y + BLEED as f32);
                            assert!(left + b.left() * self.scale >= 0.);
                            assert!(left + b.right() * self.scale <= WIDTH as f32);
                        }
                        fill(
                            &mut pix,
                            &run.shape.path,
                            ink,
                            Transform::from_row(self.scale, 0., 0., -self.scale, left, baseline),
                        );
                    }
                }
            }
        }
        // tiny-skia stores premultiplied colors, Rune expects straight RGBA.
        let rgba = pix
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let c = pixel.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect();
        Ok((Pixels::from_rgba(WIDTH, height, rgba), label))
    }
}

fn color(rgb: u32) -> tiny_skia::Color {
    let [_, r, g, b] = rgb.to_be_bytes();
    tiny_skia::Color::from_rgba8(r, g, b, 255)
}

fn fill(pix: &mut Pixmap, path: &Path, ink: u32, transform: Transform) {
    let mut paint = Paint::default();
    paint.set_color(color(ink));
    pix.fill_path(
        path,
        &paint,
        FillRule::Winding,
        transform.post_translate(0., BLEED as f32),
        None,
    );
}

fn centered(pix: &mut Pixmap, shape: &Shape, y: f32, h: f32) {
    let b = shape.path.bounds();
    let scale = (h / b.height()).min(900. / b.width());
    let x = CENTER - (b.left() + b.right()) * 0.5 * scale;
    let baseline = y + (b.top() + b.bottom()) * 0.5 * scale;
    fill(
        pix,
        &shape.path,
        PINE,
        Transform::from_row(scale, 0., 0., -scale, x, baseline),
    );
}

fn pill(pix: &mut Pixmap, left: f32, right: f32, y: f32, h: f32, ink: u32) {
    let r = h.min((right - left) / 2.);
    if r <= 0. {
        return;
    }
    let mut path = PathBuilder::new();
    if let Some(rect) = Rect::from_ltrb(left + r, y - h, right - r, y + h) {
        path.push_rect(rect);
    }
    path.push_circle(left + r, y, r);
    path.push_circle(right - r, y, r);
    if let Some(path) = path.finish() {
        fill(pix, &path, ink, Transform::identity());
    }
}
