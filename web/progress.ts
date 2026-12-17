// Fetch exposes decoded bytes. Use that same unit for progress and throughput.
export function transfer(loaded: number, total: number, elapsedMs: number, saved = 0) {
  const percent = Math.floor(100 * Math.min(loaded / total, 1));
  const amount = `${(loaded / 1e6).toFixed(1)} / ${(total / 1e6).toFixed(1)} MB`;
  const speed = elapsedMs >= 500 && loaded > saved ? ` · ${rate(loaded - saved, elapsedMs)}` : "";
  return `${percent}% · ${amount}${speed}`;
}

function rate(bytes: number, elapsedMs: number) {
  const kb = bytes / elapsedMs;
  return kb < 1000 ? `${Math.round(kb)} KB/s` : `${(kb / 1000).toFixed(1)} MB/s`;
}
