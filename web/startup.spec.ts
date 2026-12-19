import {expect, test, type Page, type Route} from "@playwright/test";
import {fileURLToPath} from "node:url";
import {transfer} from "./progress";
import {offer} from "./install";

const site = "https://sharno.github.io/hifz/";
test.use({viewport: {width: 390, height: 844}, hasTouch: true, serviceWorkers: "block"});

test.beforeEach(async ({page}) => {
  if (process.env.HIFZ_LIVE) return;
  await page.route(site + "**", route => {
    const path = new URL(route.request().url()).pathname.slice("/hifz/".length);
    return route.fulfill({path: fileURLToPath(new URL("../build/site/" + (path || "index.html"), import.meta.url))});
  });
});

async function expectReader(page: Page) {
  await expect(page.locator(".app")).toBeVisible();
  await expect(page.locator("#startup")).toHaveCount(0);
}

test("keeps the splash over the app until the first frame", async ({page}) => {
  await page.addInitScript(() => {
    window.addEventListener("hifzpresent", () => {
      const splash = document.getElementById("startup");
      if (splash && splash.contains(document.elementFromPoint(innerWidth / 2, innerHeight / 2))) {
        document.documentElement.dataset.covered = "yes";
      }
    }, {once: true});
  });
  await page.goto(site);
  await expectReader(page);
  await expect(page.locator("html")).toHaveAttribute("data-covered", "yes");
});

test("Arabic follows the device until a language is saved in Settings", async ({page}) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "language", {value: "ar-EG"});
  });
  await page.goto(site);
  await expectReader(page);
  await expect(page.locator("html")).toHaveAttribute("dir", "rtl");
  await page.getByRole("button", {name: "الإعدادات"}).click();
  await expect(page.getByRole("heading", {name: "الإعدادات"})).toBeVisible();
  await expect(page.getByRole("heading", {name: "Settings"})).toHaveCount(0);
  await page.getByRole("button", {name: "English"}).click();
  await expect(page.locator("html")).toHaveAttribute("dir", "ltr");
  await expect(page.getByRole("heading", {name: "Settings"})).toBeVisible();
  await page.reload();
  await expectReader(page);
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  await page.getByRole("button", {name: "Settings"}).click();
  await expect(page.getByRole("button", {name: "العربية"})).toBeVisible();
});

test("retries a dropped script and first page once", async ({page}) => {
  await page.route("**/main.js?rev=*", route => route.abort(), {times: 1});
  await page.route("**/book/pages/1.json", route => route.abort(), {times: 1});
  await page.goto(site);
  await expectReader(page);
});

test("a drag commits the adjacent page only on release", async ({page}) => {
  const files = ["pages/2.json", "glyphs/2.bin"].map(file => page.waitForResponse("**/book/" + file));
  await page.goto(site);
  await expectReader(page);
  await Promise.all(files);
  await page.getByRole("button", {name: /^Continue/}).click();
  const where = page.locator(".navigation .where");
  await expect(where).toContainText("Page 1");
  const bookmark = () => page.evaluate(() => localStorage.getItem("hifz.bookmark"));
  const box = await page.locator(".paper").boundingBox();
  if (!box) throw new Error("Missing page");
  const y = box.y + box.height / 2;
  await page.mouse.move(box.x + 40, y);
  await page.mouse.down();
  await page.mouse.move(box.x + 200, y, {steps: 8});
  expect(await bookmark() ?? "").not.toMatch(/^2:/);
  await page.mouse.up();
  await expect.poll(bookmark).toMatch(/^2:/);
  await expect(where).toContainText("Page 2");
});

test("recovers via Retry after a persistent script failure", async ({page}) => {
  await page.route("**/main.js*", route => route.abort());
  await page.goto(site);
  const retry = page.getByRole("button", {name: /Retry/});
  await expect(retry).toBeVisible();
  await page.unroute("**/main.js*");
  await retry.click();
  await expectReader(page);
});

test("a stalled first page offers retry and can still finish", async ({page}) => {
  await page.clock.install();
  const pending = new Promise<Route>((resolve, reject) => {
    page.route("**/book/pages/1.json", resolve, {times: 1}).catch(reject);
  });
  await page.goto(site, {waitUntil: "commit"});
  const download = await pending;
  await page.clock.fastForward(30000);
  await expect(page.getByRole("button", {name: /Retry/})).toBeVisible();
  await download.fallback();
  await expectReader(page);
});

test("opens online even when the browser denies service worker access", async ({page}) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "serviceWorker", {
      get() { throw new DOMException("Access denied", "SecurityError"); },
    });
  });
  await page.goto(site);
  await expectReader(page);
  await page.getByRole("button", {name: "Settings"}).click();
  await expect(page.locator("#update-status")).toContainText("storage");
  await expect(page.locator("#update")).toBeHidden();
});

test("downloads recitation files after the page and shows them while reciting", async ({page}) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "mediaDevices", {
      value: {getUserMedia: async () => new MediaStream()},
    });
  });
  const pending = new Promise<Route>((resolve, reject) => {
    page.route("**/models/**", resolve, {times: 1}).catch(reject);
  });
  await page.goto(site);
  await expectReader(page);
  const files = page.getByRole("progressbar", {name: "Recitation files"});
  await expect(files).toBeVisible();
  await page.getByRole("button", {name: /^Continue/}).click();
  await page.getByRole("button", {name: "Recite"}).click();
  const controls = page.locator(".controls");
  await expect(controls).toContainText(/Loading recitation files · \d+%/);
  await page.getByRole("button", {name: "Stop"}).click();
  await expect(controls).not.toContainText("Loading recitation files");
  // Stopping a take keeps the shared download going.
  await expect(files).toBeVisible();
  await (await pending).abort();
  await expect(files).toHaveCount(0);
});

test("shows decoded bytes and speed only after a useful sample", () => {
  expect(transfer(1e6, 4e6, 100)).toBe("25% · 1.0 / 4.0 MB");
  expect(transfer(1e6, 4e6, 500)).toBe("25% · 1.0 / 4.0 MB · 2.0 MB/s");
  expect(transfer(1e6, 4e6, 2000)).toBe("25% · 1.0 / 4.0 MB · 500 KB/s");
  expect(transfer(3e6, 4e6, 2000, 2e6)).toBe("75% · 3.0 / 4.0 MB · 500 KB/s");
});

test("offers installing to returning visitors until they install or dismiss it", () => {
  const returning = {route: "prompt", dismissed: false, visits: 2} as const;
  expect(offer(returning)).toBe("prompt");
  expect(offer({...returning, visits: 1})).toBe("none");
  expect(offer({...returning, dismissed: true})).toBe("none");
  expect(offer({...returning, route: "installed"})).toBe("none");
  expect(offer({...returning, route: "share"})).toBe("ios");
  expect(offer({...returning, route: "unsupported"})).toBe("none");
});

test("a returning visitor can install from the card", async ({page}) => {
  await page.clock.install();
  await page.addInitScript(() => {
    localStorage.setItem("hifz.visits", "1");
    addEventListener("DOMContentLoaded", () => {
      const event = Object.assign(new Event("beforeinstallprompt"), {
        prompt: async () => { document.documentElement.dataset.prompted = "yes"; },
      });
      dispatchEvent(event);
    });
  });
  await page.goto(site);
  await expectReader(page);
  await page.clock.fastForward(3000);
  const card = page.getByRole("dialog", {name: "Add Hifz to your home screen"});
  await expect(card).toBeVisible();
  await card.getByRole("button", {name: "Install"}).click();
  await expect(page.locator("html")).toHaveAttribute("data-prompted", "yes");
  await expect(card).toHaveCount(0);
});

test("iOS gets the Share steps once", async ({page}) => {
  await page.clock.install();
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "standalone", {value: false});
    Object.defineProperty(navigator, "maxTouchPoints", {value: 5});
    if (!localStorage.getItem("hifz.visits")) localStorage.setItem("hifz.visits", "1");
  });
  await page.goto(site);
  await expectReader(page);
  await page.clock.fastForward(3000);
  const card = page.getByRole("dialog", {name: "Add Hifz to your home screen"});
  await expect(card).toContainText("Tap Share, then Add to Home Screen.");
  await card.getByRole("button", {name: "Got it"}).click();
  await expect(card).toHaveCount(0);
  await page.reload();
  await expectReader(page);
  await page.clock.fastForward(3000);
  await expect(page.getByRole("button", {name: "Settings"})).toBeVisible();
  await expect(card).toHaveCount(0);
});

test("turning back to a page keeps what was revealed there", async ({page}) => {
  await page.goto(site);
  await expectReader(page);
  await page.getByRole("button", {name: /^Continue/}).click();
  await page.getByRole("button", {name: "Reveal line"}).click();
  const controls = page.locator(".controls");
  await expect(controls).toContainText(/Next · Ayah \d+, word \d+/);
  const next = await controls.textContent();
  await page.getByRole("button", {name: "Next page"}).click();
  await expect(controls).not.toHaveText(next ?? "");
  await page.getByRole("button", {name: "Previous page"}).click();
  await expect(controls).toHaveText(next ?? "");
});
