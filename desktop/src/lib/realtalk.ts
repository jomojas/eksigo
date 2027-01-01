// Real Talk (DESIGN.md section 2, designs D26–D28): its pages, its shortcut, what the tray says, and saving what
// the feedback suggests to My words.

import { useSyncExternalStore } from "react";
import { backend, type SaidLine, type SavedWord } from "./backend";
import { t } from "./i18n";
import { markedPart, unmarked } from "./speak";

/** Starts and stops listening from any app (listening.rs registers it). Shown with `Kbd`. */
export const SHORTCUT = "Alt Shift Space";

export const conversationPath = (id: number) => `/real-talk/${id}`;

// Why it couldn't start. Kept here, not in the page: the shortcut may fail while another page is open.
let problem: string | null = null;
const watching = new Set<() => void>();

export function setProblem(error: string | null) {
  problem = error;
  watching.forEach((f) => f());
}

export const useProblem = () =>
  useSyncExternalStore(
    (f) => {
      watching.add(f);
      return () => watching.delete(f);
    },
    () => problem,
  );

/** "48 min", "2 h 40 min". */
export function length(ms: number): string {
  const m = Math.round(ms / 60_000);
  return m < 60 ? t("{n} min", { n: m }) : t("{h} h {m} min", { h: Math.floor(m / 60), m: m % 60 });
}

/** The texts of the tray menu and the notifications, which the Rust side draws (listening.rs, `Labels`). */
export function trayLabels(): Record<string, string> {
  return {
    listening: t("Real Talk · listening"),
    paused: t("Real Talk · paused"),
    englishSoFar: t("English so far: {n}"),
    stopsAt: t("Stops by itself at 3 hours"),
    start: t("Start listening"),
    stop: t("Stop"),
    pause: t("Pause"),
    resume: t("Resume"),
    open: t("Open Eksigo"),
    quit: t("Quit Eksigo"),
    saved: t("Conversation saved: {length}"),
    spoke: t("You spoke English for {n}. The feedback is on its way."),
    spokeLittle: t("You spoke very little English, so there is nothing to review."),
    spokeSoFar: t("You spoke English for {n} so far. The rest is still being written down."),
    longestTitle: t("Real Talk stopped at 3 hours"),
    longestBody: t("Conversation saved: {length}. Press the shortcut to start a new one."),
    microphoneTitle: t("Real Talk can't hear you"),
    microphoneSilent: t("Check that the microphone is allowed for Eksigo and not muted."),
    couldNotSave: t("The recording couldn't be saved. Check the space on this computer."),
    hours: t("{h} h {m} min"),
    minutes: t("{n} min"),
  };
}

/** The sentences there is something to learn from, the most helpful first. */
export const mostHelpfulFirst = (lines: SaidLine[]) =>
  lines
    .filter((l) => l.better || l.mistakes.length > 0)
    .sort((a, b) => b.help - a.help || b.mistakes.length - a.mistakes.length || a.atMs - b.atMs);

/** The words of a sentence's better version worth learning. */
export const worthLearning = (l: SaidLine) => l.phrase || markedPart(l.better);

/** Adds them to My words, with the better sentence as their example. The dictionary's meaning when it has one,
 * else the AI's. */
export async function saveSaid(lang: string, conversationId: number, l: SaidLine): Promise<SavedWord> {
  const text = worthLearning(l);
  const found = await backend.lookup(lang, text).catch(() => null);
  const entry = found?.whole ? found.entry : null;
  return backend.addSaidWord({
    text,
    headword: entry?.headword ?? "",
    ipa: entry?.ipa ?? "",
    meaning: entry?.meaning || (l.phrase ? l.meaning : ""),
    explanation: [...l.mistakes.map((m) => m.why), l.note].filter(Boolean).join(" "),
    conversationId,
    sentence: unmarked(l.better),
  });
}
