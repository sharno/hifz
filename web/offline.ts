import { cacheName, key, offline, type Asset } from "./cache";
import { transfer } from "./progress";
import { language, local, languageControl, type Translation } from "./language";
import { checksControl } from "./checks";
import { pageStyleControl } from "./page-style";
import { standalone, type Installer } from "./install";

// In a restricted webview even reading navigator.serviceWorker can throw.
function serviceWorker(): ServiceWorkerContainer | undefined {
  try { return navigator.serviceWorker; }
  catch { return undefined; }
}
export const worker = serviceWorker();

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

function installControls(installer: Installer) {
  const install = element("install", HTMLButtonElement);
  const help = element("install-help", HTMLElement);
  const render = () => {
    install.hidden = !installer.available;
    help.hidden = installer.available || standalone();
  };
  install.onclick = () => void installer.install();
  installer.onChange(render);
  render();
}

const statuses = {
  idle: ["Check for a newer version.", "تحقّق من وجود إصدار أحدث."],
  checking: ["Checking for updates…", "جارٍ البحث عن تحديثات…"],
  installing: ["Downloading and verifying app files…", "جارٍ تنزيل ملفات التطبيق والتحقّق منها…"],
  current: ["You’re up to date.", "لديك أحدث إصدار."],
  ready: ["Update ready.", "التحديث جاهز."],
  applying: ["Applying update…", "جارٍ تطبيق التحديث…"],
  failed: ["Couldn’t check or download. Try again.", "تعذّر التحقّق أو التنزيل. أعد المحاولة."],
  offline: ["You’re offline. Try again when connected.", "لا يوجد اتصال بالإنترنت. أعد المحاولة عند الاتصال."],
  unavailable: ["Open in a browser with storage enabled for updates.", "افتح التطبيق في متصفّح يسمح بالتخزين للحصول على التحديثات."],
} satisfies Record<string, Translation>;
type Update = keyof typeof statuses;

export type Host = Readonly<{
  updateReady(ready: boolean): void;
  languageChanged(code: string): void;
  pageStyleChanged(code: string): void;
}>;

function updateControls(host: Host, unavailable: () => void, refresh: () => void) {
  const button = element("update", HTMLButtonElement);
  const note = element("update-status", HTMLElement);
  let state: Update = "checking";
  let saving = false;
  function display(next: Update) {
    state = next;
    const ready = next === "ready";
    host.updateReady(ready);
    note.textContent = ready && saving
      ? local("Pause the offline download to apply.", "أوقف التنزيل مؤقتًا لتطبيق التحديث.")
      : local(...statuses[next]);
    button.hidden = next === "unavailable";
    button.disabled = next === "checking" || next === "applying" || next === "installing" || (ready && saving);
    button.textContent = ready ? local("Apply & reload", "تطبيق وإعادة تحميل") : local("Check for updates", "البحث عن تحديثات");
  }
  async function connect() {
    if (!worker) {
      display("unavailable");
      return unavailable();
    }
    let controller = worker.controller;
    worker.addEventListener("controllerchange", () => {
      // Another tab may apply an update during recitation. Only reload the requesting tab.
      if (state === "applying") return location.reload();
      if (controller) display("ready");
      controller = worker.controller;
      refresh();
    });
    const registration = await worker.register("./sw.js", {updateViaCache: "none"});
    function observe() {
      const incoming = registration.installing;
      if (!incoming) return;
      display("installing");
      incoming.addEventListener("statechange", () => {
        if (incoming.state === "installed" && registration.active) display("ready");
        if (incoming.state === "activated" && incoming === controller && state === "installing") display("idle");
        if (incoming.state === "redundant" && state === "installing") {
          display("failed");
          if (!controller) unavailable();
        }
      });
    }
    registration.addEventListener("updatefound", observe);
    worker.addEventListener("message", ({source, data}: MessageEvent<unknown>) => {
      if (state === "installing" && source === registration.installing && typeof data === "string") {
        note.textContent = local(...statuses.installing) + "\n" + data;
      }
    });
    button.onclick = async () => {
      if (state === "ready") {
        if (!registration.waiting) return location.reload();
        display("applying");
        registration.waiting.postMessage("apply-update");
        return;
      }
      if (!navigator.onLine) return display("offline");
      display("checking");
      try {
        await registration.update();
        if (state === "checking" && !registration.installing) display(registration.waiting ? "ready" : "current");
      } catch { display("failed"); }
    };
    display(registration.waiting ? "ready" : "idle");
    observe();
    refresh();
  }
  // Don't compete with the first page by precaching the entire shell during startup.
  window.addEventListener("hifzpresent", () => {
    void connect().catch(() => {
      display("unavailable");
      unavailable();
    });
  }, {once: true});
  return {
    render: () => display(state),
    setSaving(busy: boolean) {
      saving = busy;
      if (state === "ready") display(state);
    },
  };
}

export function offlineControls(host: Host, installer: Installer) {
  const dialog = element("offline", HTMLDialogElement);
  const note = element("note", HTMLElement);
  const reason = element("reason", HTMLElement);
  const save = element("save", HTMLButtonElement);
  const progress = element("progress", HTMLProgressElement);
  progress.max = total;
  const close = element("close", HTMLButtonElement);
  close.onclick = () => dialog.close();
  installControls(installer);

  type State =
    | {kind: "checking"}
    | {kind: "unavailable"}
    | {kind: "idle"; remaining: number; message: Translation}
    | {kind: "saving"; task: AbortController};
  let state: State = {kind: "checking"};
  const updates = updateControls(host, () => display({kind: "unavailable"}), () => void refresh());

  function display(next: State) {
    state = next;
    updates.setSaving(next.kind === "saving");
    save.hidden = true;
    progress.hidden = true;
    switch (next.kind) {
      case "checking":
        note.textContent = local("Preparing offline access…", "جارٍ التجهيز…");
        break;
      case "unavailable":
        note.textContent = local("Check your storage settings and reload.", "تحقّق من إعدادات التخزين وأعد المحاولة.");
        break;
      case "idle":
        if (!next.remaining) {
          note.textContent = local("All pages and recitation are ready offline.", "كل الصفحات والتسميع متاحة بلا إنترنت.");
          break;
        }
        save.hidden = false;
        save.textContent = `${local("Download", "تنزيل")} · ${Math.ceil(next.remaining / 1e6)} ${local("MB", "م.ب")}`;
        note.textContent = local(...next.message);
        break;
      case "saving":
        save.hidden = false;
        save.textContent = local("Pause download", "إيقاف مؤقت");
        progress.hidden = false;
        note.textContent = local("Keep Hifz open until the download finishes.", "اترك التطبيق مفتوحًا حتى يكتمل التنزيل.");
        break;
    }
  }

  async function refresh(message: Translation = ["Downloads stay on this device.", "تُحفظ التنزيلات على هذا الجهاز."]) {
    if (state.kind === "saving") return;
    if (!worker?.controller) return;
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
      const started = performance.now();
      const saved = total - bytes(pending);
      progress.value = saved;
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
          note.textContent = `${local("Saving offline", "جارٍ الحفظ")}\n${transfer(progress.value, total, performance.now() - started, saved)}`;
        }
      }
      await Promise.all(Array.from({length: 6}, next));
    };
    const message = await result().then<Translation, Translation>(
      () => ["Check free space and retry.", "تحقّق من المساحة المتاحة وأعد المحاولة."],
      () => task.signal.aborted ? ["Paused. Tap Download to resume.", "توقّف التنزيل مؤقتًا. اضغط «تنزيل» للمتابعة."] : ["Check your connection and retry.", "تحقّق من الاتصال وأعد المحاولة."],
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

  let message: Translation | undefined;
  function render() {
    progress.setAttribute("aria-label", local("Offline download", "تنزيل للاستخدام بلا إنترنت"));
    reason.textContent = message ? local(...message) : "";
    updates.render();
    display(state);
  }
  const pageStyles = pageStyleControl(element("page-full", HTMLButtonElement), element("page-compact", HTMLButtonElement), host.pageStyleChanged);
  const checks = checksControl({
    words: element("checks-words", HTMLButtonElement),
    letters: element("checks-letters", HTMLButtonElement),
    tajweed: element("checks-tajweed", HTMLButtonElement),
  });
  languageControl(element("language", HTMLButtonElement), () => {
    host.languageChanged(language());
    pageStyles.render();
    checks.render();
    render();
  });
  return (error?: Translation) => {
    message = error;
    reason.hidden = !error;
    render();
    pageStyles.render();
    checks.render();
    dialog.showModal();
    void refresh();
  };
}
