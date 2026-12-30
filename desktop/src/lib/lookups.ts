// What was typed on Look up (pages/LookUp.tsx), and the conversations with the AI about words, everywhere they can be
// asked about: on Look up and in the word card of an episode, a review or an AI answer. All of it is kept on this
// computer (Rust: lookups.rs), so going back to a word shows what was said, costs nothing and works offline.

import { useCallback, useEffect, useState, useSyncExternalStore } from "react";
import { aiProblem, backend, type AiProblem, type Exchange } from "./backend";

/** What a conversation is about. `sentence`: empty when the words were typed on Look up. `lookUp`: asked from there. */
export type TalkAbout = { lang: string; text: string; sentence: string; lookUp: boolean };

/** `said`: the explanation first (no question), then the learner's questions; null until it is read. `asking`: what is
 * being answered now, or couldn't be. */
export type Talk = { said: Exchange[] | null; asking: { question: string; text: string; problem: AiProblem | null } | null };

const NOTHING: Talk = { said: null, asking: null };
const talks = new Map<string, Talk>();
const watching = new Map<string, Set<() => void>>();
/** Told the explanation when it comes. */
const waiting = new Map<string, ((explanation: string) => void)[]>();

/** How often the list was cleared. */
let cleared = 0;
/** How many answers have come, for a page that shows conversations by other means (My words). */
let answers = 0;
const hearing = new Set<() => void>();
const hear = (f: () => void) => {
  hearing.add(f);
  return () => void hearing.delete(f);
};
export const useAnswers = () => useSyncExternalStore(hear, () => answers);

const keyOf = (w: TalkAbout) => JSON.stringify([w.lang, w.sentence, w.text]);

function put(key: string, change: Partial<Talk>) {
  talks.set(key, { ...(talks.get(key) ?? NOTHING), ...change });
  watching.get(key)?.forEach((f) => f());
}

/** Reads what was said before, once. */
function read(w: TalkAbout) {
  const key = keyOf(w);
  if (talks.get(key)?.said) return;
  const got = (said: Exchange[]) => talks.get(key)?.said || put(key, { said });
  backend.wordsTalk(w.lang, w.text, w.sentence).then(got, () => got([]));
}

/** The list was cleared while an answer was on its way: what is left of the conversation. */
const afterClearing = (w: TalkAbout) => backend.wordsTalk(w.lang, w.text, w.sentence).catch((): Exchange[] => []);

export function useTalk(w: TalkAbout): Talk {
  const key = keyOf(w);
  const watch = useCallback(
    (changed: () => void) => {
      const all = watching.get(key) ?? new Set();
      watching.set(key, all.add(changed));
      return () => {
        all.delete(changed);
        if (all.size) return;
        watching.delete(key);
        // What couldn't be answered isn't waiting there next time.
        if (talks.get(key)?.asking?.problem) put(key, { asking: null });
      };
    },
    [key],
  );
  const talk = useSyncExternalStore(watch, () => talks.get(key) ?? NOTHING);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => read(w), [key]);
  return talk;
}

/** Asks for the explanation (no `question`), or a question about the words. It goes on when the card is closed, and is
 * there when the card is opened again. False when nothing is asked: an answer is still coming, or it's explained. */
export function askAbout(w: TalkAbout, question: string | null): boolean {
  const key = keyOf(w);
  const now = talks.get(key);
  if (!now?.said || (now.asking && !now.asking.problem) || (question === null && now.said.length > 0)) return false;
  const asking = { question: question ?? "", text: "", problem: null };
  put(key, { asking });
  const before = cleared;
  // The words were looked up again after their conversation was cleared: explained anew, without the old question.
  const startOver = () => {
    put(key, { said: [], asking: null });
    askAbout(w, null);
  };
  const onText = (piece: string) => {
    asking.text += piece;
    put(key, { asking: { ...asking } });
  };
  backend.aiExplain(w.lang, w.text, w.sentence, w.lookUp, question, onText).then(
    async (answer) => {
      const now = { question: question ?? "", answer };
      const said = cleared === before ? (talks.get(key)?.said ?? []) : await afterClearing(w);
      // It may not have been kept: shown all the same while the card is open.
      if (cleared === before) put(key, { said: [...said, now], asking: null });
      else if (!watching.has(key)) talks.delete(key);
      else if (said.length || question === null) put(key, { said: said.length ? said : [now], asking: null });
      else startOver();
      answers++;
      hearing.forEach((f) => f());
      if (question !== null) return;
      waiting.get(key)?.forEach((f) => f(answer));
      waiting.delete(key);
    },
    async (e) => {
      const said = cleared === before ? null : await afterClearing(w);
      if (said && !watching.has(key)) talks.delete(key);
      else if (said?.length === 0 && question !== null) startOver();
      else put(key, { ...(said && { said }), asking: watching.has(key) ? { ...asking, problem: aiProblem(e) } : null });
    },
  );
  return true;
}

/** Calls back with the explanation, at once if it's here. */
export function whenExplained(w: TalkAbout, tell: (explanation: string) => void) {
  const key = keyOf(w);
  const first = talks.get(key)?.said?.[0];
  if (first) return tell(first.answer);
  waiting.set(key, [...(waiting.get(key) ?? []), tell]);
}

let list: string[] = [];
let loading: Promise<void> | null = null;
const subscribers = new Set<(l: string[]) => void>();

function load(): Promise<void> {
  loading ??= backend.lookups().then(
    (l) => void (list = l),
    () => {},
  );
  return loading;
}

async function change(to: (l: string[]) => string[], keep: () => Promise<void>) {
  await load();
  list = to(list);
  subscribers.forEach((f) => f(list));
  await keep().catch(() => {});
}

/** Looked up now: to the top of the list. */
export const remember = (text: string) => change((l) => [text, ...l.filter((x) => x !== text)], () => backend.rememberLookup(text));

/** The conversations go too, except those about words in My words. */
export const clearLookups = () =>
  change(
    () => [],
    async () => {
      cleared++;
      await backend.clearLookups();
      // Read again when they're next needed. The one being answered goes on.
      for (const [key, t] of talks) if (!t.asking && !watching.has(key)) talks.delete(key);
    },
  );

/** Newest first; null until it is read. */
export function useLookups(): string[] | null {
  const [shown, setShown] = useState<string[] | null>(null);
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
