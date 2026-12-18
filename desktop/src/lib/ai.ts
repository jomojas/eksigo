// AI (DESIGN.md section 6, designs D16–D19): Eksigo AI and ChatGPT, which is in use, and setting them up.
// One state for the whole app, so Settings, the lookup card and the review always agree.

import { useEffect, useState } from "react";
import { signIn } from "./account";
import { backend, on, type AiProblem, type AiProvider, type AiStatus, type Provider, type SavedWord } from "./backend";
import { dayMonth } from "./format";
import { t } from "./i18n";

export type AiState = {
  /** undefined until read. */
  status: AiStatus | undefined;
  /** OpenAI's page is open in the browser. */
  waiting: boolean;
  error: string | null;
  /** The plan whose payment page is open in the browser. */
  buying: "month" | "year" | null;
  buyError: string | null;
};

let current: AiState = { status: undefined, waiting: false, error: null, buying: null, buyError: null };
const subscribers = new Set<(s: AiState) => void>();
let started = false;

function set(s: Partial<AiState>) {
  current = { ...current, ...s };
  subscribers.forEach((f) => f(current));
}

function start() {
  if (started) return;
  started = true;
  on("ai", (status) => set({ status }));
  const signedIn = (id: number | null) => {
    if (id === accountId) return;
    if (accountId !== undefined) cancelBuying(); // the last account's payment page
    accountId = id;
    // Eksigo was closed, or the account signed out, while the payment page was open.
    const b = buyingFor();
    if (id !== null && b?.account === id) askUntilPaid(++purchase, b.since + WAIT_MS);
  };
  on("account", (account) => {
    signedIn(account?.id ?? null);
    refresh();
  });
  backend.account().then((a) => {
    signedIn(a?.id ?? null);
    refresh();
  }, () => {});
  backend.aiStatus().then(
    (status) => {
      set({ status });
      refresh();
    },
    () => set({ status: { using: null, eksigo: null, chatgpt: null } }),
  );
  // It can also change elsewhere (used on another computer, bought in the browser): asked again on coming back.
  window.addEventListener("focus", () => {
    if (Date.now() - refreshedAt > 60_000) refresh();
  });
}

let refreshedAt = 0;

async function refresh(back = true) {
  refreshedAt = Date.now();
  await backend.aiRefresh(back).then(
    (status) => set({ status }),
    () => {},
  );
  if (accountId && buyingFor()?.account === accountId && current.status?.eksigo?.plan?.paid) {
    cancelBuying();
    // Not chosen this time: the next look at the account tries again.
    await chooseAi("eksigo").then(
      () => {
        forgetBuying();
        backend.refreshAccount().catch(() => {});
      },
      () => {},
    );
  }
}

/** Picks the AI to use. ChatGPT picked while Eksigo AI is used up or paused only fills in until it starts again. */
export async function chooseAi(provider: AiProvider) {
  set({ status: await backend.aiChoose(provider) });
}

/** *Continue*, after being told who gets the text; with a `provider`, signing in first. */
export async function startEksigo(provider?: Provider) {
  if (provider) {
    if (!(await signIn(provider))) return;
    await refresh();
  }
  await chooseAi("eksigo");
}

// ---- buying a plan

/** Counts payment pages: opening it again or cancelling ends the earlier wait. */
let purchase = 0;
/** The account signed in; undefined until read. */
let accountId: number | null | undefined;
/** The account a payment page was opened for, and when: Eksigo AI is the one in use as soon as it's paid, however late
 * that is heard, also after Eksigo was closed. */
const BUYING = "ai.buying";
function buyingFor(): { account: number; since: number } | null {
  const [account, since] = (localStorage.getItem(BUYING) ?? "").split("@").map(Number);
  return account && since ? { account, since } : null;
}
const forgetBuying = () => localStorage.removeItem(BUYING);
const ASK_EVERY_MS = 3000;
const WAIT_MS = 30 * 60_000;

/** Asks the server again and again whether it's paid; `refresh` ends it then. */
async function askUntilPaid(mine: number, until: number) {
  while (mine === purchase && Date.now() < until) {
    await new Promise((r) => setTimeout(r, ASK_EVERY_MS));
    if (mine === purchase) await refresh(false);
  }
}

/** Opens the payment page and keeps asking whether it's paid (`refresh` then starts Eksigo AI). */
export async function buyPlan(interval: "month" | "year") {
  const mine = ++purchase;
  set({ buying: interval, buyError: null });
  try {
    await backend.aiBuy(interval);
    if (mine === purchase && accountId) localStorage.setItem(BUYING, `${accountId}@${Date.now()}`);
    await askUntilPaid(mine, Date.now() + WAIT_MS);
    if (mine === purchase) set({ buying: null });
  } catch (e) {
    if (mine === purchase) set({ buying: null, buyError: String(e) });
    refresh(); // perhaps a plan was bought on another computer
  }
}

/** Stops waiting. The page in the browser can still be paid. */
export function cancelBuying() {
  purchase++;
  set({ buying: null });
}

export async function managePlan() {
  await backend.aiManagePlan();
  refreshedAt = 0; // what changes there shows as soon as they come back
}

/** The free trial or nothing so far, and a plan can be bought. */
export const canUpgrade = (s: AiStatus | undefined) => !!s?.eksigo?.prices && !s.eksigo.plan && s.eksigo.source === "trial" && s.eksigo.state !== "sign_in";

/** ChatGPT's limit was the problem, and it's over. */
export const limitOver = (p: AiProblem, s: AiStatus | undefined) => p.kind === "limit" && s?.using === "chatgpt" && !s.chatgpt?.limited;

/** Eksigo AI can't answer for now, and ChatGPT is there to fill in. */
export const chatGptCanFillIn = (s: AiStatus | undefined) =>
  s?.using === "eksigo" && (s.eksigo?.state === "used_up" || s.eksigo?.state === "paused") && !!s.chatgpt && !s.chatgpt.reconnect;

export function useAi(): AiState {
  const [state, setState] = useState(current);
  useEffect(() => {
    start();
    subscribers.add(setState);
    setState(current);
    return () => {
      subscribers.delete(setState);
    };
  }, []);
  return state;
}

/** Counts connections: only the latest one speaks (a replaced one comes back cancelled). */
let attempt = 0;

export async function connectChatGpt() {
  const mine = ++attempt;
  set({ waiting: true, error: null });
  try {
    const status = await backend.aiConnect();
    if (mine === attempt) set({ waiting: false, ...(status ? { status } : {}) });
  } catch (e) {
    if (mine === attempt) set({ waiting: false, error: String(e) });
  }
}

export function cancelConnect() {
  attempt++;
  set({ waiting: false });
  backend.aiCancel().catch(() => {});
}

export async function disconnectChatGpt() {
  set({ error: null });
  set({ status: await backend.aiDisconnect() });
}

/** One sentence for a problem that has no button of its own. */
export function problemText(p: AiProblem): string {
  switch (p.kind) {
    case "notSetUp":
      return t("AI isn't set up yet. Set it up in Settings › AI.");
    case "limit":
      return t("ChatGPT's limit is used up for now. Eksigo notices by itself when you can use it again.");
    case "reconnect":
      return t("ChatGPT needs connecting again, in Settings › AI.");
    case "monthUsedUp": {
      const at = current.status?.eksigo?.resetsAt;
      return at ? t("You've used this month's Eksigo AI. It starts again on {day}.", { day: dayMonth(at) }) : t("You've used this month's Eksigo AI.");
    }
    case "trialUsedUp":
      return current.status?.eksigo?.plan
        ? t("Your last payment didn't go through. Update your card to keep using your plan.")
        : t("You've used up the free trial of Eksigo AI.");
    case "paused":
      return t("Eksigo AI is paused for now. Try again later.");
    case "signIn":
      return t("Sign in again to use Eksigo AI.");
    default:
      return p.message ?? t("The AI couldn't answer. Try again.");
  }
}

export const SETTINGS_AI = "/settings?s=ai";
export const SETTINGS_PLANS = "/settings?s=ai&plans=1";

/** Picks the model (null: Eksigo picks a small one). */
export async function setModel(model: string | null) {
  set({ status: await backend.aiSetModel(model) });
}

const plain = (w: string) => w.replace(/’/g, "'").toLowerCase().replace(/[^\p{L}\p{N}']/gu, "");

/** Adds a word the AI named (a new word in *Why did I miss this?* or the episode review) to My words, with its
 * sentence: the dictionary's meaning when it has one, else the AI's; the AI's explanation goes with it. */
export async function saveWordFrom(
  lang: string,
  w: { itemId: number; idx: number; sentence: string; typed: string; text: string; meaning: string; explanation: string },
): Promise<SavedWord> {
  const words = w.sentence.split(/\s+/).filter(Boolean).map(plain);
  const want = w.text.split(/\s+/).filter(Boolean).map(plain);
  let from = words.findIndex((_, i) => want.length > 0 && want.every((x, k) => words[i + k] === x));
  if (from < 0) from = 0;
  const found = await backend.lookup(lang, w.text).catch(() => null);
  const entry = found?.whole ? found.entry : null;
  return backend.addWord({
    text: found?.query || w.text,
    headword: entry?.headword ?? "",
    ipa: entry?.ipa ?? "",
    meaning: entry?.meaning ?? w.meaning,
    note: "",
    explanation: w.explanation,
    itemId: w.itemId,
    idx: w.idx,
    from,
    to: Math.min(from + Math.max(want.length, 1) - 1, Math.max(words.length - 1, 0)),
    typed: w.typed,
  });
}
