// Speak (DESIGN.md section 2, designs D21–D25): where its pages are, and saving its expressions to My words.

import { backend, type SavedWord, type SpeakExpression, type SpeakFix, type SpeakPart } from "./backend";

export const speakPath = (itemId: number) => `/library/${itemId}/speak`;
export const speakPartPath = (itemId: number, part: number) => `/library/${itemId}/speak/${part}`;
export const speakTryPath = (itemId: number, part: number, tryId: number) => `/library/${itemId}/speak/${part}/try/${tryId}`;

/** At this length a quiet line says it's a good length, once. */
export const GOOD_LENGTH_MS = 3 * 60_000;

/** Text without the ⟦ ⟧ marks the AI puts around words. */
export const unmarked = (s: string) => s.replace(/[⟦⟧]/g, "");

/** The marked words of `s` (the first ⟦ ⟧), or all of it. */
export function markedPart(s: string): string {
  const m = /⟦([^⟧]+)⟧/.exec(s);
  return (m ? m[1] : unmarked(s)).trim();
}

/** `s` in pieces, the ones in ⟦ ⟧ flagged. */
export function marks(s: string): { text: string; marked: boolean }[] {
  return s
    .split(/(⟦[^⟧]*⟧)/)
    .filter(Boolean)
    .map((p) => (p.startsWith("⟦") ? { text: p.slice(1, -1), marked: true } : { text: p, marked: false }));
}

const plain = (w: string) => w.replace(/’/g, "'").toLowerCase().replace(/[^\p{L}\p{N}'-]/gu, "");

/** Where the words of `text` are among the written words of `sentence`, from..=to; [0, 0] when not found. */
function wordRange(sentence: string, text: string): [number, number] {
  const words = sentence.split(/\s+/).filter(Boolean).map(plain);
  const want = text.replace(/[()…]/g, " ").split(/\s+/).filter(Boolean).map(plain);
  const stem = (w: string) => w.slice(0, Math.max(3, w.length - 2));
  for (let i = 0; i < words.length; i++) {
    if (want.length > 0 && want.every((x, k) => words[i + k] !== undefined && (words[i + k] === x || words[i + k].startsWith(stem(x)))))
      return [i, i + want.length - 1];
  }
  return [0, 0];
}

/** Adds a suggested expression to My words: with its episode sentence (and the audio of it), or the AI's example.
 * The dictionary's meaning when it has one, else the AI's. */
export async function saveExpression(lang: string, itemId: number, part: SpeakPart, e: SpeakExpression): Promise<SavedWord> {
  const found = await backend.lookup(lang, e.text).catch(() => null);
  const entry = found?.whole ? found.entry : null;
  const [from, to] = e.fromEpisode && e.idx !== null ? wordRange(e.sentence, e.text) : [0, 0];
  return backend.addWord({
    text: e.text,
    headword: entry?.headword ?? "",
    ipa: entry?.ipa ?? "",
    meaning: entry?.meaning ?? e.meaning,
    note: "",
    itemId,
    idx: e.fromEpisode && e.idx !== null ? e.idx : part.first,
    from,
    to,
    typed: "",
    aiSentence: e.fromEpisode ? "" : e.sentence || e.text,
  });
}

/** Adds the native version of an unnatural expression to My words, with the corrected sentence as its example. */
export async function saveNative(lang: string, itemId: number, part: SpeakPart, f: SpeakFix): Promise<SavedWord> {
  const text = markedPart(f.fix);
  const found = await backend.lookup(lang, text).catch(() => null);
  const entry = found?.whole ? found.entry : null;
  return backend.addWord({
    text,
    headword: entry?.headword ?? "",
    ipa: entry?.ipa ?? "",
    meaning: entry?.meaning ?? "",
    note: "",
    explanation: f.why,
    itemId,
    idx: part.first,
    from: 0,
    to: 0,
    typed: "",
    aiSentence: unmarked(f.fix),
  });
}
