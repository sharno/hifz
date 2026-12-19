//! The page's ornaments, drawn in the style of the Madinah Mushaf: the frame
//! around the text, the surah cartouche and the hizb badge.
//!
//! `xtask ornaments` writes them as SVG path data so the native and web
//! readers draw the same shapes. Frames come laid out for each page style and
//! page geometry, so neither reader repeats the layout arithmetic.
use serde::{Deserialize, Serialize};

/// An sRGB color written as `#rrggbb`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Ink(pub u32);

impl TryFrom<String> for Ink {
    type Error = String;
    fn try_from(hex: String) -> Result<Self, String> {
        hex.strip_prefix('#')
            .filter(|digits| digits.len() == 6)
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
            .map(Ink)
            .ok_or_else(|| format!("not a #rrggbb color: {hex}"))
    }
}

impl From<Ink> for String {
    fn from(ink: Ink) -> String {
        format!("#{:06x}", ink.0)
    }
}

/// One filled shape. `d` uses absolute M, L, C and Z commands only.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Layer {
    pub fill: Ink,
    pub d: String,
}

/// A drawing in its own `size` box, painted layer by layer.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Art {
    pub size: [f32; 2],
    pub layers: Vec<Layer>,
}

/// The arts a frame places.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Piece {
    Band,
    Corner,
}

/// One step of drawing a frame, in page units.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Part {
    /// `[x, y, width, height]`.
    Rect { rect: [f32; 4], fill: Ink },
    /// An art mapped by the SVG matrix `[a, b, c, d, e, f]`.
    Art { piece: Piece, matrix: [f32; 6] },
}

/// What a full page adds around the frame, in page units.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct Margins {
    /// Baseline of the juz and surah names above the frame.
    pub header: f32,
    /// Baseline of the page number below the frame.
    pub footer: f32,
    /// Font size of the header and the page number.
    pub text: f32,
    /// The frame's outer left and right edges, where the header names align.
    pub edges: [f32; 2],
    /// The left edge of the badge column on each side: `[left, right]`.
    pub badge: [f32; 2],
    /// The badge's drawn width; its height follows the badge art.
    pub badge_width: f32,
}

/// A page laid out in one style: `size` is the whole page, and the text block
/// (1200 units wide, rows plus their bleed tall) starts at `text`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Frame {
    pub size: [f32; 2],
    pub text: [f32; 2],
    pub parts: Vec<Part>,
}

/// A full page: the frame and what sits around it.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Full {
    pub frame: Frame,
    pub margins: Margins,
}

/// Layouts for the eight-line opening pages and for every other page.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Frames<F> {
    pub opening: F,
    pub regular: F,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Ornaments {
    pub band: Art,
    pub corner: Art,
    /// Fills a heading row, 1200 units wide; the surah name goes in its middle.
    pub cartouche: Art,
    /// Where the name goes in the cartouche: `[x, y, width, height]`.
    pub title: [f32; 4],
    pub badge: Art,
    /// Where the badge's words go: `[x, y, width, height]` in the badge's box.
    pub badge_text: [f32; 4],
    pub full: Frames<Full>,
    pub compact: Frames<Frame>,
}

impl Ornaments {
    pub fn art(&self, piece: Piece) -> &Art {
        match piece {
            Piece::Band => &self.band,
            Piece::Corner => &self.corner,
        }
    }
}
