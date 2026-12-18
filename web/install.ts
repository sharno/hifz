// Installing Hifz on the home screen, offered from Settings and a card in the app.

export type InstallPrompt = Event & { prompt(): Promise<unknown> };

declare global {
  interface Window {
    // index.html keeps the browser's install prompt, which can fire before this bundle loads.
    hifzInstall: Promise<InstallPrompt>;
  }
}

/** What the app card offers: the browser's own prompt, the iOS Share steps, or nothing. */
export type Offer = "prompt" | "ios" | "none";

export type Situation = Readonly<{
  standalone: boolean;
  dismissed: boolean;
  visits: number;
  prompt: boolean;
  ios: boolean;
}>;

/** Offer installing to returning visitors only, until they install or dismiss it. */
export function offer(s: Situation): Offer {
  if (s.standalone || s.dismissed || s.visits < 2) return "none";
  if (s.prompt) return "prompt";
  return s.ios ? "ios" : "none";
}

export type Installer = ReturnType<typeof installer>;

export function installer(prompted: Promise<InstallPrompt>) {
  let pending: InstallPrompt | undefined;
  const listeners: Array<() => void> = [];
  const changed = () => listeners.forEach(listener => listener());
  void prompted.then(event => { pending = event; changed(); });
  window.addEventListener("appinstalled", () => { pending = undefined; changed(); });
  return {
    get available() { return pending !== undefined; },
    /** The browser allows one prompt per event. */
    async install() {
      const event = pending;
      pending = undefined;
      changed();
      await event?.prompt();
    },
    onChange(listener: () => void) { listeners.push(listener); },
  };
}

export function standalone() {
  return matchMedia("(display-mode: standalone)").matches || Reflect.get(navigator, "standalone") === true;
}

/** iPhone and iPad install only through Share. Desktop Safari also has
 * navigator.standalone, but no touch screen, and adds apps to the Dock instead. */
export function ios() {
  return typeof Reflect.get(navigator, "standalone") === "boolean" && navigator.maxTouchPoints > 0;
}
