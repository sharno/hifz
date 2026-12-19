//! How each word looks for the current take, and painting lines with those looks.
use super::*;
use crate::practice::{Correction, Slip};
use tiny_skia::{FillRule, Paint, Pixmap, Rect, Stroke, StrokeDash, Transform};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Marker,
    Hidden,
    OutsideHidden,
    Plain,
    Outside,
    /// A read-in word before a restart inside its ayah.
    Given,
    /// A wrong word, hidden until tapped.
    Wrong,
    /// An omitted word or part of a skipped passage, hidden.
    Missing,
    Mistake,
    HintedMistake,
    Start,
    Heard,
    Hint,
}

/// A small mark next to a word, independent of whether it is hidden.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Note {
    None,
    /// Something was said before this word.
    Extra,
    /// Corrected by the reciter after a mistake.
    Corrected,
    /// Where Tilawa is following the reciter, also on a word already shown.
    Here,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Look {
    style: Style,
    note: Note,
}

impl Look {
    fn for_piece(piece: &Piece, sel: &Selection, progress: &Progress, display: Display) -> Self {
        let Piece::Word(at, _) = piece else {
            return Self {
                style: Style::Marker,
                note: Note::None,
            };
        };
        let at = *at;
        let slip = progress.mark(at).map(Correction::slip);
        let hinted = progress.hints.contains(&at);
        let recall = display == Display::Recall;
        let style = match slip {
            Some(Slip::Missing) if recall && !hinted => Style::Missing,
            None | Some(Slip::Extra | Slip::Sound) if recall && progress.missing(at) => {
                Style::Missing
            }
            Some(Slip::Wrong) if recall && !hinted => Style::Wrong,
            Some(Slip::Wrong | Slip::Missing | Slip::Sound) if hinted => Style::HintedMistake,
            Some(Slip::Wrong | Slip::Missing | Slip::Sound) if !recall => Style::Mistake,
            Some(Slip::Sound) if progress.shown(sel, at) => Style::Mistake,
            _ if hinted => Style::Hint,
            _ if sel.given(at) => Style::Given,
            _ if progress.shown(sel, at) => Style::Heard,
            _ => match (display, sel.index(at)) {
                (Display::Read, Some(_)) => Style::Plain,
                (Display::Read, None) => Style::Outside,
                (Display::Recall, Some(_)) if at == sel.recall => Style::Start,
                (Display::Recall, Some(_)) => Style::Hidden,
                (Display::Recall, None) => Style::OutsideHidden,
            },
        };
        let note = if progress.following() == Some(at) {
            Note::Here
        } else if progress.corrected(at) {
            Note::Corrected
        } else if slip == Some(Slip::Extra) {
            Note::Extra
        } else {
            Note::None
        };
        Self { style, note }
    }
}

pub(super) fn styles(
    content: &Content,
    sel: &Selection,
    progress: &Progress,
    display: Display,
) -> Vec<Look> {
    content
        .runs()
        .iter()
        .map(|r| Look::for_piece(&r.piece, sel, progress, display))
        .collect()
}

pub(super) struct Geometry {
    pub(super) step: u32,
    pub(super) scale: f32,
    pub(super) em: f32,
    pub(super) opening: bool,
}
impl Geometry {
    // Use the same right-to-left advances for painting and hit testing, including markers.
    pub(super) fn positions<'a>(
        &self,
        content: &'a Content,
    ) -> impl Iterator<Item = (&'a Run, f32, f32)> {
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
    pub(super) fn draw(&self, content: &Content, styles: &[Look]) -> Result<(Pixels, String)> {
        let (pix, label) = self.raster(content, styles)?;
        // tiny-skia stores premultiplied colors, Rune expects straight RGBA.
        let rgba = pix
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let c = pixel.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect();
        Ok((Pixels::from_rgba(pix.width(), pix.height(), rgba), label))
    }
    pub(super) fn raster(&self, content: &Content, styles: &[Look]) -> Result<(Pixmap, String)> {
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
                for ((run, left, right), look) in self.positions(content).zip(styles) {
                    let width = right - left;
                    let pad = (width * 0.1).min(y * 0.11);
                    let style = &look.style;
                    match look.note {
                        Note::None => {}
                        // Right-to-left: the gap before a word is on its right.
                        Note::Extra => caret(&mut pix, right, y * 1.82, y * 0.13, RED),
                        Note::Corrected => {
                            dot(&mut pix, (left + right) / 2., y * 1.86, y * 0.07, PINE)
                        }
                        Note::Here => {
                            pill(&mut pix, left + pad, right - pad, y * 1.88, y * 0.05, PINE)
                        }
                    }
                    let ink = match style {
                        Style::Wrong => {
                            pill(&mut pix, left + pad, right - pad, y, y * 0.26, 0xe8a597);
                            None
                        }
                        Style::Missing => {
                            outline(&mut pix, left + pad, right - pad, y, y * 0.3, RED);
                            None
                        }
                        Style::Given => Some(INK),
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
        Ok((pix, label))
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

fn capsule(left: f32, right: f32, y: f32, h: f32) -> Option<Path> {
    // Two half circles joined by straight edges, as one closed outline.
    let r = h.min((right - left) / 2.);
    if r <= 0. {
        return None;
    }
    let k = 0.5523 * r;
    let mut path = PathBuilder::new();
    path.move_to(left + r, y - r);
    path.line_to(right - r, y - r);
    path.cubic_to(right - r + k, y - r, right, y - k, right, y);
    path.cubic_to(right, y + k, right - r + k, y + r, right - r, y + r);
    path.line_to(left + r, y + r);
    path.cubic_to(left + r - k, y + r, left, y + k, left, y);
    path.cubic_to(left, y - k, left + r - k, y - r, left + r, y - r);
    path.close();
    path.finish()
}

fn outline(pix: &mut Pixmap, left: f32, right: f32, y: f32, h: f32, ink: u32) {
    let Some(path) = capsule(left, right, y, h) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(color(ink));
    paint.anti_alias = true;
    let stroke = Stroke {
        width: h * 0.2,
        dash: StrokeDash::new(vec![h * 0.45, h * 0.3], 0.),
        ..Stroke::default()
    };
    pix.stroke_path(
        &path,
        &paint,
        &stroke,
        Transform::from_translate(0., BLEED as f32),
        None,
    );
}

fn caret(pix: &mut Pixmap, x: f32, y: f32, size: f32, ink: u32) {
    let mut path = PathBuilder::new();
    path.move_to(x, y - size);
    path.line_to(x + size, y + size * 0.6);
    path.line_to(x - size, y + size * 0.6);
    path.close();
    if let Some(path) = path.finish() {
        fill(pix, &path, ink, Transform::identity());
    }
}

fn dot(pix: &mut Pixmap, x: f32, y: f32, r: f32, ink: u32) {
    if let Some(circle) = PathBuilder::from_circle(x, y, r) {
        fill(pix, &circle, ink, Transform::identity());
    }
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
