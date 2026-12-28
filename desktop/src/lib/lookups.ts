// What was typed on Look up (pages/LookUp.tsx), newest first, with the AI's answer, so going back to a word costs
// nothing and works offline. Kept on this computer only.

import { useEffect, useState } from "react";
import { backend } from "./backend";

/** `answer`: the AI's explanation in `lang`; empty without AI, or before it has answered. */
export type LookedUp = { text: string; lang: string; answer: string };

const KEY = "lookups";
const MOST = 50;

/** What the AI said words mean, by language, sentence (none on Look up) and words: asked once per run. */
export const explained = new Map<string, string>();
export const explainedKey = (lang: string, sentence: string, text: string) => `${lang}|${sentence}|${text}`;

/** First answers on their way, by who answers and the same key. */
const coming = new Map<string, { text: string; tell: Set<(piece: string) => void>; answer: Promise<string> }>();

/** Asks with `start`, unless the same is being answered already (its card was closed and opened again): then it
 * follows that answer, so it is paid for once. */
export function askOnce(key: string, onText: (piece: string) => void, start: (onText: (piece: string) => void) => Promise<string>): Promise<string> {
  const now = coming.get(key);
  if (now) {
    if (now.text) onText(now.text);
    now.tell.add(onText);
    return now.answer;
  }
  const tell = new Set([onText]);
  const it = { text: "", tell, answer: Promise.resolve("") };
  coming.set(key, it);
  it.answer = start((piece) => {
    it.text += piece;
    tell.forEach((f) => f(piece));
  }).finally(() => coming.delete(key));
  return it.answer;
}

let list: LookedUp[] = [];
let loading: Promise<void> | null = null;
const subscribers = new Set<(l: LookedUp[]) => void>();

function load(): Promise<void> {
  loading ??= backend.getSetting(KEY).then(
    (json) => {
      try {
        const kept: unknown = JSON.parse(json ?? "[]");
        if (Array.isArray(kept)) list = kept.filter((l) => typeof l?.text === "string" && typeof l.lang === "string" && typeof l.answer === "string");
      } catch {
        // Unreadable: start again with an empty list.
      }
      for (const l of list) if (l.answer) explained.set(explainedKey(l.lang, "", l.text), l.answer);
    },
    () => {},
  );
  return loading;
}

async function change(to: (l: LookedUp[]) => LookedUp[]) {
  await load();
  list = to(list).slice(0, MOST);
  subscribers.forEach((f) => f(list));
  await backend.setSetting(KEY, JSON.stringify(list)).catch(() => {});
}

/** Looked up now: to the top of the list, with the answer it may already have. */
export const remember = (text: string, lang: string) =>
  change((l) => {
    const was = l.find((x) => x.text === text);
    return [was?.lang === lang ? was : { text, lang, answer: "" }, ...l.filter((x) => x.text !== text)];
  });

export const keepAnswer = (text: string, lang: string, answer: string) => change((l) => l.map((x) => (x.text === text && x.lang === lang ? { text, lang, answer } : x)));

export const clearLookups = () => {
  // Those that have left the list too: a key without a sentence is from Look up.
  for (const k of explained.keys()) if (k.split("|", 2)[1] === "") explained.delete(k);
  return change(() => []);
};

/** Null until it is read. */
export function useLookups(): LookedUp[] | null {
  const [shown, setShown] = useState<LookedUp[] | null>(null);
  useEffect(() => {
    let live = true;
    subscribers.add(setShown);
    load().then(() => live && setShown(list));
    return () => {
      live = false;
      subscribers.delete(setShown);
    };
  }, []);
  return shown;
}

/** A line of an answer without its "- ". */
export const withoutDash = (line: string) => line.replace(/^\s*[-–•*]\s+/, "");

/** The right spelling, when the AI says the words were misspelled: "→ receive" on the first line. */
export const meantBy = (answer: string) => /^→[ \t]*([A-Za-z][^\n]*?)[ \t.]*$/m.exec(answer.split("\n", 1)[0])?.[1] ?? null;

/** The first example sentence in an answer with these words in it, to practise them with; empty when there's none. */
export function exampleOf(answer: string, text: string): string {
  const plain = (s: string) => ` ${s.toLowerCase().replace(/[’‘]/g, "'").replace(/[^\p{L}\p{N}']+/gu, " ").trim()} `;
  for (const line of answer.split("\n")) {
    if (!/^\s*[-–•*]\s+/.test(line)) continue;
    // Without a translation the AI may have put on the same line.
    const sentence = withoutDash(line).replace(/\s*[(（—–]?\s*[\u3040-\u30ff\u3400-\u9fff\uac00-\ud7af].*$/u, "").trim();
    if (plain(sentence).includes(plain(text))) return sentence;
  }
  return "";
}
