import files from "../build/web/offline.json";

export type Asset = Readonly<{ path: string; sha256: string; bytes: number }>;
export const offline: readonly Asset[] = files;
export const base = new URL("./", location.href);
export const cacheName = "hifz-v1:" + base.pathname;
export const key = (file: Asset) => new URL(file.path + "?rev=" + file.sha256, base).href;
