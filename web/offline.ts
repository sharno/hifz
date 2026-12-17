import { cacheName, key, offline, type Asset } from "./cache";

declare global {
  interface WindowEventMap {
    beforeinstallprompt: Event & { prompt(): Promise<unknown> };
  }
}

function element<T extends HTMLElement>(id: string, type: {new(): T}): T {
  const value = document.getElementById(id);
  if (!(value instanceof type)) throw new Error(`Missing ${id}`);
  return value;
}

const bytes = (files: readonly Asset[]) => files.reduce((sum, file) => sum + file.bytes, 0);
const total = bytes(offline);

async function missing() {
  const cache = await caches.open(cacheName);
  const saved = new Set((await cache.keys()).map(request => request.url));
  return offline.filter(file => !saved.has(key(file)));
}

function installControls() {
  const install = element("install", HTMLButtonElement);
  const help = element("install-help", HTMLElement);
  help.hidden = matchMedia("(display-mode: standalone)").matches;
  window.addEventListener("beforeinstallprompt", event => {
    event.preventDefault();
    help.hidden = true;
    install.hidden = false;
    install.onclick = async () => {
      install.hidden = true;
      await event.prompt();
    };
  });
  window.addEventListener("appinstalled", () => { install.hidden = true; });
}

export function offlineControls() {
  const dialog = element("offline", HTMLDialogElement);
  const note = element("note", HTMLElement);
  const reason = element("reason", HTMLElement);
  const save = element("save", HTMLButtonElement);
  const progress = element("progress", HTMLProgressElement);
  progress.max = total;
  element("close", HTMLButtonElement).onclick = () => dialog.close();
  installControls();

  type State =
    | {kind: "checking"}
    | {kind: "unavailable"}
    | {kind: "idle"; remaining: number; message: string}
    | {kind: "saving"; task: AbortController};
  let state: State = {kind: "checking"};

  function display(next: State) {
    state = next;
    save.hidden = true;
    progress.hidden = true;
    switch (next.kind) {
      case "checking":
        note.textContent = "Preparing offline access… · جارٍ التجهيز…";
        break;
      case "unavailable":
        note.textContent = "Check your storage settings and reload.\nتحقّق من إعدادات التخزين وأعد المحاولة.";
        break;
      case "idle":
        if (!next.remaining) {
          note.textContent = "All pages and recitation are ready offline.\nكل الصفحات والتسميع متاحة بلا إنترنت.";
          break;
        }
        save.hidden = false;
        save.textContent = `Download · ${Math.ceil(next.remaining / 1e6)} MB · تنزيل`;
        note.textContent = next.message;
        break;
      case "saving":
        save.hidden = false;
        save.textContent = "Pause download · إيقاف مؤقت";
        progress.hidden = false;
        note.textContent = "Keep Hifz open until the download finishes.\nاترك التطبيق مفتوحًا حتى يكتمل التنزيل.";
        break;
    }
  }

  async function refresh(message = "Downloads stay on this device.\nتُحفظ التنزيلات على هذا الجهاز.") {
    if (state.kind === "saving") return;
    if (!("serviceWorker" in navigator) || !navigator.serviceWorker.controller) return;
    const snapshot = state;
    try {
      const remaining = bytes(await missing());
      if (state === snapshot) display({kind: "idle", remaining, message});
    } catch { if (state === snapshot) display({kind: "unavailable"}); }
  }

  async function download() {
    const task = new AbortController();
    reason.hidden = true;
    display({kind: "saving", task});
    const result = async () => {
      const pending = await missing();
      progress.value = total - bytes(pending);
      // Each fetch is served by our worker, which persists the response before
      // resolving. Bound parallelism so a phone needn't buffer the whole book.
      const queue = pending.values();
      async function next() {
        for (const file of queue) {
          task.signal.throwIfAborted();
          // One dropped request among 1,200+ files shouldn't pause the whole book.
          // The worker rejects failed responses and verifies every retry's hash.
          const fetchFile = () => fetch(file.path, {signal: task.signal});
          const response = await fetchFile().catch(fetchFile);
          if (!response.ok) throw new Error(file.path);
          await response.body?.cancel();
          task.signal.throwIfAborted();
          progress.value += file.bytes;
        }
      }
      await Promise.all(Array.from({length: 6}, next));
    };
    const message = await result().then(
      () => "Check free space and retry.\nتحقّق من المساحة المتاحة وأعد المحاولة.",
      () => task.signal.aborted ? "Paused. Tap Download to resume.\nتوقّف التنزيل مؤقتًا. اضغط «تنزيل» للمتابعة." : "Check your connection and retry.\nتحقّق من الاتصال وأعد المحاولة.",
    );
    task.abort();
    display({kind: "checking"});
    await refresh(message);
  }

  save.onclick = () => {
    switch (state.kind) {
      case "saving": state.task.abort(); break;
      case "idle": void download(); break;
      case "checking": case "unavailable": break;
    }
  };

  display(state);
  if ("serviceWorker" in navigator) {
    navigator.serviceWorker.addEventListener("controllerchange", () => void refresh());
    navigator.serviceWorker.register("./sw.js", {updateViaCache: "none"})
      .then(registration => {
        registration.installing?.addEventListener("statechange", event => {
          if (event.target instanceof ServiceWorker && event.target.state === "redundant"
            && !navigator.serviceWorker.controller) display({kind: "unavailable"});
        });
        return refresh();
      }).catch(() => display({kind: "unavailable"}));
  } else { display({kind: "unavailable"}); }

  return (message = "") => {
    reason.hidden = !message;
    reason.textContent = message;
    dialog.showModal();
    void refresh();
  };
}
