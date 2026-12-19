//! Page outlines from a Mushaf Glyphs archive (MPA3, github.com/sharno/mushaf-glyphs).
//!
//! The archive replaces the 604 QPC V2 page fonts. A shared stream holds the
//! starting probabilities and a library of small shapes; each page is its own
//! range-coded stream, so any page decodes alone. Tokens follow the page
//! JSON's text rows in order, words and verse markers alike.
//!
//! This is a decoder only. It mirrors `src/archive.rs` and `src/rc.rs` of
//! mushaf-glyphs; the encoder there is the reference.

/// Why an archive could not be read.
#[derive(Debug, PartialEq, Eq)]
pub struct Invalid(pub &'static str);

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "invalid glyph archive: {}", self.0)
    }
}
impl std::error::Error for Invalid {}

const MAGIC: &[u8; 4] = b"MPA3";

/// Splits a whole archive into its shared stream and one stream per page.
pub fn split(bytes: &[u8]) -> Result<(&[u8], Vec<&[u8]>), Invalid> {
    let body = bytes
        .strip_prefix(MAGIC.as_slice())
        .ok_or(Invalid("not an MPA3 archive"))?;
    let (n, rest) = varint(body).ok_or(Invalid("page count"))?;
    let (lens, data) = (0..=n)
        .try_fold((Vec::new(), rest), |(mut lens, rest), _| {
            let (len, rest) = varint(rest)?;
            lens.push(len);
            Some((lens, rest))
        })
        .ok_or(Invalid("index"))?;
    if lens.iter().sum::<usize>() != data.len() {
        return Err(Invalid("index does not match the data"));
    }
    let (streams, _) = lens
        .iter()
        .fold((Vec::new(), data), |(mut out, rest), &len| {
            let (stream, rest) = rest.split_at(len);
            out.push(stream);
            (out, rest)
        });
    let (shared, pages) = streams.split_first().ok_or(Invalid("shared stream"))?;
    Ok((shared, pages.to_vec()))
}

fn varint(b: &[u8]) -> Option<(usize, &[u8])> {
    let n = b.iter().position(|&x| x & 0x80 == 0)? + 1;
    let v = b[..n].iter().rev().try_fold(0usize, |v, &x| {
        v.checked_mul(128).map(|v| v | usize::from(x & 0x7f))
    })?;
    Some((v, &b[n..]))
}

// The range coder: LZMA's design with two-rate probabilities.

const TOP: u32 = 1 << 24;
const BITS: u32 = 12;
const ONE: u32 = 1 << BITS;

/// Probability that the next bit is 0, out of `ONE`: the mean of a fast and
/// a slow estimate.
#[derive(Clone, Copy)]
struct Prob {
    fast: u16,
    slow: u16,
}
impl Default for Prob {
    fn default() -> Self {
        Self::starting((ONE / 2) as u16)
    }
}
impl Prob {
    fn starting(p: u16) -> Self {
        Self { fast: p, slow: p }
    }
    /// A stored starting probability, quantized to a byte.
    fn prior(byte: u8) -> Self {
        Self::starting((u32::from(byte) * (ONE / 256) + ONE / 512) as u16)
    }
    fn get(self) -> u32 {
        (u32::from(self.fast) + u32::from(self.slow)) / 2
    }
    fn update(&mut self, bit: bool) {
        let step = |p: u16, shift: u32| {
            if bit {
                p - (p >> shift)
            } else {
                p + ((ONE - u32::from(p)) >> shift) as u16
            }
        };
        self.fast = step(self.fast, 4);
        self.slow = step(self.slow, 7);
    }
}

struct Decoder<'a> {
    code: u32,
    range: u32,
    data: &'a [u8],
}
impl<'a> Decoder<'a> {
    fn new(data: &'a [u8]) -> Self {
        let mut d = Self {
            code: 0,
            range: u32::MAX,
            data,
        };
        (0..5).for_each(|_| d.code = (d.code << 8) | u32::from(d.byte()));
        d
    }
    /// Past the end the stream reads as zeros, as the encoder's flush allows.
    fn byte(&mut self) -> u8 {
        match self.data.split_first() {
            Some((&b, rest)) => {
                self.data = rest;
                b
            }
            None => 0,
        }
    }
    fn bit(&mut self, p: &mut Prob) -> bool {
        let bound = (self.range >> BITS) * p.get();
        let bit = self.code >= bound;
        if bit {
            self.code -= bound;
            self.range -= bound;
        } else {
            self.range = bound;
        }
        p.update(bit);
        while self.range < TOP {
            self.range <<= 8;
            self.code = (self.code << 8) | u32::from(self.byte());
        }
        bit
    }
}

/// Every probability of a model, in the encoder's fixed order.
trait Visit {
    fn visit(&mut self, f: &mut dyn FnMut(&mut Prob));
}
impl Visit for Prob {
    fn visit(&mut self, f: &mut dyn FnMut(&mut Prob)) {
        f(self)
    }
}
impl<T: Visit> Visit for [T] {
    fn visit(&mut self, f: &mut dyn FnMut(&mut Prob)) {
        self.iter_mut().for_each(|x| x.visit(f))
    }
}
impl<T: Visit> Visit for Vec<T> {
    fn visit(&mut self, f: &mut dyn FnMut(&mut Prob)) {
        self.as_mut_slice().visit(f)
    }
}
impl<T: Visit, const N: usize> Visit for [T; N] {
    fn visit(&mut self, f: &mut dyn FnMut(&mut Prob)) {
        self.as_mut_slice().visit(f)
    }
}

const CLASSES: usize = 33;
const MODELLED: usize = 6;

/// Unsigned integers as Exp-Golomb: a unary class, then mantissa bits.
#[derive(Clone)]
struct Uint {
    class: [Prob; CLASSES],
    mant: Vec<Vec<Prob>>,
    raw: Prob,
}
impl Default for Uint {
    fn default() -> Self {
        Self {
            class: [Prob::default(); CLASSES],
            mant: (0..CLASSES)
                .map(|k| vec![Prob::default(); 1 << k.min(MODELLED)])
                .collect(),
            raw: Prob::default(),
        }
    }
}
impl Visit for Uint {
    fn visit(&mut self, f: &mut dyn FnMut(&mut Prob)) {
        self.class.visit(f);
        self.mant.visit(f);
        f(&mut self.raw)
    }
}
impl Uint {
    fn read(&mut self, d: &mut Decoder) -> u32 {
        let class = (0..CLASSES - 1)
            .take_while(|&i| d.bit(&mut self.class[i]))
            .count();
        let tree = &mut self.mant[class];
        let modelled = class.min(MODELLED);
        let top = (0..modelled).fold(1usize, |node, _| {
            (node << 1) | usize::from(d.bit(&mut tree[node]))
        });
        let w = (modelled..class).fold(top as u64, |acc, _| {
            (acc << 1) | u64::from(d.bit(&mut self.raw))
        });
        (w - 1) as u32
    }
}

/// Signed integers: a zero flag, the sign, then the magnitude less one.
#[derive(Clone, Default)]
struct Int {
    zero: Prob,
    sign: Prob,
    mag: Uint,
}
impl Visit for Int {
    fn visit(&mut self, f: &mut dyn FnMut(&mut Prob)) {
        f(&mut self.zero);
        f(&mut self.sign);
        self.mag.visit(f)
    }
}
impl Int {
    fn read(&mut self, d: &mut Decoder) -> i32 {
        if d.bit(&mut self.zero) {
            return 0;
        }
        let negative = d.bit(&mut self.sign);
        let m = self.mag.read(d) as i32 + 1;
        if negative { -m } else { m }
    }
}

/// Magnitude buckets of the previous step, which sets the scale of the next.
const BUCKETS: usize = 6;
fn bucket(d: i32) -> usize {
    match d.unsigned_abs() {
        0..=1 => 0,
        2..=3 => 1,
        4..=7 => 2,
        8..=15 => 3,
        16..=31 => 4,
        _ => 5,
    }
}

#[derive(Clone)]
struct Models {
    count: Uint,
    em: Int,
    rows: Uint,
    tokens: Uint,
    advance: Uint,
    coarse: Prob,
    fine: Prob,
    contours: Uint,
    points: [Uint; 3],
    start: [Int; 2],
    on: [Prob; 5],
    coord: Vec<Int>,
    uses: Uint,
    id: Uint,
    first: Int,
    place: [Int; 2],
}
impl Visit for Models {
    fn visit(&mut self, f: &mut dyn FnMut(&mut Prob)) {
        let Self {
            count,
            em,
            rows,
            tokens,
            advance,
            coarse,
            fine,
            contours,
            points,
            start,
            on,
            coord,
            uses,
            id,
            first,
            place,
        } = self;
        count.visit(f);
        em.visit(f);
        rows.visit(f);
        tokens.visit(f);
        advance.visit(f);
        coarse.visit(f);
        fine.visit(f);
        contours.visit(f);
        points.visit(f);
        start.visit(f);
        on.visit(f);
        coord.visit(f);
        uses.visit(f);
        id.visit(f);
        first.visit(f);
        place.visit(f);
    }
}
impl Models {
    fn new() -> Self {
        Self {
            count: Uint::default(),
            em: Int::default(),
            rows: Uint::default(),
            tokens: Uint::default(),
            advance: Uint::default(),
            coarse: Prob::default(),
            fine: Prob::default(),
            contours: Uint::default(),
            points: Default::default(),
            start: Default::default(),
            on: [Prob::default(); 5],
            coord: vec![Int::default(); 2 * 4 * BUCKETS * BUCKETS],
            uses: Uint::default(),
            id: Uint::default(),
            first: Int::default(),
            place: Default::default(),
        }
    }
}

/// How finely a token's points were stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grid {
    /// A quarter display pixel.
    Coarse,
    /// A sixteenth of a display pixel.
    Fine,
    /// The original font units.
    Units,
}
impl Grid {
    /// Font units per grid step on a page drawn at `scale` display px per unit.
    fn units(self, scale: f32) -> f32 {
        match self {
            Self::Coarse => 0.25 / scale,
            Self::Fine => 0.25 / 4. / scale,
            Self::Units => 1.,
        }
    }
    fn level(self) -> usize {
        match self {
            Self::Coarse => 0,
            Self::Fine => 1,
            Self::Units => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct GridPt {
    x: i32,
    y: i32,
}
impl std::ops::Add for GridPt {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self {
            x: self.x + o.x,
            y: self.y + o.y,
        }
    }
}
impl std::ops::Sub for GridPt {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self {
            x: self.x - o.x,
            y: self.y - o.y,
        }
    }
}

/// A stored point: on the curve, or a quadratic control. Between two
/// controls the curve passes their midpoint, as in TrueType.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    On,
    Quad,
}
impl Kind {
    fn index(self) -> usize {
        match self {
            Self::On => 0,
            Self::Quad => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stored {
    at: GridPt,
    kind: Kind,
}

/// A library shape: contours in coarse steps from its anchor.
struct Entry {
    anchor: GridPt,
    contours: Vec<Vec<Stored>>,
}

fn kind(d: &mut Decoder, m: &mut Models, ctx: usize) -> Kind {
    if d.bit(&mut m.on[ctx]) {
        Kind::On
    } else {
        Kind::Quad
    }
}

/// One contour's points after its start, each predicted by continuing half
/// the previous step.
fn points(d: &mut Decoder, m: &mut Models, n: usize, start: Stored) -> Vec<Stored> {
    (1..n).fold(vec![start], |mut out, i| {
        let prev = out[i - 1];
        let (before, step) = match i.checked_sub(2).map(|j| out[j]) {
            Some(p) => (p.kind, prev.at - p.at),
            None => (Kind::On, GridPt::default()),
        };
        let k = kind(d, m, prev.kind.index() * 2 + before.index());
        let half = |v: i32| (v + v.signum()) / 2;
        let pred = prev.at
            + GridPt {
                x: half(step.x),
                y: half(step.y),
            };
        let ctx = |axis: usize| {
            ((axis * 4 + prev.kind.index() * 2 + k.index()) * BUCKETS + bucket(step.x)) * BUCKETS
                + bucket(step.y)
        };
        let dx = m.coord[ctx(0)].read(d);
        let dy = m.coord[ctx(1)].read(d);
        out.push(Stored {
            at: pred + GridPt { x: dx, y: dy },
            kind: k,
        });
        out
    })
}

fn contours(d: &mut Decoder, m: &mut Models, grid: Grid) -> Vec<Vec<Stored>> {
    let n = m.contours.read(d);
    (0..n)
        .fold((Vec::new(), GridPt::default()), |(mut out, origin), _| {
            let len = m.points[grid.level()].read(d) as usize + 1;
            let at = origin
                + GridPt {
                    x: m.start[0].read(d),
                    y: m.start[1].read(d),
                };
            let k = kind(d, m, 4);
            out.push(points(d, m, len, Stored { at, kind: k }));
            (out, at)
        })
        .0
}

/// One drawn token of a text row: a word or a verse marker.
#[derive(Debug, PartialEq)]
pub struct Token {
    /// Advance in font units.
    pub advance: u32,
    grid: Grid,
    contours: Vec<Vec<Stored>>,
}

/// A decoded page: each text row's tokens, in reading order.
#[derive(Debug, PartialEq)]
pub struct Page {
    pub em: u16,
    pub rows: Vec<Vec<Token>>,
}

/// A contour in font units, y up, from the token's left edge.
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    pub start: (f32, f32),
    pub segments: Vec<Segment>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Line((f32, f32)),
    Quad((f32, f32), (f32, f32)),
}

impl Page {
    /// Display pixels per font unit on Hifz's 1,200 px row, which the grid
    /// steps are measured in. Hifz's page fonts gave the same advances.
    fn scale(&self, number: u16) -> f32 {
        let widest = self
            .rows
            .iter()
            .map(|row| row.iter().fold(0f32, |w, t| w + t.advance as f32))
            .fold(0f32, f32::max);
        let step: f32 = if number <= 2 { 178. } else { 124. };
        (1120. / widest).min(step * 0.76 / f32::from(self.em))
    }
    /// Every token's outline in font units, by row.
    pub fn outlines(&self, number: u16) -> Vec<Vec<(u32, Vec<Contour>)>> {
        let scale = self.scale(number);
        self.rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|t| {
                        let u = t.grid.units(scale);
                        let font = |p: GridPt| (p.x as f32 * u, p.y as f32 * u);
                        let contours = t
                            .contours
                            .iter()
                            .filter_map(|c| {
                                contour(&c.iter().map(|s| (font(s.at), s.kind)).collect::<Vec<_>>())
                            })
                            .collect();
                        (t.advance, contours)
                    })
                    .collect()
            })
            .collect()
    }
}

fn mid(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
}

/// Quadratic segments to `end` through controls joined at their midpoints.
fn quads(ctrl: &[(f32, f32)], end: (f32, f32)) -> Vec<Segment> {
    match ctrl {
        [] => vec![Segment::Line(end)],
        _ => (0..ctrl.len())
            .map(|i| {
                Segment::Quad(
                    ctrl[i],
                    ctrl.get(i + 1).map_or(end, |&next| mid(ctrl[i], next)),
                )
            })
            .collect(),
    }
}

/// A closed contour from stored points, starting on the curve.
fn contour(pts: &[((f32, f32), Kind)]) -> Option<Contour> {
    let n = pts.len();
    let Some(first) = pts.iter().position(|&(_, k)| k == Kind::On) else {
        let ctrl: Vec<_> = pts.iter().map(|p| p.0).collect();
        let start = mid(*ctrl.last()?, ctrl[0]);
        return Some(Contour {
            start,
            segments: quads(&ctrl, start),
        });
    };
    let order: Vec<_> = (1..=n).map(|k| pts[(first + k) % n]).collect();
    let segments = order
        .split_inclusive(|p| p.1 == Kind::On)
        .flat_map(|run| match run.split_last() {
            Some((end, ctrl)) => quads(&ctrl.iter().map(|p| p.0).collect::<Vec<_>>(), end.0),
            None => Vec::new(),
        })
        .collect();
    Some(Contour {
        start: pts[first].0,
        segments,
    })
}

/// What every page shares: starting probabilities and the shape library.
pub struct Glyphs {
    start: Models,
    library: Vec<Entry>,
    step: i32,
}

impl Glyphs {
    /// Reads the shared stream: the priors, then the library.
    pub fn open(shared: &[u8]) -> Result<Self, Invalid> {
        let mut d = Decoder::new(shared);
        let mut start = Models::new();
        let mut set = Prob::default();
        let mut value = vec![Prob::default(); 256];
        start.visit(&mut |p| {
            if d.bit(&mut set) {
                let v = (0..8).fold(1usize, |node, _| {
                    (node << 1) | usize::from(d.bit(&mut value[node]))
                });
                *p = Prob::prior((v - 256) as u8);
            }
        });
        // The library has its own models, starting from the defaults.
        let mut m = Models::new();
        let step = 1 + m.count.read(&mut d) as i32;
        let n = m.count.read(&mut d);
        let library = (0..n)
            .map(|_| {
                let x = step * m.start[0].read(&mut d);
                let y = step * m.start[1].read(&mut d);
                Entry {
                    anchor: GridPt { x, y },
                    contours: contours(&mut d, &mut m, Grid::Coarse),
                }
            })
            .collect();
        Ok(Self {
            start,
            library,
            step,
        })
    }

    /// Decodes one page's stream alone.
    pub fn page(&self, bytes: &[u8]) -> Result<Page, Invalid> {
        let d = &mut Decoder::new(bytes);
        let m = &mut self.start.clone();
        let em = u16::try_from(m.count.read(d)).map_err(|_| Invalid("em"))?;
        let counts: Vec<u32> = (0..m.rows.read(d)).map(|_| m.tokens.read(d)).collect();
        let rows = counts
            .into_iter()
            .map(|n| (0..n).map(|_| self.token(d, m)).collect())
            .collect::<Result<_, _>>()?;
        Ok(Page { em, rows })
    }

    fn token(&self, d: &mut Decoder, m: &mut Models) -> Result<Token, Invalid> {
        let advance = m.advance.read(d);
        let grid = if d.bit(&mut m.coarse) {
            Grid::Coarse
        } else if d.bit(&mut m.fine) {
            Grid::Fine
        } else {
            Grid::Units
        };
        let own = contours(d, m, grid);
        let placed = match grid {
            Grid::Coarse => self.uses(d, m)?,
            Grid::Fine | Grid::Units => Vec::new(),
        };
        Ok(Token {
            advance,
            grid,
            contours: own.into_iter().chain(placed).collect(),
        })
    }

    /// Library shapes the token places, right to left, moved to their places.
    fn uses(&self, d: &mut Decoder, m: &mut Models) -> Result<Vec<Vec<Stored>>, Invalid> {
        let s = self.step;
        let n = m.uses.read(d);
        let (placed, _) = (0..n).try_fold((Vec::new(), None::<i32>), |(mut out, last), _| {
            let id = m.id.read(d) as usize;
            let x = match last {
                None => s * m.first.read(d),
                Some(x0) => x0 - s * m.place[0].read(d),
            };
            let entry = self
                .library
                .get(id)
                .ok_or(Invalid("unknown library shape"))?;
            let y = entry.anchor.y + s * m.place[1].read(d);
            let at = GridPt { x, y };
            out.extend(entry.contours.iter().map(|c| {
                c.iter()
                    .map(|p| Stored {
                        at: p.at + at,
                        kind: p.kind,
                    })
                    .collect::<Vec<_>>()
            }));
            Ok((out, Some(x)))
        })?;
        Ok(placed)
    }
}
