import {test, expect} from "@playwright/test";
import {readFile} from "node:fs/promises";
import {createServer} from "node:http";
import {extname} from "node:path";

const mime = new Map([
  [".html", "text/html"], [".js", "application/javascript"],
  [".wasm", "application/wasm"], [".svg", "image/svg+xml"],
  [".json", "application/json"], [".webmanifest", "application/manifest+json"],
]);
test.use({viewport: {width: 390, height: 844}, hasTouch: true});

test("an app update waits for consent, reloads and still opens offline", async ({page}) => {
  // Real service workers bypass Playwright routes. Change only the worker revision.
  let revision = 1;
  const server = createServer(async (req, res) => {
    const path = new URL(req.url ?? "/", "http://localhost").pathname.slice(1) || "index.html";
    try {
      const data = await readFile(new URL("../build/site/" + path, import.meta.url));
      res.writeHead(200, {"Content-Type": mime.get(extname(path)) ?? "application/octet-stream",
        "Cache-Control": "no-cache"});
      res.end(path === "sw.js" ? data.toString() + "\n// " + revision : data);
    } catch { res.writeHead(404).end(); }
  });
  await new Promise<void>(resolve => server.listen(0, "127.0.0.1", resolve));
  try {
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("Missing HTTP test port");
    await page.goto("http://127.0.0.1:" + address.port);
    await expect(page.locator("#startup")).toHaveCount(0);
    const update = page.locator("#update");
    await page.getByRole("button", {name: "Settings"}).tap();
    await expect(page.locator("dialog")).toBeVisible();
    await expect(page.locator("#version")).toHaveText(/Hifz [0-9a-f]{7}/, {useInnerText: true});
    await expect(page.locator("#save")).toBeVisible();
    await update.click();
    await expect(page.locator("#update-status")).toContainText("up to date");
    revision++;
    await update.click();
    await expect(update).toContainText("Apply");
    await expect(page.locator("dialog")).toBeVisible();
    await Promise.all([page.waitForEvent("load"), update.click()]);
    await expect(page.locator("#startup")).toHaveCount(0);
    await page.context().setOffline(true);
    await page.reload();
    await expect(page.locator("#startup")).toHaveCount(0);
    await page.getByRole("button", {name: "Settings"}).tap();
    await expect(page.locator("#save")).toBeVisible();
    await update.click();
    await expect(page.locator("#update-status")).toContainText("Try again");
  } finally {
    server.close();
    server.closeAllConnections();
  }
});
