import init, { start, loaded, deliver, version } from "../build/web/app.js";
import { createTilawa, prepareMicrophone, type Tilawa } from "@tilawa/core/web";
import { MicrophoneError, memoryStorage, type MemorizationPassage, type LoadProgress } from "@tilawa/core";
import { offlineControls, worker } from "./offline";
import { transfer } from "./progress";
import { key, type Asset } from "./cache";
import { language, local } from "./language";

declare const READER: Asset;
type Report = (message: string, fraction?: number, detail?: string) => void;

async function reader(report: Report, cache: RequestCache) {
  const stage = local("Loading the reader…", "جارٍ تحميل القارئ…");
  report(stage);
  const started = performance.now();
  const response = await fetch(key(READER), {cache});
  if (!response.ok) throw new Error(`Reader download failed (${response.status})`);
  if (!response.body || typeof TransformStream === "undefined") {
    await init({module_or_path: response});
    return;
  }
  let loaded = 0;
  let updated = 0;
  // Stream straight into wasm-bindgen so compilation overlaps the download.
  const body = response.body.pipeThrough(new TransformStream<Uint8Array, Uint8Array>({
    transform(chunk, controller) {
      controller.enqueue(chunk);
      loaded += chunk.byteLength;
      const now = performance.now();
      if (now - updated >= 100 || loaded === READER.bytes) {
        updated = now;
        report(stage, loaded / READER.bytes, transfer(loaded, READER.bytes, now - started));
      }
    },
    flush() { report(local("Preparing the reader…", "جارٍ تجهيز القارئ…")); },
  }));
  await init({module_or_path: new Response(body, {headers: {"Content-Type": "application/wasm"}})});
}

const assets = new Map<string, Uint8Array>();
const pagePaths = (page: number) => [`pages/${page}.json`, `pages/${page}.woff2`];

async function load(paths: readonly string[]) {
  await Promise.all(paths.map(async path => {
    const url = `book/${path}`;
    // The first bookmark can arrive before the new worker controls this tab.
    // Once it does, let it cache that page just like any later navigation.
    if (worker && !worker.controller && path.startsWith("pages/") && !path.startsWith("pages/1.")) {
      worker.addEventListener("controllerchange", () => {
        void fetch(url).catch(() => console.warn("Page could not be saved offline", path));
      }, {once: true});
    }
    const response = await fetch(url);
    if (!response.ok) throw new Error(`Cannot load ${path}`);
    assets.set(path, new Uint8Array(await response.arrayBuffer()));
  }));
}

function lastPage(): readonly [number, number, number] {
  try {
    const [page, surah, ayah] = (localStorage.getItem("hifz.bookmark") ?? "").split(":").map(Number);
    if (page && surah && ayah && [page, surah, ayah].every(Number.isInteger)
      && page >= 1 && page <= 604 && surah >= 1 && surah <= 114 && ayah >= 1 && ayah <= 286) {
      return [page, surah, ayah];
    }
  } catch { /* Private browsing can disable storage. */ }
  return [1, 1, 1];
}

async function prepareEngine(signal: AbortSignal) {
  const output = document.createElement("output");
  output.id = "models";
  output.textContent = local("Loading recitation files…", "جارٍ تحميل ملفات التلاوة…");
  document.body.append(output);
  const remove = () => output.remove();
  signal.addEventListener("abort", remove, {once: true});
  const started = performance.now();
  // The SDK fetches these in parallel, then prepares the audio engine.
  const files = new Map<string, LoadProgress>();
  let updated = 0;
  function onProgress(event: LoadProgress) {
    if (event.stage === "warmup") {
      output.textContent = event.fraction === 1
        ? local("Preparing word checks…", "جارٍ تجهيز مراجعة الكلمات…")
        : local("Starting recitation engine…", "جارٍ تشغيل محرّك التلاوة…");
      return;
    }
    files.set(event.stage, event);
    const now = performance.now();
    if (now - updated < 200 && event.fraction < 1) return;
    updated = now;
    output.textContent = Array.from(files.values(), file => {
      const label = file.stage === "model" ? local("Model", "النموذج") : local("Reference", "المرجع");
      return label + "\n" + transfer(file.loaded, file.total, file.fromCache ? 0 : now - started);
    }).join("\n");
  }
  try {
    return await createTilawa({
      tier: "full", models: "v3", telemetry: false, threads: 1, signal, onProgress,
      // The service worker already persists both models. Avoid a second disk copy.
      storage: !worker || worker.controller ? memoryStorage() : undefined,
      assetBase: new URL("./", location.href).href,
      wasmPaths: new URL("./ort/", location.href).href,
    });
  } finally {
    signal.removeEventListener("abort", remove);
    remove();
  }
}

function recitation() {
  let engine: Tilawa | undefined;
  let active: AbortController | undefined;
  const send = (type: "loading" | "starting" | "listening" | "finished" | "denied" | "failed") => deliver(JSON.stringify({type}));

  async function listen(passage: MemorizationPassage, signal: AbortSignal) {
    // Safari needs both the stream request and AudioContext inside the tap.
    const prepared = prepareMicrophone();
    const release = () => prepared.release();
    signal.addEventListener("abort", release, { once: true });
    try {
      await prepared.stream;
      if (signal.aborted) return;
      if (!engine) {
        send("loading");
        engine = await prepareEngine(signal);
        send("starting");
      }
      if (signal.aborted) return;
      const session = engine.startMemorization(passage, {
        confirm: {after: "next-word"}, pronunciation: true,
      });
      try {
        session.subscribe(event => deliver(JSON.stringify(event)));
        // Average five 20 ms power readings before updating the meter.
        let energy = 0;
        let count = 0;
        const mic = await engine.listen(session, {prepared, onLevel(db) {
          energy += 10 ** (db / 10);
          if (++count === 5) {
            deliver(JSON.stringify({type: "level", rms: Math.sqrt(energy / count)}));
            energy = 0;
            count = 0;
          }
        }});
        if (!signal.aborted) {
          send("listening");
          await new Promise<void>(resolve => signal.addEventListener("abort", () => resolve(), {once: true}));
        }
        await mic.stop();
      } finally { session.dispose(); }
    } finally { release(); }
  }

  const stop = () => active?.abort();
  document.addEventListener("visibilitychange", () => { if (document.hidden) stop(); });
  window.addEventListener("pagehide", stop);
  return {
    begin(surah: number, fromAyah: number, toAyah: number) {
      const controller = new AbortController();
      active = controller;
      listen({surah, fromAyah, toAyah}, controller.signal)
        .then(() => send("finished"), (error: unknown) => {
          if (controller.signal.aborted) return send("finished");
          console.error(error);
          const denied = (error instanceof MicrophoneError && error.reason === "denied")
            || (error instanceof DOMException && error.name === "NotAllowedError");
          send(denied ? "denied" : "failed");
        }).finally(() => { if (active === controller) active = undefined; });
    },
    stop,
  };
}

export async function boot(report: Report) {
  const openOffline = offlineControls();
  const saved = lastPage();
  const pending = new Map<number, Promise<void>>();
  const ready = (page: number) => pagePaths(page).every(path => assets.has(path));
  function fetchPage(page: number) {
    const request = pending.get(page) ?? load(pagePaths(page)).finally(() => pending.delete(page));
    pending.set(page, request);
    return request;
  }
  // A swipe needs the adjacent page's font and lines before the finger lifts.
  function neighbors(page: number) {
    for (const n of [page - 1, page + 1]) {
      if (n >= 1 && n <= 604 && !ready(n)) void fetchPage(n).catch(() => {});
    }
  }
  Object.assign(globalThis, { hifz: {
    ...recitation(),
    language,
    open_settings: openOffline,
    asset: (path: string) => assets.get(path),
    ready,
    fetch_page(page: number) {
      fetchPage(page).then(() => loaded(true), () => {
        loaded(false);
        openOffline([`Connect to open page ${page}.`, `اتصل بالإنترنت لفتح الصفحة ${page}.`]);
      });
    },
    bookmark(page: number, surah: number, ayah: number) {
      neighbors(page);
      try { localStorage.setItem("hifz.bookmark", [page, surah, ayah].join(":")); }
      catch { /* Browsing still works without a persistent bookmark. */ }
    },
  }});
  const [position] = await Promise.all([
    load(pagePaths(saved[0])).then(() => saved, async () => {
      // A browser may evict a previously read page while retaining its bookmark.
      await load(pagePaths(1));
      return [1, 1, 1] as const;
    }),
    reader(report, "default").catch(() => reader(report, "reload"))
      .then(() => report(local("Opening the Mushaf…", "جارٍ فتح المصحف…"))),
    load(["chapters.json", "sections.json", "titles.ttf", "basmala.ttf"]),
  ]);
  report(local("Opening the library…", "جارٍ فتح الفهرس…"));
  const build = document.querySelector("#version bdi");
  if (build) build.textContent = version();
  window.addEventListener("runepresent", () => neighbors(position[0]), {once: true});
  start(position[0], position[1], position[2]);
}
