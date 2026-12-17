import init, { start, loaded, deliver } from "../build/web/app.js";
import { createTilawa, prepareMicrophone, type Tilawa } from "@tilawa/core/web";
import { MicrophoneError, memoryStorage, type MemorizationPassage } from "@tilawa/core";
import { offlineControls } from "./offline";

const assets = new Map<string, Uint8Array>();
const bundled = location.protocol === "hifz:";
const pagePaths = (page: number) => [`pages/${page}.json`, `pages/${page}.woff2`];

async function load(paths: readonly string[]) {
  await Promise.all(paths.map(async path => {
    const url = `book/${path}`;
    const worker = navigator.serviceWorker;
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
        engine = await createTilawa({
          tier: "lite", models: "v3", telemetry: false, threads: 1, signal,
          // The service worker already persists both models. Avoid a second disk copy.
          storage: bundled || navigator.serviceWorker?.controller ? memoryStorage() : undefined,
          assetBase: new URL("./", location.href).href,
          wasmPaths: new URL("./ort/", location.href).href,
        });
        send("starting");
      }
      if (signal.aborted) return;
      const session = engine.startMemorization(passage, {
        confirm: {after: "next-word"}, pronunciation: true,
      });
      try {
        session.subscribe(event => deliver(JSON.stringify(event)));
        const mic = await engine.listen(session, {prepared});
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

async function boot() {
  const openOffline = bundled ? () => window.alert("Reinstall Hifz to restore this page. · أعد تثبيت حفظ لاستعادة الصفحة.") : offlineControls();
  const saved = lastPage();
  Object.assign(globalThis, { hifz: {
    ...recitation(),
    bundled: () => bundled,
    open_offline: openOffline,
    asset: (path: string) => assets.get(path),
    ready: (page: number) => pagePaths(page).every(path => assets.has(path)),
    fetch_page(page: number) {
      load(pagePaths(page)).then(() => loaded(true), () => {
        loaded(false);
        openOffline(`Connect to open page ${page}. · اتصل بالإنترنت لفتح الصفحة ${page}.`);
      });
    },
    bookmark(page: number, surah: number, ayah: number) {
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
    init({module_or_path: "./app_bg.wasm"}),
    load(["chapters.json", "sections.json", "titles.ttf", "basmala.ttf"]),
  ]);
  start(position[0], position[1], position[2]);
  document.querySelector("main")?.remove();
}

boot().catch((error: unknown) => {
  console.error(error);
  const status = document.querySelector("main span");
  if (status) status.textContent = "Couldn’t open Hifz. Please reload. · تعذّر فتح حفظ. أعد المحاولة.";
});
