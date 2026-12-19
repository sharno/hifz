import "../build/web/elm.js";
import type { Tilawa, LoadProgress, MemorizationPassage } from "@tilawa/core";
import { offlineControls, worker } from "./offline";
import { installer, offer, route, type Installer, type Offer } from "./install";
import { offline } from "./cache";
import { language, local } from "./language";
import { pronunciation, savedChecks } from "./checks";
import { savedPageStyle } from "./page-style";
import { titles } from "./titles";
import { Glyphs } from "./glyphs";

type Report = (message: string, fraction?: number, detail?: string) => void;

// ---- Elm ----------------------------------------------------------------

type Location = Readonly<{ surah: number; ayah: number; word: number }>;
type Ink = Readonly<{ left: number; right: number; top: number; bottom: number }>;
/** `path` is in font units, y up; `advance` and a marker's `ink` are per 1px of font size. */
type Run = Readonly<{ path: string; advance: number; at?: Location; text?: string; ink?: Ink }>;
type Line = Readonly<{ heading: number; title: string; ink: Ink }> | Readonly<{ basmala: string; ink: Ink }> | Readonly<{ runs: readonly Run[] }>;
type MeasuredPage = Readonly<{ number: number; em: number; lines: readonly Line[] }>;
type Files = Readonly<{ state: "loading"; fraction: number }> | Readonly<{ state: "ready" }> | Readonly<{ state: "idle" }>;

type Outgoing<T> = Readonly<{ subscribe(callback: (value: T) => void): void }>;
type Incoming<T> = Readonly<{ send(value: T): void }>;
type Ports = Readonly<{
  wantPage: Outgoing<number>;
  bookmark: Outgoing<{ page: number; surah: number; ayah: number }>;
  begin: Outgoing<{ surah: number; first: number; last: number }>;
  stop: Outgoing<null>;
  openSettings: Outgoing<null>;
  pageLoaded: Incoming<MeasuredPage>;
  pageFailed: Incoming<number>;
  recitation: Incoming<{ now: number; event: unknown }>;
  languageChanged: Incoming<string>;
  pageStyleChanged: Incoming<string>;
  updateReady: Incoming<boolean>;
  files: Incoming<Files>;
  find: Incoming<null>;
  install: Outgoing<null>;
  dismissInstall: Outgoing<null>;
  installOffer: Incoming<Offer>;
}>;

declare global {
  // The compiled Elm bundle assigns this global.
  var Elm: { Main: { init(options: { node: HTMLElement; flags: unknown }): { ports: Ports } } };
}

// ---- Pages --------------------------------------------------------------

type RawLocation = Location;
type RawToken = { Word: { glyphs: string; at: RawLocation; text: string } } | { Marker: string };
type RawLine = { Text: RawToken[] } | { Heading: number } | { Basmala: string };

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function parseLocation(value: unknown): Location {
  if (isRecord(value) && typeof value.surah === "number" && typeof value.ayah === "number" && typeof value.word === "number") {
    return {surah: value.surah, ayah: value.ayah, word: value.word};
  }
  throw new Error("Bad word location");
}

// Decode the page file once, here. The rest of the host and Elm use the parsed shape.
function parseLines(value: unknown): RawLine[] {
  if (!Array.isArray(value)) throw new Error("Bad page");
  return value.map((line): RawLine => {
    if (!isRecord(line)) throw new Error("Bad line");
    if (typeof line.Heading === "number") return {Heading: line.Heading};
    if (typeof line.Basmala === "string") return {Basmala: line.Basmala};
    if (!Array.isArray(line.Text)) throw new Error("Bad line");
    return {Text: line.Text.map((token): RawToken => {
      if (isRecord(token) && typeof token.Marker === "string") return {Marker: token.Marker};
      if (isRecord(token) && isRecord(token.Word) && typeof token.Word.glyphs === "string" && typeof token.Word.text === "string") {
        return {Word: {glyphs: token.Word.glyphs, text: token.Word.text, at: parseLocation(token.Word.at)}};
      }
      throw new Error("Bad token");
    })};
  });
}

// Measure title ligatures as Latin text, as the page draws them.
const canvas = document.createElement("canvas");
canvas.lang = "en";
const context = canvas.getContext("2d");
if (context) context.fontKerning = "none";

function measure(family: string, text: string): { advance: number; ink: Ink } {
  if (!context) throw new Error("Canvas text is unavailable");
  // Measure at 100px for precision, then report per 1px of font size.
  context.font = `100px "${family}"`;
  const m = context.measureText(text);
  return {
    advance: m.width / 100,
    ink: {left: -m.actualBoundingBoxLeft / 100, right: m.actualBoundingBoxRight / 100,
      top: m.actualBoundingBoxAscent / 100, bottom: -m.actualBoundingBoxDescent / 100},
  };
}

// Each glyph string is stored in reading order. The page draws it left to right.
const drawOrder = (glyphs: string) => Array.from(glyphs).reverse().join("");

async function addFont(family: string, data: ArrayBuffer) {
  const face = new FontFace(family, data);
  await face.load();
  document.fonts.add(face);
}

async function fetchBook(path: string) {
  const url = `book/${path}`;
  // The first bookmark can arrive before the new worker controls this tab.
  // Once it does, let it cache that page just like any later navigation.
  const firstPage = path.startsWith("pages/1.") || path === "glyphs/1.bin" || path === "glyphs/shared.bin";
  if (worker && !worker.controller && (path.startsWith("pages/") || path.startsWith("glyphs/")) && !firstPage) {
    worker.addEventListener("controllerchange", () => {
      void fetch(url).catch(() => console.warn("Page could not be saved offline", path));
    }, {once: true});
  }
  const response = await fetch(url);
  if (!response.ok) throw new Error(`Cannot load ${path}`);
  return response;
}

// Headings and the basmala use two fonts shared by every page.
let bookFonts: Promise<unknown> | undefined;
const sharedFonts = () => bookFonts ??= Promise.all([
  fetchBook("titles.ttf").then(r => r.arrayBuffer()).then(data => addFont("hifz-titles", data)),
  fetchBook("basmala.ttf").then(r => r.arrayBuffer()).then(data => addFont("hifz-basmala", data)),
]).catch((error: unknown) => { bookFonts = undefined; throw error; });

// Every page's outlines refer to the archive's shared shapes, read once.
let sharedGlyphs: Promise<Glyphs> | undefined;
const glyphs = () => sharedGlyphs ??= fetchBook("glyphs/shared.bin")
  .then(r => r.arrayBuffer())
  .then(data => Glyphs.open(new Uint8Array(data)))
  .catch((error: unknown) => { sharedGlyphs = undefined; throw error; });

async function loadPage(number: number): Promise<MeasuredPage> {
  const [lines, data, shared] = await Promise.all([
    fetchBook(`pages/${number}.json`).then(r => r.json()).then(parseLines),
    fetchBook(`glyphs/${number}.bin`).then(r => r.arrayBuffer()),
    glyphs(),
    sharedFonts(),
  ]);
  const traced = shared.page(number, new Uint8Array(data));
  const rows = traced.rows[Symbol.iterator]();
  const runs = (tokens: readonly RawToken[]): Run[] => {
    const row = rows.next();
    if (row.done || row.value.length !== tokens.length) throw new Error(`Glyphs do not match page ${number}`);
    return tokens.map((token, i): Run => {
      const {path, advance, bounds} = row.value[i]!;
      const run = {path, advance: advance / traced.em};
      const em = traced.em;
      return "Marker" in token
        ? {...run, ink: {left: bounds.left / em, right: bounds.right / em, top: bounds.top / em, bottom: bounds.bottom / em}}
        : {...run, at: token.Word.at, text: token.Word.text};
    });
  };
  return {number, em: traced.em, lines: lines.map((line): Line => {
    if ("Heading" in line) {
      const title = titles[line.Heading - 1];
      if (!title) throw new Error(`Unknown surah ${line.Heading}`);
      return {heading: line.Heading, title, ink: measure("hifz-titles", title).ink};
    }
    if ("Basmala" in line) {
      const draw = drawOrder(line.Basmala);
      return {basmala: draw, ink: measure("hifz-basmala", draw).ink};
    }
    return {runs: runs(line.Text)};
  })};
}

const pages = new Map<number, Promise<MeasuredPage>>();
function page(number: number) {
  const pending = pages.get(number) ?? loadPage(number);
  pages.set(number, pending);
  pending.catch(() => pages.delete(number));
  return pending;
}

function lastPage(): readonly [number, number, number] {
  try {
    const [n, surah, ayah] = (localStorage.getItem("hifz.bookmark") ?? "").split(":").map(Number);
    if (n && surah && ayah && [n, surah, ayah].every(Number.isInteger)
      && n >= 1 && n <= 604 && surah >= 1 && surah <= 114 && ayah >= 1 && ayah <= 286) {
      return [n, surah, ayah];
    }
  } catch { /* Private browsing can disable storage. */ }
  return [1, 1, 1];
}

// ---- Recitation ---------------------------------------------------------

const assetBytes = (prefix: string) => offline.filter(file => file.path.startsWith(prefix)).reduce((sum, file) => sum + file.bytes, 0);
const ortFile = "ort/ort-wasm-simd-threaded.jsep.wasm";

/** The recitation engine, loaded once in the background and shared by every take. */
function recitationFiles(files: Incoming<Files>) {
  let engine: Promise<Tilawa> | undefined;
  let ready: Tilawa | undefined;

  async function load(): Promise<Tilawa> {
    // Recitation needs the runtime, both models and the reference. Track them as one download.
    const total = assetBytes("ort/") + assetBytes("models/") + assetBytes("reference/");
    let runtime = 0;
    const stages = new Map<string, number>();
    let shown = -1;
    const report = () => {
      const loaded = runtime + Array.from(stages.values()).reduce((a, b) => a + b, 0);
      // Hold the bar short of full until the engine has started.
      const fraction = Math.min(0.99, loaded / Math.max(total, 1));
      if (Math.floor(fraction * 100) === shown) return;
      shown = Math.floor(fraction * 100);
      files.send({state: "loading", fraction});
    };
    report();
    const ort = await fetch(ortFile);
    if (!ort.ok || !ort.body) throw new Error("Recitation runtime download failed");
    const reader = ort.body.getReader();
    for (let chunk = await reader.read(); !chunk.done; chunk = await reader.read()) {
      runtime += chunk.value.byteLength;
      report();
    }
    const [{ createTilawa }, { memoryStorage }] = await Promise.all([import("@tilawa/core/web"), import("@tilawa/core")]);
    const tilawa = await createTilawa({
      tier: "full", models: "v3", telemetry: false, threads: 1,
      onProgress(event: LoadProgress) {
        if (event.stage === "warmup") return;
        stages.set(event.stage, event.loaded);
        report();
      },
      // The service worker already persists the models. Avoid a second disk copy.
      storage: !worker || worker.controller ? memoryStorage() : undefined,
      assetBase: new URL("./", location.href).href,
      wasmPaths: new URL("./ort/", location.href).href,
    });
    ready = tilawa;
    files.send({state: "ready"});
    return tilawa;
  }

  return {
    get ready() { return ready; },
    prepare(): Promise<Tilawa> {
      engine ??= load().catch((error: unknown) => {
        engine = undefined;
        files.send({state: "idle"});
        throw error;
      });
      return engine;
    },
  };
}

function untilAborted<T>(work: Promise<T>, signal: AbortSignal): Promise<T | undefined> {
  return Promise.race([work, new Promise<undefined>(resolve => {
    if (signal.aborted) resolve(undefined);
    signal.addEventListener("abort", () => resolve(undefined), {once: true});
  })]);
}

/** Keeps the screen on through a take, and for five minutes after it or the last touch. */
function stayAwake() {
  type Awake = {state: "asleep"} | {state: "listening"} | {state: "idle", timer: number};
  let awake: Awake = {state: "asleep"};
  let lock: Promise<WakeLockSentinel | undefined> | undefined;
  const acquire = () => {
    if (lock) return;
    const pending: Promise<WakeLockSentinel | undefined> | undefined = navigator.wakeLock?.request("screen").then(sentinel => {
      sentinel.addEventListener("release", () => { if (lock === pending) lock = undefined; }, {once: true});
      return sentinel;
    }, () => { if (lock === pending) lock = undefined; return undefined; });
    lock = pending;
  };
  const release = () => {
    const held = lock;
    lock = undefined;
    void held?.then(sentinel => sentinel?.release());
  };
  const settle = (next: Awake) => {
    if (awake.state === "idle") clearTimeout(awake.timer);
    awake = next;
    if (next.state === "asleep") release();
    else acquire();
  };
  const idle = () => settle({state: "idle", timer: window.setTimeout(() => settle({state: "asleep"}), 5 * 60_000)});
  const touched = () => { if (awake.state !== "listening") idle(); };
  for (const type of ["pointerdown", "keydown"]) document.addEventListener(type, touched, {passive: true});
  // The browser drops the lock while the page is hidden.
  document.addEventListener("visibilitychange", () => { if (!document.hidden && awake.state !== "asleep") acquire(); });
  idle();
  return {listening: () => settle({state: "listening"}), finished: idle};
}

function recitation(ports: Ports, engine: ReturnType<typeof recitationFiles>) {
  const screen = stayAwake();
  let active: AbortController | undefined;
  const send = (event: unknown) => ports.recitation.send({now: performance.now(), event});
  const lifecycle = (type: "loading" | "starting" | "listening" | "finished" | "denied" | "failed") => send({type});

  async function listen(passage: MemorizationPassage, signal: AbortSignal) {
    const { prepareMicrophone } = await import("@tilawa/core/web");
    // Safari needs both the stream request and AudioContext inside the tap.
    const prepared = prepareMicrophone();
    const release = () => prepared.release();
    signal.addEventListener("abort", release, {once: true});
    try {
      await prepared.stream;
      if (signal.aborted) return;
      let tilawa = engine.ready;
      if (!tilawa) {
        lifecycle("loading");
        tilawa = await untilAborted(engine.prepare(), signal);
        if (!tilawa) return;
        lifecycle("starting");
      }
      if (signal.aborted) return;
      const session = tilawa.startMemorization(passage, {confirm: {after: "next-word"}, pronunciation: pronunciation(savedChecks())});
      try {
        session.subscribe(event => send(event));
        // Average five 20 ms power readings before updating the meter.
        let energy = 0;
        let count = 0;
        const mic = await tilawa.listen(session, {prepared, onLevel(db) {
          energy += 10 ** (db / 10);
          if (++count === 5) {
            send({type: "level", rms: Math.sqrt(energy / count)});
            energy = 0;
            count = 0;
          }
        }});
        if (!signal.aborted) {
          lifecycle("listening");
          await new Promise<void>(resolve => signal.addEventListener("abort", () => resolve(), {once: true}));
        }
        await mic.stop();
      } finally { session.dispose(); }
    } finally { release(); }
  }

  const stop = () => active?.abort();
  document.addEventListener("visibilitychange", () => { if (document.hidden) stop(); });
  window.addEventListener("pagehide", stop);
  ports.stop.subscribe(stop);
  ports.begin.subscribe(({surah, first, last}) => {
    const controller = new AbortController();
    active = controller;
    screen.listening();
    listen({surah, fromAyah: first, toAyah: last}, controller.signal)
      .then(() => lifecycle("finished"), async (error: unknown) => {
        if (controller.signal.aborted) return lifecycle("finished");
        console.error(error);
        const { MicrophoneError } = await import("@tilawa/core");
        const denied = (error instanceof MicrophoneError && error.reason === "denied")
          || (error instanceof DOMException && error.name === "NotAllowedError");
        lifecycle(denied ? "denied" : "failed");
      }).finally(() => {
        if (active !== controller) return;
        active = undefined;
        screen.finished();
      });
  });
}

function stored(key: string) {
  try { return localStorage.getItem(key); }
  catch { return null; } // Private browsing can disable storage.
}

function store(key: string, value: string) {
  try { localStorage.setItem(key, value); }
  catch { /* The offer just comes back next visit. */ }
}

/** Counts this visit, and offers installing once the reader has settled. */
function installOffers(ports: Ports, install: Installer) {
  const previous = Number.parseInt(stored("hifz.visits") ?? "0", 10);
  const visits = (Number.isInteger(previous) ? previous : 0) + 1;
  store("hifz.visits", String(visits));
  let dismissed = stored("hifz.install") === "dismissed";
  const send = () => ports.installOffer.send(offer({route: route(install.available), dismissed, visits}));
  const settled = new Promise(resolve => setTimeout(resolve, 3000));
  install.onChange(() => void settled.then(send));
  void settled.then(send);
  ports.install.subscribe(() => {
    // Whatever the reader answers the browser, don't ask again this visit.
    dismissed = true;
    void install.install();
  });
  ports.dismissInstall.subscribe(() => {
    dismissed = true;
    store("hifz.install", "dismissed");
  });
}

/** Large background downloads wait for the reader, and respect Save-Data. */
function savingData() {
  const connection: unknown = Reflect.get(navigator, "connection");
  return isRecord(connection) && connection.saveData === true;
}

// ---- Boot ---------------------------------------------------------------

export async function boot(report: Report) {
  const [saved, surah, ayah] = lastPage();
  report(local("Opening the Mushaf…", "جارٍ فتح المصحف…"));
  const [first, chapters, sections, ornaments] = await Promise.all([
    // A browser may evict a previously read page while keeping its bookmark.
    page(saved).catch(() => page(1)),
    fetchBook("chapters.json").then(r => r.json()),
    fetchBook("sections.json").then(r => r.json()),
    fetchBook("ornaments.json").then(r => r.json()),
  ]);
  const node = document.getElementById("app");
  if (!node) throw new Error("Missing app root");
  const verse = first.number === saved ? {surah, ayah} : {surah: 1, ayah: 1};
  const app = globalThis.Elm.Main.init({node, flags: {
    language: language(), page: first, verse, chapters, sections, ornaments,
    pageStyle: savedPageStyle(),
    viewport: {width: innerWidth, height: innerHeight},
  }});
  const ports = app.ports;
  const engine = recitationFiles(ports.files);
  recitation(ports, engine);
  const install = installer(window.hifzInstall);
  const openSettings = offlineControls({
    updateReady: ready => ports.updateReady.send(ready),
    languageChanged: code => ports.languageChanged.send(code),
    pageStyleChanged: code => ports.pageStyleChanged.send(code),
  }, install);
  installOffers(ports, install);
  ports.openSettings.subscribe(() => openSettings());

  const send = (number: number) => page(number).then(measured => ports.pageLoaded.send(measured));
  ports.wantPage.subscribe(number => {
    send(number).catch(() => {
      ports.pageFailed.send(number);
      openSettings([`Connect to open page ${number}.`, `اتصل بالإنترنت لفتح الصفحة ${number}.`]);
    });
  });
  // A swipe needs the adjacent pages measured before the finger lifts.
  const neighbors = (number: number) => {
    for (const n of [number - 1, number + 1]) if (n >= 1 && n <= 604) void send(n).catch(() => {});
  };
  ports.bookmark.subscribe(({page: number, surah, ayah}) => {
    neighbors(number);
    try { localStorage.setItem("hifz.bookmark", [number, surah, ayah].join(":")); }
    catch { /* Browsing still works without a persistent bookmark. */ }
  });
  document.addEventListener("keydown", event => {
    if ((event.metaKey || event.ctrlKey) && event.key === "f") {
      event.preventDefault();
      ports.find.send(null);
    }
  });
  const build = document.querySelector("#version bdi");
  if (build) build.textContent = COMMIT;

  // Show the page first. Then fetch what a swipe needs, then the recitation files.
  requestAnimationFrame(() => {
    window.dispatchEvent(new Event("hifzpresent"));
    neighbors(first.number);
    if (!savingData()) setTimeout(() => void engine.prepare().catch(() => {}), 1500);
  });
}

declare const COMMIT: string;
