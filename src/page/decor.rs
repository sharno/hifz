//! The Madinah-style ornaments from `ornaments.json`: the frame behind a page,
//! the cartouche behind a surah heading and the hizb badge in the margin.
use super::*;
use book::ornaments::{Art, Frame, Margins, Ornaments, Part, Piece};
use std::{cell::OnceCell, sync::Arc};
use tiny_skia::{FillRule, Paint, Pixmap, Rect, Transform};

/// How much of the printed page surrounds the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageStyle {
    /// The frame, with the juz and surah names above it, the page number
    /// below and hizb badges in the outer margin.
    Full,
    /// Only the frame, so the text stays large on a phone.
    Compact,
}

/// An art parsed once into paths, each filled in one color.
pub(super) struct Drawing {
    layers: Vec<(u32, Path)>,
}

impl Drawing {
    fn parse(art: &Art) -> Result<Self> {
        Ok(Self {
            layers: art
                .layers
                .iter()
                .map(|layer| Ok((layer.fill.0, svg_path(&layer.d)?)))
                .collect::<Result<_>>()?,
        })
    }
    pub(super) fn paint(&self, pix: &mut Pixmap, transform: Transform) {
        for (ink, path) in &self.layers {
            let mut paint = Paint::default();
            paint.set_color(color(*ink));
            pix.fill_path(path, &paint, FillRule::Winding, transform, None);
        }
    }
}

/// The band a surah heading sits in, 1200 units wide.
pub(super) struct Cartouche {
    pub(super) art: Drawing,
    pub(super) height: f32,
    /// Where the name goes: `[x, y, width, height]`.
    pub(super) title: [f32; 4],
}

/// Reads path data written by `xtask ornaments`: absolute M, L, C and Z
/// commands with numbers separated by spaces.
fn svg_path(d: &str) -> Result<Path> {
    let spaced = ['M', 'L', 'C', 'Z']
        .iter()
        .fold(d.to_owned(), |d, c| d.replace(*c, &format!(" {c} ")));
    let mut tokens = spaced.split_whitespace();
    let mut path = PathBuilder::new();
    while let Some(command) = tokens.next() {
        match command {
            "M" => {
                let [x, y] = numbers(&mut tokens)?;
                path.move_to(x, y);
            }
            "L" => {
                let [x, y] = numbers(&mut tokens)?;
                path.line_to(x, y);
            }
            "C" => {
                let [a, b, c, d, x, y] = numbers(&mut tokens)?;
                path.cubic_to(a, b, c, d, x, y);
            }
            "Z" => path.close(),
            other => anyhow::bail!("unknown path command {other}"),
        }
    }
    path.finish().context("empty path")
}

fn numbers<const N: usize>(tokens: &mut std::str::SplitWhitespace) -> Result<[f32; N]> {
    let mut out = [0.; N];
    for slot in &mut out {
        *slot = tokens.next().context("short path")?.parse()?;
    }
    Ok(out)
}

pub struct Decor {
    ornaments: Ornaments,
    band: Drawing,
    corner: Drawing,
    pub(super) cartouche: Arc<Cartouche>,
    badge: Drawing,
    /// Painted on first use: `[style][opening]`.
    frames: [[OnceCell<Option<Pixels>>; 2]; 2],
    badge_pixels: OnceCell<Option<Pixels>>,
}

impl Decor {
    pub fn open(host: &dyn Host) -> Result<Self> {
        let ornaments: Ornaments = serde_json::from_slice(&host.read("ornaments.json")?)?;
        Ok(Self {
            band: Drawing::parse(&ornaments.band)?,
            corner: Drawing::parse(&ornaments.corner)?,
            cartouche: Arc::new(Cartouche {
                art: Drawing::parse(&ornaments.cartouche)?,
                height: ornaments.cartouche.size[1],
                title: ornaments.title,
            }),
            badge: Drawing::parse(&ornaments.badge)?,
            frames: Default::default(),
            badge_pixels: OnceCell::new(),
            ornaments,
        })
    }

    /// The page's layout in `style`, in page units.
    pub fn frame(&self, style: PageStyle, opening: bool) -> &Frame {
        let (full, compact) = (&self.ornaments.full, &self.ornaments.compact);
        match (style, opening) {
            (PageStyle::Full, true) => &full.opening.frame,
            (PageStyle::Full, false) => &full.regular.frame,
            (PageStyle::Compact, true) => &compact.opening,
            (PageStyle::Compact, false) => &compact.regular,
        }
    }

    pub fn margins(&self, opening: bool) -> &Margins {
        match opening {
            true => &self.ornaments.full.opening.margins,
            false => &self.ornaments.full.regular.margins,
        }
    }

    /// The badge's size in its own units and where its words go.
    pub fn badge_box(&self) -> ([f32; 2], [f32; 4]) {
        (self.ornaments.badge.size, self.ornaments.badge_text)
    }

    /// The frame painted one pixel per page unit, shared by every page.
    pub fn frame_pixels(&self, style: PageStyle, opening: bool) -> Option<Pixels> {
        let index = match style {
            PageStyle::Full => 0,
            PageStyle::Compact => 1,
        };
        self.frames[index][usize::from(opening)]
            .get_or_init(|| {
                self.paint_frame(style, self.frame(style, opening))
                    .map(|pix| pixels(&pix))
            })
            .clone()
    }

    pub fn badge_pixels(&self) -> Option<Pixels> {
        self.badge_pixels
            .get_or_init(|| {
                // Twice its units, since it is small and drawn often enlarged.
                let [w, h] = self.ornaments.badge.size;
                let mut pix = Pixmap::new((2. * w).ceil() as u32, (2. * h).ceil() as u32)?;
                self.badge.paint(&mut pix, Transform::from_scale(2., 2.));
                Some(pixels(&pix))
            })
            .clone()
    }

    fn paint_frame(&self, style: PageStyle, frame: &Frame) -> Option<Pixmap> {
        let [w, h] = frame.size;
        let mut pix = Pixmap::new(w.ceil() as u32, h.ceil() as u32)?;
        match style {
            // A full page is a sheet of paper with the frame on it.
            PageStyle::Full => pix.fill(color(SHEET)),
            PageStyle::Compact => {}
        }
        for part in &frame.parts {
            match part {
                Part::Rect {
                    rect: [x, y, w, h],
                    fill,
                } => {
                    let mut paint = Paint::default();
                    paint.set_color(color(fill.0));
                    if let Some(rect) = Rect::from_xywh(*x, *y, *w, *h) {
                        pix.fill_rect(rect, &paint, Transform::identity(), None);
                    }
                }
                Part::Art {
                    piece,
                    matrix: [a, b, c, d, e, f],
                } => {
                    let art = match piece {
                        Piece::Band => &self.band,
                        Piece::Corner => &self.corner,
                    };
                    art.paint(&mut pix, Transform::from_row(*a, *b, *c, *d, *e, *f));
                }
            }
        }
        Some(pix)
    }
}

/// Paints whole pages, frame and lines, without the app around them.
/// PAGES="2 50" STYLE=full cargo test -p hifz draw_sheets -- --ignored
/// Then: magick -size WxH -depth 8 rgba:build/sheets/50-WxH.rgba 50.png
#[cfg(test)]
#[test]
#[ignore]
fn draw_sheets() -> Result<()> {
    use tiny_skia::PixmapPaint;
    let host = crate::Local;
    let glyphs = Glyphs::open(&host.read("glyphs/shared.bin")?)?;
    let decor = Decor::open(&host)?;
    let style = match std::env::var("STYLE").as_deref() {
        Ok("full") => PageStyle::Full,
        _ => PageStyle::Compact,
    };
    std::fs::create_dir_all("build/sheets")?;
    for n in std::env::var("PAGES")?.split_whitespace() {
        let sheet = Sheet::load(
            &host,
            &glyphs,
            &decor,
            Page(n.parse()?),
            None,
            crate::practice::Display::Read,
        )?;
        let frame = decor.frame(style, sheet.opening());
        let mut pix = decor.paint_frame(style, frame).context("frame")?;
        for (i, row) in sheet.rows.iter().enumerate() {
            let (line, _) = sheet.geometry.raster(&row.content, &row.styles)?;
            pix.draw_pixmap(
                frame.text[0].round() as i32,
                (frame.text[1] + i as f32 * sheet.step()).round() as i32,
                line.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
        std::fs::write(
            format!("build/sheets/{n}-{}x{}.rgba", pix.width(), pix.height()),
            pix.data(),
        )?;
    }
    Ok(())
}

/// tiny-skia stores premultiplied colors, Rune expects straight RGBA.
pub(super) fn pixels(pix: &Pixmap) -> Pixels {
    let rgba = pix
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let c = pixel.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Pixels::from_rgba(pix.width(), pix.height(), rgba)
}

pub(super) fn color(rgb: u32) -> tiny_skia::Color {
    let [_, r, g, b] = rgb.to_be_bytes();
    tiny_skia::Color::from_rgba8(r, g, b, 255)
}
