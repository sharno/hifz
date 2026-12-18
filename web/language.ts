import { set_language } from "../build/web/app.js";

export type Translation = readonly [english: string, arabic: string];
export const language = () => document.documentElement.lang === "ar" ? "ar" : "en";
export const local = (en: string, ar: string) => language() === "ar" ? ar : en;

export function languageControl(button: HTMLButtonElement, render: () => void) {
  function label() {
    button.lang = local("ar", "en");
    button.textContent = local("العربية", "English");
  }
  label();
  button.onclick = () => {
    const root = document.documentElement;
    root.lang = button.lang;
    root.dir = local("ltr", "rtl");
    try { localStorage.setItem("hifz.language", language()); }
    catch { /* Keep the in-session selection when storage is disabled. */ }
    set_language(language());
    label();
    render();
  };
}
