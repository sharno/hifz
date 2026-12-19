import { local } from "./language";

export type PageStyle = "full" | "compact";

const isStyle = (value: string | null): value is PageStyle => value === "full" || value === "compact";

/** The reader's choice, or null to follow the window. */
export function savedPageStyle(): PageStyle | null {
  try {
    const saved = localStorage.getItem("hifz.pageStyle");
    return isStyle(saved) ? saved : null;
  } catch { return null; }
}

/** Matches the reader's default: full pages when the window's short side is at least 600 px. */
const shown = (): PageStyle => savedPageStyle() ?? (Math.min(innerWidth, innerHeight) >= 600 ? "full" : "compact");

export function pageStyleControl(full: HTMLButtonElement, compact: HTMLButtonElement, changed: (style: PageStyle) => void) {
  const buttons = [[full, "full"], [compact, "compact"]] as const;
  let chosen: PageStyle | null = null;
  function render() {
    full.textContent = local("Full page", "صفحة كاملة");
    compact.textContent = local("Compact page", "صفحة مختصرة");
    const current = chosen ?? shown();
    for (const [button, style] of buttons) button.setAttribute("aria-pressed", String(style === current));
  }
  for (const [button, style] of buttons) {
    button.onclick = () => {
      chosen = style;
      try { localStorage.setItem("hifz.pageStyle", style); }
      catch { /* Keep the in-session choice when storage is disabled. */ }
      changed(style);
      render();
    };
  }
  render();
  return {render};
}
