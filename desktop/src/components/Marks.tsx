// A sentence with each word marked as the comparison found it: missed words boxed, wrong ones red,
// misspelled ones underlined.

import type { Marked } from "../lib/backend";
import { t } from "../lib/i18n";

const TITLES: Partial<Record<Marked["mark"], string>> = {
  missing: "Missed",
  wrong: "Wrong word",
  spelling: "Spelling: heard, but misspelled (half a word)",
  extra: "Not in the original",
  gap: "A part you didn't catch",
};

/** `indexed`: each word carries `data-i`, its place in the sentence, for looking up a selection. */
export function MarkedText({ words, indexed }: { words: Marked[]; indexed?: boolean }) {
  return (
    <span className="marked">
      {words.map((w, i) => (
        <span key={i}>
          {i > 0 && " "}
          <span className={`w w-${w.mark}`} title={TITLES[w.mark] && t(TITLES[w.mark]!)} data-i={indexed ? i : undefined}>
            {w.text}
          </span>
        </span>
      ))}
    </span>
  );
}

/** A sentence as plain words carrying `data-i`, for looking up a selection. */
export function IndexedText({ text }: { text: string }) {
  return (
    <span className="marked">
      {text
        .split(/\s+/)
        .filter(Boolean)
        .map((w, i) => (
          <span key={i}>
            {i > 0 && " "}
            <span data-i={i}>{w}</span>
          </span>
        ))}
    </span>
  );
}

const wordAt = (target: EventTarget | null) => (target instanceof Element ? target.closest("[data-i]") : null);

/** The word the mouse was last pressed on: released on the same one, it's a click on that word. */
let pressed: Element | null = null;
window.addEventListener("mousedown", (e) => (pressed = e.button === 0 && !e.ctrlKey ? wordAt(e.target) : null), true);

/** The words picked inside `root`, by their `data-i`: those a selection covers, or the one clicked, which is then
 * selected. `target` is where the mouse was released. */
export function pickedWords(root: HTMLElement | null, target: EventTarget | null): [number, number] | null {
  const sel = window.getSelection();
  if (!root || !sel) return null;
  if (sel.isCollapsed) {
    const word = wordAt(target);
    if (!word || word !== pressed || !root.contains(word) || !/[\p{L}\p{N}]/u.test(word.textContent ?? "")) return null;
    sel.selectAllChildren(word);
  }
  if (sel.rangeCount === 0) return null;
  const range = sel.getRangeAt(0);
  if (!root.contains(range.commonAncestorContainer)) return null;
  const idx = [...root.querySelectorAll<HTMLElement>("[data-i]")]
    .filter((el) => range.intersectsNode(el) && (el.textContent ?? "").trim())
    .map((el) => Number(el.dataset.i));
  if (idx.length === 0) return null;
  return [Math.min(...idx), Math.max(...idx)];
}
