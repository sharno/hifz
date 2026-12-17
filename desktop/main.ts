import { app, BrowserWindow, net, protocol, session } from "electron";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import shell from "../build/web/shell.json";
import offline from "../build/web/offline.json";

const smoke = process.argv.includes("--hifz-smoke");
const home = "hifz://app/index.html";
const site = join(app.getAppPath(), "..", "site");
// Serve only files from the build catalog. No localhost port or filesystem access
// from the renderer, even if a URL contains an encoded path separator.
const files = new Map([...shell, ...offline].map(({path}) =>
  [new URL(path, home).href, pathToFileURL(join(site, path)).href]));

protocol.registerSchemesAsPrivileged([{
  scheme: "hifz",
  privileges: {standard: true, secure: true, supportFetchAPI: true, corsEnabled: true},
}]);

if (smoke) {
  app.commandLine.appendSwitch("use-fake-device-for-media-stream");
  setTimeout(() => app.exit(1), 60000).unref();
}

async function start() {
  await app.whenReady();
  protocol.handle("hifz", request => {
    const file = files.get(request.url);
    return file && request.method === "GET"
      ? net.fetch(file)
      : new Response(null, {status: 404});
  });
  const local = session.defaultSession;
  local.setPermissionCheckHandler((contents, permission, _origin, details) =>
    contents?.getURL() === home && permission === "media" && details.mediaType === "audio");
  local.setPermissionRequestHandler((contents, permission, grant, details) => {
    grant(contents.getURL() === home && permission === "media" &&
      "mediaTypes" in details && details.mediaTypes?.join() === "audio");
  });
  const win = new BrowserWindow({
    width: 560, height: 840, minWidth: 340, minHeight: 520,
    title: "Hifz · حفظ", backgroundColor: "#faf8f1", show: !smoke,
    icon: join(site, "icons/hifz_mark-512.png"),
    webPreferences: {sandbox: true, contextIsolation: true, nodeIntegration: false},
  });
  win.removeMenu();
  win.webContents.setWindowOpenHandler(() => ({action: "deny"}));
  win.webContents.on("will-navigate", event => event.preventDefault());
  win.webContents.on("page-title-updated", event => event.preventDefault());
  await win.loadURL(home);
  if (smoke) {
    // Exercise the packaged origin, Rune startup and microphone permission
    // without requiring a sound card or microphone on a CI runner.
    await win.webContents.executeJavaScript(`(async () => {
      if (document.querySelector("main")) {
        await new Promise(resolve => {
          const observer = new MutationObserver(() => {
            if (!document.querySelector("main")) { observer.disconnect(); resolve(); }
          });
          observer.observe(document.body, {childList: true});
        });
      }
      if (!document.querySelector("canvas") || !isSecureContext) throw Error("No reader");
      const stream = await navigator.mediaDevices.getUserMedia({audio:true});
      stream.getTracks().forEach(track => track.stop());
      const page = await fetch("./book/pages/604.json");
      if (!(await page.json()).length) throw Error("Missing last page");
    })()`);
    console.log("Hifz reader, packaged pages and simulated microphone ready");
    app.exit(0);
  }
}

app.on("window-all-closed", () => app.quit());
start().catch(error => { console.error(error); app.exit(1); });
