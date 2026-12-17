import shell from "../build/web/shell.json";
import { base, cacheName, key, offline, type Asset } from "./cache";

declare const self: ServiceWorkerGlobalScope;

const files = [...shell, ...offline];
const byURL = new Map(files.map(file => [new URL(file.path, base).href, file]));

async function serve(cache: Cache, file: Asset, required = false): Promise<Response> {
  const saved = await cache.match(key(file));
  if (saved) return saved;

  // Pages can serve old bytes during a rollout. Never tag them with the new revision.
  const url = new URL(file.path, base);
  const integrity = "sha256-" + btoa(file.sha256.replace(/../g,
    pair => String.fromCharCode(parseInt(pair, 16))));
  const response = await fetch(url, {integrity, cache: "no-cache"});
  if (!response.ok) throw new Error(`Could not load ${file.path}`);
  try {
    await cache.put(key(file), response.clone());
  } catch (error) {
    if (required) throw error;
    // Storage pressure should not prevent reading online.
    console.warn("Could not save for offline use", error);
  }
  return response;
}

self.addEventListener("install", event => {
  event.waitUntil((async () => {
    const cache = await caches.open(cacheName);
    const firstPage = offline.filter(file => file.path.startsWith("book/pages/1."));
    await Promise.all([...shell, ...firstPage].map(file => serve(cache, file, true)));
  })());
});

// Let already-open readers finish with the old code and assets before pruning.
self.addEventListener("activate", event => {
  event.waitUntil((async () => {
    const cache = await caches.open(cacheName);
    const keep = new Set(files.map(key));
    const old = (await cache.keys()).filter(req => !keep.has(req.url));
    await Promise.all(old.map(req => cache.delete(req)));
    await self.clients.claim();
  })());
});

self.addEventListener("fetch", event => {
  const {request} = event;
  if (request.method !== "GET" || request.headers.has("Range")) return;
  const url = new URL(request.url);
  if (request.mode === "navigate" && url.pathname === base.pathname) {
    url.pathname += "index.html";
    url.search = "";
  }
  const file = byURL.get(url.href);
  if (file) event.respondWith(caches.open(cacheName).then(cache => serve(cache, file)));
});
