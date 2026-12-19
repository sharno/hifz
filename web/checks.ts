import type { PronunciationErrorClass } from "@tilawa/core";
import { local } from "./language";

/** What a take marks besides wrong, missing and added words. Matches Rust's `Checks`. */
export type Checks = "words" | "letters" | "tajweed";

const all: readonly Checks[] = ["words", "letters", "tajweed"];
const isChecks = (value: string | null): value is Checks => all.some(c => c === value);

/** Words and letters: tajweed marks are for reciters who ask for them. */
const fallback: Checks = "letters";

export function savedChecks(): Checks {
  try {
    const saved = localStorage.getItem("hifz.checks");
    return isChecks(saved) ? saved : fallback;
  } catch { return fallback; }
}

const letters: readonly PronunciationErrorClass[] = [
  "short_vowel", "long_vowel", "vowel_length", "missing_shadda",
  "consonant_h_ha", "consonant_ain_hamza", "consonant_sad_sin", "consonant_dad_dal",
  "consonant_ta_ta", "consonant_qaf_kaf", "consonant_dhal_zay", "consonant_tha_sin",
  "consonant_zha_dhal", "consonant_kha_ha", "consonant_shin_sin",
];

/** Tilawa's `pronunciation` policy for a choice. */
export function pronunciation(checks: Checks): boolean | {classes: readonly PronunciationErrorClass[]} {
  switch (checks) {
    case "words": return false;
    case "letters": return {classes: letters};
    case "tajweed": return true;
  }
}

export function checksControl(buttons: Readonly<Record<Checks, HTMLButtonElement>>) {
  function render() {
    buttons.words.textContent = local("Words", "الكلمات");
    buttons.letters.textContent = local("+ Letters", "+ الحروف");
    buttons.tajweed.textContent = local("+ Tajweed", "+ التجويد");
    const current = savedChecks();
    for (const checks of all) buttons[checks].setAttribute("aria-pressed", String(checks === current));
  }
  for (const checks of all) {
    buttons[checks].onclick = () => {
      try { localStorage.setItem("hifz.checks", checks); }
      catch { /* Storage is disabled: the default stays. */ }
      render();
    };
  }
  render();
  return {render};
}
