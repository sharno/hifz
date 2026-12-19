// Page outlines from a Mushaf Glyphs archive (MPA3, github.com/sharno/mushaf-glyphs).
// A port of book/src/glyphs.rs: keep the two in step. xtask splits the archive
// into book/glyphs/shared.bin and one book/glyphs/N.bin per page.

const TOP = 2 ** 24;
const BITS = 12;
const ONE = 1 << BITS;

/** Probability that the next bit is 0, out of ONE: the mean of a fast and a slow estimate. */
class Prob {
  constructor(public fast = ONE / 2, public slow = ONE / 2) {}
  static prior(byte: number) {
    const p = byte * (ONE / 256) + ONE / 512;
    return new Prob(p, p);
  }
  clone() { return new Prob(this.fast, this.slow); }
  get() { return (this.fast + this.slow) >>> 1; }
  update(bit: boolean) {
    const step = (p: number, shift: number) => bit ? p - (p >> shift) : p + ((ONE - p) >> shift);
    this.fast = step(this.fast, 4);
    this.slow = step(this.slow, 7);
  }
}

class Decoder {
  private code = 0;
  private range = 0xffffffff;
  private pos = 0;
  constructor(private readonly data: Uint8Array) {
    for (let i = 0; i < 5; i++) this.code = ((this.code << 8) | this.byte()) >>> 0;
  }
  // Past the end the stream reads as zeros, as the encoder's flush allows.
  private byte() { return this.data[this.pos++] ?? 0; }
  bit(p: Prob): boolean {
    const bound = (this.range >>> BITS) * p.get();
    const bit = this.code >= bound;
    if (bit) {
      this.code -= bound;
      this.range -= bound;
    } else {
      this.range = bound;
    }
    p.update(bit);
    while (this.range < TOP) {
      this.range = (this.range << 8) >>> 0;
      this.code = ((this.code << 8) | this.byte()) >>> 0;
    }
    return bit;
  }
}

const CLASSES = 33;
const MODELLED = 6;
const probs = (n: number) => Array.from({length: n}, () => new Prob());

/** Unsigned integers as Exp-Golomb: a unary class, then mantissa bits. */
class Uint {
  class = probs(CLASSES);
  mant = Array.from({length: CLASSES}, (_, k) => probs(1 << Math.min(k, MODELLED)));
  raw = new Prob();
  all(): Prob[] { return [...this.class, ...this.mant.flat(), this.raw]; }
  clone() {
    const u = new Uint();
    u.class = this.class.map(p => p.clone());
    u.mant = this.mant.map(t => t.map(p => p.clone()));
    u.raw = this.raw.clone();
    return u;
  }
  read(d: Decoder): number {
    let cls = 0;
    while (cls < CLASSES - 1 && d.bit(this.class[cls]!)) cls++;
    const tree = this.mant[cls]!;
    const modelled = Math.min(cls, MODELLED);
    let node = 1;
    for (let j = 0; j < modelled; j++) node = (node << 1) | Number(d.bit(tree[node]!));
    // Classes past 30 overflow 32-bit shifts; plain arithmetic stays exact.
    let w = node;
    for (let j = modelled; j < cls; j++) w = w * 2 + Number(d.bit(this.raw));
    return w - 1;
  }
}

/** Signed integers: a zero flag, the sign, then the magnitude less one. */
class Int {
  zero = new Prob();
  sign = new Prob();
  mag = new Uint();
  all(): Prob[] { return [this.zero, this.sign, ...this.mag.all()]; }
  clone() {
    const i = new Int();
    i.zero = this.zero.clone();
    i.sign = this.sign.clone();
    i.mag = this.mag.clone();
    return i;
  }
  read(d: Decoder): number {
    if (d.bit(this.zero)) return 0;
    const negative = d.bit(this.sign);
    const m = this.mag.read(d) + 1;
    return negative ? -m : m;
  }
}

const BUCKETS = 6;
function bucket(v: number) {
  const a = Math.abs(v);
  return a <= 1 ? 0 : a <= 3 ? 1 : a <= 7 ? 2 : a <= 15 ? 3 : a <= 31 ? 4 : 5;
}

class Models {
  count = new Uint();
  em = new Int();
  rows = new Uint();
  tokens = new Uint();
  advance = new Uint();
  coarse = new Prob();
  fine = new Prob();
  contours = new Uint();
  points = [new Uint(), new Uint(), new Uint()] as const;
  start = [new Int(), new Int()] as const;
  on = probs(5);
  coord = Array.from({length: 2 * 4 * BUCKETS * BUCKETS}, () => new Int());
  uses = new Uint();
  id = new Uint();
  first = new Int();
  place = [new Int(), new Int()] as const;
  /** Every probability, in the encoder's fixed order. */
  all(): Prob[] {
    return [
      ...this.count.all(), ...this.em.all(), ...this.rows.all(), ...this.tokens.all(), ...this.advance.all(),
      this.coarse, this.fine, ...this.contours.all(), ...this.points.flatMap(u => u.all()),
      ...this.start.flatMap(i => i.all()), ...this.on, ...this.coord.flatMap(i => i.all()),
      ...this.uses.all(), ...this.id.all(), ...this.first.all(), ...this.place.flatMap(i => i.all()),
    ];
  }
  clone() {
    const m = new Models();
    const from = this.all();
    m.all().forEach((p, i) => { const q = from[i]!; p.fast = q.fast; p.slow = q.slow; });
    return m;
  }
}

type Kind = "on" | "quad";
const index = (k: Kind) => k === "on" ? 0 : 1;
type Grid = "coarse" | "fine" | "units";
const level = (g: Grid) => g === "coarse" ? 0 : g === "fine" ? 1 : 2;
type Stored = Readonly<{ x: number; y: number; kind: Kind }>;
type Entry = Readonly<{ anchorY: number; contours: readonly (readonly Stored[])[] }>;

const kind = (d: Decoder, m: Models, ctx: number): Kind => d.bit(m.on[ctx]!) ? "on" : "quad";
// Rust's integer division truncates toward zero.
const half = (v: number) => Math.trunc((v + Math.sign(v)) / 2);

/** One contour's points after its start, each predicted by continuing half the previous step. */
function points(d: Decoder, m: Models, n: number, start: Stored): Stored[] {
  const out = [start];
  for (let i = 1; i < n; i++) {
    const prev = out[i - 1]!;
    const before = out[i - 2];
    const step = before ? {x: prev.x - before.x, y: prev.y - before.y} : {x: 0, y: 0};
    const k = kind(d, m, index(prev.kind) * 2 + index(before?.kind ?? "on"));
    const ctx = (axis: number) =>
      ((axis * 4 + index(prev.kind) * 2 + index(k)) * BUCKETS + bucket(step.x)) * BUCKETS + bucket(step.y);
    const dx = m.coord[ctx(0)]!.read(d);
    const dy = m.coord[ctx(1)]!.read(d);
    out.push({x: prev.x + half(step.x) + dx, y: prev.y + half(step.y) + dy, kind: k});
  }
  return out;
}

function contours(d: Decoder, m: Models, grid: Grid): Stored[][] {
  const n = m.contours.read(d);
  const out: Stored[][] = [];
  let origin = {x: 0, y: 0};
  for (let i = 0; i < n; i++) {
    const len = m.points[level(grid)].read(d) + 1;
    const at = {x: origin.x + m.start[0].read(d), y: origin.y + m.start[1].read(d)};
    out.push(points(d, m, len, {...at, kind: kind(d, m, 4)}));
    origin = at;
  }
  return out;
}

type Token = Readonly<{ advance: number; grid: Grid; contours: readonly (readonly Stored[])[] }>;
/** Ink bounds in font units, y up, over the outline's points and controls. */
export type Bounds = Readonly<{ left: number; right: number; top: number; bottom: number }>;
/** A text row's tokens: each one's advance in font units, its SVG path, y up, and its bounds. */
export type Traced = Readonly<{ em: number; rows: readonly (readonly Readonly<{ advance: number; path: string; bounds: Bounds }>[])[] }>;

export class Glyphs {
  private constructor(private readonly start: Models, private readonly library: readonly Entry[], private readonly step: number) {}

  /** Reads the shared stream: the priors, then the shape library. */
  static open(shared: Uint8Array): Glyphs {
    const d = new Decoder(shared);
    const start = new Models();
    const set = new Prob();
    const value = probs(256);
    for (const p of start.all()) {
      if (!d.bit(set)) continue;
      let node = 1;
      for (let j = 0; j < 8; j++) node = (node << 1) | Number(d.bit(value[node]!));
      const q = Prob.prior(node - 256);
      p.fast = q.fast;
      p.slow = q.slow;
    }
    // The library has its own models, starting from the defaults.
    const m = new Models();
    const step = 1 + m.count.read(d);
    const n = m.count.read(d);
    const library = Array.from({length: n}, (): Entry => {
      m.start[0].read(d);
      const anchorY = step * m.start[1].read(d);
      return {anchorY, contours: contours(d, m, "coarse")};
    });
    return new Glyphs(start, library, step);
  }

  /** Decodes page `number`'s stream alone. */
  page(number: number, bytes: Uint8Array): Traced {
    const d = new Decoder(bytes);
    const m = this.start.clone();
    const em = m.count.read(d);
    const counts = Array.from({length: m.rows.read(d)}, () => m.tokens.read(d));
    const rows = counts.map(n => Array.from({length: n}, () => this.token(d, m)));
    const scale = pageScale(number, rows, em);
    return {em, rows: rows.map(row => row.map(t => ({advance: t.advance, path: svgPath(t, scale), bounds: bounds(t, scale)})))};
  }

  private token(d: Decoder, m: Models): Token {
    const advance = m.advance.read(d);
    const grid: Grid = d.bit(m.coarse) ? "coarse" : d.bit(m.fine) ? "fine" : "units";
    const own = contours(d, m, grid);
    return {advance, grid, contours: grid === "coarse" ? [...own, ...this.uses(d, m)] : own};
  }

  /** Library shapes the token places, right to left, moved to their places. */
  private uses(d: Decoder, m: Models): Stored[][] {
    const s = this.step;
    const n = m.uses.read(d);
    const placed: Stored[][] = [];
    let last: number | undefined;
    for (let i = 0; i < n; i++) {
      const id = m.id.read(d);
      const x = last === undefined ? s * m.first.read(d) : last - s * m.place[0].read(d);
      const entry = this.library[id];
      if (!entry) throw new Error("Glyph archive uses an unknown shape");
      const y = entry.anchorY + s * m.place[1].read(d);
      for (const c of entry.contours) placed.push(c.map(p => ({x: p.x + x, y: p.y + y, kind: p.kind})));
      last = x;
    }
    return placed;
  }
}

/** Display pixels per font unit on the 1,200 px row the grid steps are measured in. */
function pageScale(number: number, rows: readonly (readonly Token[])[], em: number) {
  // Sum in f32 like the encoder, so the grid lands where it measured.
  const widest = rows.reduce((max, row) => Math.max(max, row.reduce((w, t) => Math.fround(w + t.advance), 0)), 0);
  const step = number <= 2 ? 178 : 124;
  return Math.min(Math.fround(1120 / widest), Math.fround(Math.fround(step * Math.fround(0.76)) / em));
}

/** Font units per stored step for the token's grid. */
function unit(t: Token, scale: number) {
  return t.grid === "coarse" ? Math.fround(0.25 / scale) : t.grid === "fine" ? Math.fround(0.0625 / scale) : 1;
}

function bounds(t: Token, scale: number): Bounds {
  const u = unit(t, scale);
  const points = t.contours.flat();
  const xs = points.map(p => Math.round(p.x * u));
  const ys = points.map(p => Math.round(p.y * u));
  return {left: Math.min(...xs), right: Math.max(...xs), top: Math.max(...ys), bottom: Math.min(...ys)};
}

function svgPath(t: Token, scale: number): string {
  const u = unit(t, scale);
  // Whole font units are a few hundredths of a display pixel.
  const n = (v: number) => Math.round(v * u).toString();
  const pt = (p: Readonly<{ x: number; y: number }>) => `${n(p.x)} ${n(p.y)}`;
  const mid = (a: Stored, b: Stored) => ({x: (a.x + b.x) / 2, y: (a.y + b.y) / 2});
  return t.contours.map(c => {
    const first = c.findIndex(p => p.kind === "on");
    if (first < 0) {
      // All controls: the curve passes each pair's midpoint.
      return `M${pt(mid(c[c.length - 1]!, c[0]!))}` + c.map((p, i) => `Q${pt(p)} ${pt(mid(p, c[(i + 1) % c.length]!))}`).join("") + "Z";
    }
    const order = c.map((_, k) => c[(first + 1 + k) % c.length]!);
    let d = `M${pt(c[first]!)}`;
    let ctrl: Stored[] = [];
    for (const p of order) {
      if (p.kind === "quad") { ctrl.push(p); continue; }
      if (ctrl.length === 0) d += `L${pt(p)}`;
      else d += ctrl.map((q, i) => `Q${pt(q)} ${pt(ctrl[i + 1] ? mid(q, ctrl[i + 1]!) : p)}`).join("");
      ctrl = [];
    }
    return d + "Z";
  }).join("");
}
