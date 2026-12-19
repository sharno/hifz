//! Draws the page ornaments in the style of the Madinah Mushaf (the King Fahd
//! Complex's 1441 AH Hafs print): a green band of vines and pink flowers
//! between pale rules, a cartouche for surah names and an arched hizb badge.
//! These are our own drawings that follow its layout and palette.
//!
//! `cargo run -p xtask -- ornaments` writes `book/ornaments.json`.
use anyhow::Result;
use book::ornaments::{Art, Frame, Frames, Full, Ink, Layer, Margins, Ornaments, Part, Piece};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

const GREEN: Ink = Ink(0x4b8e40);
const DARK: Ink = Ink(0x33492d);
const RING: Ink = Ink(0xbacbb0);
const PALE: Ink = Ink(0xe3e8db);
const VINE: Ink = Ink(0xf1f3ec);
const PINK: Ink = Ink(0xd966a8);
const RULE: Ink = Ink(0x22271d);
const PAPER: Ink = Ink(0xfdfdfb);

const TEXT_WIDTH: f32 = 1200.;
/// Rows times their step plus 40 units of bleed above and below.
const REGULAR_HEIGHT: f32 = 15. * 124. + 80.;
const OPENING_HEIGHT: f32 = 8. * 178. + 80.;

const BAND: [f32; 2] = [160., 100.];
const CORNER: f32 = 100.;
const BADGE: [f32; 2] = [100., 170.];
/// How far a band's edge lobes rise above it, in band units.
const LOBE: f32 = 24.;

pub fn write() -> Result<()> {
    let ornaments = Ornaments {
        band: band(),
        corner: corner(),
        cartouche: cartouche(),
        title: [410., 22., 380., 80.],
        badge: badge(),
        badge_text: [14., 100., 72., 62.],
        full: Frames {
            opening: full(OPENING_HEIGHT),
            regular: full(REGULAR_HEIGHT),
        },
        compact: Frames {
            opening: frame(&COMPACT, OPENING_HEIGHT, [0., 0.]),
            regular: frame(&COMPACT, REGULAR_HEIGHT, [0., 0.]),
        },
    };
    std::fs::write("book/ornaments.json", serde_json::to_vec(&ornaments)?)?;
    Ok(())
}

/// Widths from the text outward: white gap, black rule, pale ring, band.
/// Dark lines of `LINE` edge the band on both sides, and its lobes rise
/// beyond it over a thin pale strip.
///
/// The text block keeps 40 empty units on every side, for marks above and
/// below lines and for the side bearings. The frame reaches `overlap` into
/// that space, so a phone keeps its text large.
struct Widths {
    overlap: f32,
    gap: f32,
    rule: f32,
    ring: f32,
    band: f32,
}
const LINE: f32 = 2.;
const COMPACT: Widths = Widths {
    overlap: 32.,
    gap: 6.,
    rule: 2.,
    ring: 4.,
    band: 22.,
};
const FULL: Widths = Widths {
    overlap: 16.,
    gap: 14.,
    rule: 3.,
    ring: 8.,
    band: 60.,
};
/// A full page's header and footer strips, and its badge columns.
const STRIP: f32 = 90.;
const COLUMN: f32 = 130.;
const BADGE_WIDTH: f32 = 100.;

impl Widths {
    /// Room outside the band for its lobes.
    fn outer(&self) -> f32 {
        LOBE * self.band / BAND[1]
    }
    /// How far the frame reaches beyond the text block.
    fn margin(&self) -> f32 {
        self.gap + self.rule + self.ring + LINE + self.band + LINE + self.outer() - self.overlap
    }
}

fn full(height: f32) -> Full {
    let frame = frame(&FULL, height, [COLUMN, STRIP]);
    let [width, total] = frame.size;
    Full {
        margins: Margins {
            header: STRIP * 0.72,
            footer: total - STRIP * 0.28,
            text: 46.,
            edges: [COLUMN, width - COLUMN],
            badge: [
                (COLUMN - BADGE_WIDTH) / 2.,
                width - COLUMN + (COLUMN - BADGE_WIDTH) / 2.,
            ],
            badge_width: BADGE_WIDTH,
        },
        frame,
    }
}

/// The frame around a text block `height` tall, with `[x, y]` of space
/// outside it on each side.
fn frame(w: &Widths, height: f32, [sx, sy]: [f32; 2]) -> Frame {
    let m = w.margin();
    let (fx, fy, fw, fh) = (sx, sy, TEXT_WIDTH + 2. * m, height + 2. * m);
    // Nested rectangles, inset from the frame's outer edge.
    let inset = |d: f32, fill: Ink| Part::Rect {
        rect: [fx + d, fy + d, fw - 2. * d, fh - 2. * d],
        fill,
    };
    let outer = w.outer();
    let edge = outer + LINE;
    let inner = edge + w.band;
    let scale = w.band / BAND[1];
    let strip = outer * 0.3;
    let mut parts = vec![
        inset(outer - strip - LINE / 2., DARK),
        inset(outer - strip, RING),
        inset(outer, DARK),
        inset(edge, GREEN),
    ];
    // Tiles stretch a little so a whole number fills each side between corners.
    let tiles = |length: f32| {
        let n = (length / (BAND[0] * scale)).round().max(1.);
        (n as usize, length / n)
    };
    let (across, t) = tiles(fw - 2. * inner);
    let (down, v) = tiles(fh - 2. * inner);
    let u = t / BAND[0];
    let k = v / BAND[0];
    let art = |matrix| Part::Art {
        piece: Piece::Band,
        matrix,
    };
    parts.extend((0..across).flat_map(|i| {
        let x = fx + inner + i as f32 * t;
        [
            art([u, 0., 0., scale, x, fy + edge]),
            art([u, 0., 0., -scale, x, fy + fh - edge]),
        ]
    }));
    parts.extend((0..down).flat_map(|i| {
        let y = fy + inner + i as f32 * v;
        [
            art([0., k, scale, 0., fx + edge, y]),
            art([0., k, -scale, 0., fx + fw - edge, y]),
        ]
    }));
    // The corner art faces top left; mirror it into the other corners.
    let c = w.band / CORNER;
    let (left, top, right, bottom) = (fx + edge, fy + edge, fx + fw - edge, fy + fh - edge);
    parts.extend(
        [
            (c, c, left, top),
            (-c, c, right, top),
            (c, -c, left, bottom),
            (-c, -c, right, bottom),
        ]
        .map(|(a, d, x, y)| Part::Art {
            piece: Piece::Corner,
            matrix: [a, 0., 0., d, x, y],
        }),
    );
    parts.extend([
        inset(inner, DARK),
        inset(inner + LINE, RING),
        inset(inner + LINE + w.ring, RULE),
        inset(inner + LINE + w.ring + w.rule, PAPER),
    ]);
    Frame {
        size: [fw + 2. * sx, fh + 2. * sy],
        text: [sx + m, sy + m],
        parts,
    }
}

/// Collects filled shapes in drawing order, merging runs of one color.
#[derive(Default)]
struct Pen {
    layers: Vec<Layer>,
}

impl Pen {
    fn fill(&mut self, fill: Ink, d: String) {
        match self.layers.last_mut() {
            Some(last) if last.fill == fill => last.d.push_str(&d),
            Some(_) | None => self.layers.push(Layer { fill, d }),
        }
    }
    fn art(self, size: [f32; 2]) -> Art {
        Art {
            size,
            layers: self.layers,
        }
    }
}

fn n(v: f32) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map(str::to_owned).unwrap_or(s)
}
fn pt([x, y]: [f32; 2]) -> String {
    format!("{} {}", n(x), n(y))
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> String {
    format!(
        "M{}L{}L{}L{}Z",
        pt([x, y]),
        pt([x + w, y]),
        pt([x + w, y + h]),
        pt([x, y + h])
    )
}

fn polygon(points: &[[f32; 2]]) -> String {
    match points.split_first() {
        Some((first, rest)) => {
            let lines: String = rest.iter().map(|p| format!("L{}", pt(*p))).collect();
            format!("M{}{lines}Z", pt(*first))
        }
        None => String::new(),
    }
}

fn circle(cx: f32, cy: f32, r: f32) -> String {
    let k = 0.5523 * r;
    format!(
        "M{}C{} {} {}C{} {} {}C{} {} {}C{} {} {}Z",
        pt([cx + r, cy]),
        pt([cx + r, cy + k]),
        pt([cx + k, cy + r]),
        pt([cx, cy + r]),
        pt([cx - k, cy + r]),
        pt([cx - r, cy + k]),
        pt([cx - r, cy]),
        pt([cx - r, cy - k]),
        pt([cx - k, cy - r]),
        pt([cx, cy - r]),
        pt([cx + k, cy - r]),
        pt([cx + r, cy - k]),
        pt([cx + r, cy]),
    )
}

/// A teardrop from `(cx, cy)` pointing at `angle`, `len` long and `w` wide.
fn petal(cx: f32, cy: f32, angle: f32, len: f32, w: f32) -> String {
    let (s, c) = angle.sin_cos();
    let at = |along: f32, side: f32| [cx + c * along - s * side, cy + s * along + c * side];
    let half = w / 2.;
    format!(
        "M{}C{} {} {}C{} {} {}Z",
        pt(at(0., 0.)),
        pt(at(len * 0.2, half)),
        pt(at(len * 0.65, half * 0.9)),
        pt(at(len, 0.)),
        pt(at(len * 0.65, -half * 0.9)),
        pt(at(len * 0.2, -half)),
        pt(at(0., 0.)),
    )
}

/// A stroke `half` wide on each side of the curve through `points`.
fn tube(points: &[[f32; 2]], half: f32) -> String {
    let normal = |i: usize| {
        let [ax, ay] = points[i.saturating_sub(1)];
        let [bx, by] = points[(i + 1).min(points.len() - 1)];
        let (dx, dy) = (bx - ax, by - ay);
        let len = (dx * dx + dy * dy).sqrt().max(f32::EPSILON);
        [-dy / len, dx / len]
    };
    let side = |sign: f32, i: usize| {
        let ([x, y], [nx, ny]) = (points[i], normal(i));
        [x + sign * half * nx, y + sign * half * ny]
    };
    let upper = (0..points.len()).map(|i| side(1., i));
    let lower = (0..points.len()).rev().map(|i| side(-1., i));
    polygon(&upper.chain(lower).collect::<Vec<_>>())
}

/// Points on `y(x)` for x in `from..to`, two units apart.
fn wave(from: f32, to: f32, y: impl Fn(f32) -> f32) -> Vec<[f32; 2]> {
    let steps = ((to - from) / 2.).ceil().max(1.) as usize;
    (0..=steps)
        .map(|i| from + (to - from) * i as f32 / steps as f32)
        .map(|x| [x, y(x)])
        .collect()
}

/// A spiral leaving `(cx, cy)` at `angle`, turning `turn` radians (its sign
/// picks the direction) while its radius shrinks from `r`.
fn curl(cx: f32, cy: f32, angle: f32, r: f32, turn: f32) -> Vec<[f32; 2]> {
    let steps = 40;
    let (s, c) = angle.sin_cos();
    // The spiral's centre sits to the side the curl turns toward.
    let side = turn.signum();
    let (ox, oy) = (cx - side * s * r, cy + side * c * r);
    let start = angle - side * FRAC_PI_2;
    (0..=steps)
        .map(|i| i as f32 / steps as f32)
        .map(|t| {
            let (a, radius) = (start + turn * t, r * (1. - 0.65 * t));
            [ox + radius * a.cos(), oy + radius * a.sin()]
        })
        .collect()
}

/// A white stem edged in dark green.
fn stem(pen: &mut Pen, points: &[[f32; 2]], half: f32) {
    pen.fill(DARK, tube(points, half + 1.8));
    pen.fill(VINE, tube(points, half));
}

/// A rounded lobe on a base `width` wide centred on `(cx, cy)`, bulging
/// `height` toward `angle`.
fn lobe(cx: f32, cy: f32, angle: f32, width: f32, height: f32) -> String {
    let (s, c) = angle.sin_cos();
    let at = |along: f32, side: f32| [cx + c * along - s * side, cy + s * along + c * side];
    let half = width / 2.;
    format!(
        "M{}C{} {} {}C{} {} {}Z",
        pt(at(0., half)),
        pt(at(height * 0.7, half)),
        pt(at(height, half * 0.55)),
        pt(at(height, 0.)),
        pt(at(height, -half * 0.55)),
        pt(at(height * 0.7, -half)),
        pt(at(0., -half)),
    )
}

/// A pink tulip of three petals rising from `(cx, cy)` toward `angle`.
fn tulip(pen: &mut Pen, cx: f32, cy: f32, angle: f32, size: f32) {
    let petals = |grow: f32| -> String {
        [(0., 1., 0.42), (-0.62, 0.72, 0.36), (0.62, 0.72, 0.36)]
            .iter()
            .map(|(turn, len, width)| {
                petal(cx, cy, angle + turn, size * len * grow, size * width * grow)
            })
            .collect()
    };
    pen.fill(DARK, petals(1.14));
    pen.fill(PINK, petals(1.));
    let (s, c) = angle.sin_cos();
    pen.fill(
        VINE,
        petal(
            cx + c * size * 0.18,
            cy + s * size * 0.18,
            angle,
            size * 0.5,
            size * 0.08,
        ),
    );
    pen.fill(
        DARK,
        lobe(
            cx,
            cy,
            angle + std::f32::consts::PI,
            size * 0.42,
            size * 0.2,
        ),
    );
    pen.fill(
        RING,
        lobe(
            cx,
            cy - s * 1.,
            angle + std::f32::consts::PI,
            size * 0.32,
            size * 0.13,
        ),
    );
}

/// Eight petals, alternating pink and pale, around a pink heart.
fn rosette(pen: &mut Pen, cx: f32, cy: f32, r: f32) {
    let angle = |i: usize| i as f32 * TAU / 8.;
    pen.fill(DARK, circle(cx, cy, r * 1.04));
    pen.fill(
        GREEN,
        (0..8)
            .map(|i| petal(cx, cy, angle(i), r, r * 0.5))
            .collect(),
    );
    for (ink, from) in [(PINK, 0), (RING, 1)] {
        pen.fill(
            ink,
            (from..8)
                .step_by(2)
                .map(|i| petal(cx, cy, angle(i), r * 0.88, r * 0.36))
                .collect(),
        );
    }
    pen.fill(DARK, circle(cx, cy, r * 0.27));
    pen.fill(PINK, circle(cx, cy, r * 0.2));
    pen.fill(VINE, circle(cx, cy, r * 0.07));
}

/// A pale lobe on the band's outer edge, edged in dark green.
fn edge_lobe(pen: &mut Pen, cx: f32, cy: f32, angle: f32, width: f32) {
    pen.fill(DARK, lobe(cx, cy, angle, width, LOBE));
    pen.fill(RING, lobe(cx, cy, angle, width - 7., LOBE - 3.5));
}

/// One tile of the frame band, `BAND` in size. Its top edge faces outward;
/// a lobe rises `LOBE` above it.
fn band() -> Art {
    let [w, h] = BAND;
    let mid = w / 2.;
    // Crests near the outer edge at the tile's ends, a trough under the tulip.
    let vine = |x: f32| h * 0.5 - 24. * (TAU * x / w).cos();
    let mut pen = Pen::default();
    edge_lobe(&mut pen, mid, 1., -FRAC_PI_2, 70.);
    pen.fill(GREEN, rect(0., 0., w, h));
    // The vine runs past both ends so neighboring tiles join without a seam.
    stem(&mut pen, &wave(-2., w + 2., vine), 3.2);
    for side in [-1., 1.] {
        let x = mid + side * 46.;
        stem(
            &mut pen,
            &curl(x, vine(x), FRAC_PI_2 + side * 0.5, 15., side * -4.2),
            2.4,
        );
        tulip(
            &mut pen,
            mid + side * 58.,
            h * 0.88,
            -FRAC_PI_2 - side * 0.35,
            20.,
        );
    }
    tulip(&mut pen, mid, vine(mid) - 2., -FRAC_PI_2, 66.);
    pen.art(BAND)
}

fn corner() -> Art {
    let mut pen = Pen::default();
    edge_lobe(&mut pen, 12., 12., -3. * FRAC_PI_4, 80.);
    pen.fill(GREEN, rect(0., 0., CORNER, CORNER));
    let c = CORNER / 2.;
    for angle in [-FRAC_PI_4, 3. * FRAC_PI_4] {
        let (s, k) = angle.sin_cos();
        stem(
            &mut pen,
            &curl(c + k * 8., c + s * 8., angle - FRAC_PI_2, 18., 3.8),
            2.6,
        );
    }
    tulip(&mut pen, c + 14., c + 14., -3. * FRAC_PI_4, 72.);
    pen.art([CORNER, CORNER])
}

/// The surah name's cartouche, for a heading row 124 units tall.
fn cartouche() -> Art {
    let (w, mid) = (TEXT_WIDTH, 62.);
    let period = 160.;
    let vine = |x: f32| mid + 24. * (TAU * x / period).sin();
    let mut pen = Pen::default();
    pen.fill(DARK, rect(0., 4., w, 116.));
    pen.fill(RING, rect(2., 6., w - 4., 112.));
    pen.fill(DARK, rect(7., 11., w - 14., 102.));
    pen.fill(GREEN, rect(9., 13., w - 18., 98.));
    for (from, to) in [(9., 340.), (860., w - 9.)] {
        stem(&mut pen, &wave(from, to, vine), 3.);
    }
    // Each crest and trough of the vine carries a tulip into the wider space
    // beyond it, and a curl between them, clear of the rosettes and medallion.
    let clear = |x: f32| {
        ((30.0..310.).contains(&x) || (890.0..1170.).contains(&x))
            && (x - 200.).abs() > 62.
            && (x - 1000.).abs() > 62.
    };
    let extremes = (0..16).map(|i| (i, period / 4. + i as f32 * period / 2.));
    extremes
        .clone()
        .filter(|(_, x)| clear(*x))
        .for_each(|(i, x)| {
            let toward = if i % 2 == 0 { -FRAC_PI_2 } else { FRAC_PI_2 };
            tulip(&mut pen, x, vine(x), toward, 34.);
        });
    extremes
        .map(|(i, x)| (i, x + period / 4.))
        .filter(|(_, x)| clear(*x))
        .for_each(|(i, x)| {
            let side = if i % 2 == 0 { 1. } else { -1. };
            stem(
                &mut pen,
                &curl(x, vine(x), side * FRAC_PI_2, 14., side * 4.),
                2.2,
            );
        });
    for x in [200., 1000.] {
        rosette(&mut pen, x, mid, 44.);
    }
    let medallion = |l: f32, r: f32, t: f32, b: f32| {
        format!(
            "M{}C{} {} {}L{}C{} {} {}C{} {} {}L{}C{} {} {}Z",
            pt([l, mid]),
            pt([l + 40., mid]),
            pt([l + 54., t]),
            pt([l + 114., t]),
            pt([r - 114., t]),
            pt([r - 54., t]),
            pt([r - 40., mid]),
            pt([r, mid]),
            pt([r - 40., mid]),
            pt([r - 54., b]),
            pt([r - 114., b]),
            pt([l + 114., b]),
            pt([l + 54., b]),
            pt([l + 40., mid]),
            pt([l, mid]),
        )
    };
    pen.fill(DARK, medallion(320., 880., 12., 112.));
    pen.fill(PALE, medallion(330., 870., 17., 107.));
    pen.fill(PINK, circle(330., mid, 6.) + &circle(870., mid, 6.));
    pen.art([w, 124.])
}

/// A pointed arch for the margin, with a vine in its crown.
fn badge() -> Art {
    let arch = |l: f32, r: f32, top: f32, shoulder: f32, bottom: f32| {
        let c = (l + r) / 2.;
        format!(
            "M{}L{}C{} {} {}C{} {} {}L{}Z",
            pt([l, bottom]),
            pt([l, shoulder]),
            pt([l, shoulder - 26.]),
            pt([c - 20., shoulder - 36.]),
            pt([c, top]),
            pt([c + 20., shoulder - 36.]),
            pt([r, shoulder - 26.]),
            pt([r, shoulder]),
            pt([r, bottom]),
        )
    };
    let mut pen = Pen::default();
    pen.fill(DARK, rect(49., 0., 2., 16.) + &circle(50., 17., 3.5));
    pen.fill(DARK, arch(6., 94., 20., 84., 168.));
    pen.fill(RING, arch(9., 91., 26., 85., 165.));
    pen.fill(DARK, arch(16., 84., 36., 92., 96.));
    pen.fill(GREEN, arch(18., 82., 41., 92., 94.));
    pen.fill(DARK, petal(50., 90., -FRAC_PI_2, 46., 22.));
    pen.fill(VINE, petal(50., 88., -FRAC_PI_2, 42., 15.));
    pen.fill(PINK, petal(50., 84., -FRAC_PI_2, 30., 9.));
    for side in [-1., 1.] {
        pen.fill(
            VINE,
            petal(50. + side * 6., 88., -FRAC_PI_2 + side * 0.9, 24., 9.),
        );
    }
    pen.fill(PALE, rect(12., 98., 76., 64.));
    pen.art(BADGE)
}
