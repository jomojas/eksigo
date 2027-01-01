// The one place the interface talks to the Rust core. In a plain browser (the preview pane, `npm run dev`)
// there is no Rust side, so each call falls back to sample data (sample.ts) and the screens still work.

import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { sample } from "./sample";
import { t } from "./i18n";

export const inApp = isTauri();

export type AppInfo = {
  version: string;
  os: string; // "macos" | "windows" | "linux" | "browser"
  dataDir: string;
  schemaVersion: number;
  whisperBackend: string; // "Metal" | "CPU" | "—"
};

export type TranscriptState = "none" | "queued" | "model" | "running" | "done" | "failed";

export type TranscriptStatus = {
  itemId: number;
  title: string;
  state: TranscriptState;
  doneMs: number;
  durationMs: number | null;
  sentences: number;
  error: string | null;
};

export type Sentence = { idx: number; startMs: number; endMs: number; text: string };

export type ModelInfo = { id: string; name: string; bytes: number; installed: boolean; available: boolean; path: string };
/** The phrase translation model this computer gets (Rust: translate.rs). */
export type TranslationModel = { id: string; name: string; bytes: number; installed: boolean; downloading: boolean };
/** `text` null: nothing to translate into (meanings in English). `missing`: the model isn't here yet. */
export type Translation = { text: string | null; missing: boolean };
export const isTranslationModel = (id: string) => id === "hy-mt-1.5" || id === "qwen-2.5";
/** The model that writes spoken questions down (Rust: models.rs, `QUESTIONS`). */
export const QUESTIONS_MODEL = "small";
/** The one that takes over from it on fast computers (`QUESTIONS_BETTER`). */
export const BETTER_QUESTIONS_MODEL = "large-v3";
export type ModelProgress = { id: string; received: number; total: number; state: "downloading" | "done" | "failed" | "cancelled"; error: string | null };

/** The optional account (account.rs). `provider`: "apple", "google", or "dev" for a development sign-in. */
export type Account = { id: number; name: string | null; email: string | null; plan: "free" | "premium"; provider: string };
/** Sync with the account (sync.rs, design D20). `last`: unix ms of the last sync that worked. `first`: never synced
 * with this account yet. The counts are this computer's. */
export type SyncStatus = {
  state: "off" | "syncing" | "synced" | "failed";
  last: number | null;
  error: string | null;
  first: boolean;
  words: number;
  days: number;
  episodes: number;
};
/** An episode heard on the phone, for Today. Times: `listenedAt` unix ms, positions in seconds. */
export type Heard = {
  audioUrl: string;
  feedUrl: string | null;
  guid: string | null;
  title: string;
  show: string;
  artworkUrl: string | null;
  durationS: number | null;
  positionS: number | null;
  finished: boolean;
  listenedAt: number;
  practised: boolean;
};
export type Provider = "apple" | "google";

export type AiProvider = "eksigo" | "chatgpt";

/** AI (ai.rs): Eksigo AI, and ChatGPT (Plus or Pro) through the browser. `using`: what every AI feature uses. */
export type AiStatus = {
  using: AiProvider | null;
  /** Null: not offered to this account. `agreed`: told who gets the text, and continued. `sign_in`: signed out, and it
   * could be tried. `resetsAt`: when the plan's next month starts. `prices`: in cents; null when it can't be bought.
   * `plan`: bought; `paid` false: its last payment didn't go through. `renews` false: cancelled, ends on `until`. */
  eksigo: {
    agreed: boolean;
    source: "plan" | "trial";
    state: "ready" | "used_up" | "paused" | "sign_in";
    usedPercent: number;
    resetsAt: string | null;
    plan: { interval: "month" | "year"; until: string; renews: boolean; paid: boolean } | null;
    prices: { currency: string; month: number; year: number } | null;
  } | null;
  /** `model`: in use, once known; `chosen`: picked by the learner rather than by Eksigo. */
  chatgpt: { email: string | null; plan: string | null; limited: boolean; reconnect: boolean; model: string | null; chosen: boolean } | null;
};
/** Why an AI request gave no answer. `notSetUp`: no AI is; `limit`, `reconnect`: ChatGPT's limit, its
 * sign-in ended; `monthUsedUp`, `trialUsedUp`, `paused`, `signIn`: Eksigo AI's. */
export type AiProblem = {
  kind: "notSetUp" | "limit" | "reconnect" | "monthUsedUp" | "trialUsedUp" | "paused" | "signIn" | "failed";
  message?: string;
};
/** Why a mistake happened (ai.rs REASONS): the same five for a sentence and for the episode review. */
export type Reason = "newWord" | "soundsDifferent" | "didntCatch" | "spelling" | "guessed";
/** `meaning`: for a new word only. */
export type WhyItem = { reason: Reason; original: string; typed: string; said: string; meaning: string; why: string };
export type Why = { items: WhyItem[] };
/** One question about a sentence: `why` answers *Why did I miss this?*, `answer` the rest. */
export type AiMessage = { id: number; question: string; why: Why | null; answer: string };
/** An earlier question about selected words and its answer (the first explanation has no question). */
export type Exchange = { question: string; answer: string };
/** A conversation about a word in My words; `sentence` is empty when the words were typed on Look up. */
export type WordTalk = { lang: string; text: string; sentence: string; said: Exchange[] };
/** A piece of a text; `hit`: it was searched for. */
export type Piece = { text: string; hit: boolean };
/** Found by the search on Look up. `at`: the exchange that has it (0: the explanation). `excerpt`: that part of it, empty
 * when the words themselves have it. `sentence`: the words were clicked in it, not typed. */
export type FoundTalk = { text: string; sentence: string; at: number; title: Piece[]; excerpt: Piece[] };
export type AiModel = { slug: string; name: string; small: boolean };
/** `sentences`: numbers as shown, from 1. `words`: a few of the missed words; for new words, the ones to learn. */
export type ReviewPattern = { reason: Reason; title?: string; count: number; words: string[]; explanation: string; sentences: number[] };
export type EpisodeReview = { summary: string; patterns: ReviewPattern[]; next: string };
export const MANAGE_USAGE = "https://chatgpt.com/settings/usage";

/** An AI command's failure as a problem to show (Rust sends `{kind, message}`; anything else is a plain failure). */
export function aiProblem(e: unknown): AiProblem {
  if (e && typeof e === "object" && "kind" in e) return e as AiProblem;
  return { kind: "failed", message: String(e) };
}

// ---------- Speak (speak.rs) ----------

/** A part of an episode, by topic. `heard`: "dictation" or "listen" when some of it was heard; null: not heard yet. */
export type SpeakPart = {
  part: number;
  first: number;
  last: number;
  startMs: number;
  endMs: number;
  title: string;
  heard: "dictation" | "listen" | null;
  heardAt: number | null;
  tries: number;
  lastTryAt: number | null;
  /** The last recording hasn't been submitted. */
  unsent: boolean;
  expressions: number;
};
/** `adsMs`: where each ad marked in dictation starts (left out). Seconds spoken: this episode, and today. */
export type SpeakParts = { parts: SpeakPart[]; adsMs: number[]; spokenSeconds: number; spokenToday: number };
/** A suggested expression: from the episode (its sentence, to play as said) or also natural (the AI's example). */
export type SpeakExpression = { text: string; meaning: string; fromEpisode: boolean; idx: number | null; sentence: string; startMs: number; endMs: number };
/** `said` and `fix` mark the wrong and the changed words in ⟦ ⟧. `atMs`: where it is in the recording. */
export type SpeakFix = { said: string; fix: string; why: string; atMs: number | null; endMs: number | null };
export type SpeakUse = "well" | "notQuite" | "notUsed";
export type SpeakUsed = { text: string; use: SpeakUse; quote: string; atMs: number | null; endMs: number | null };
export type SpeakFeedback = {
  summary: string;
  improved: string;
  grammar: SpeakFix[];
  natural: SpeakFix[];
  expressions: SpeakUsed[];
  leftOut: { point: string; sentence: number; ms: number | null }[];
  /** The suggested expressions in ⟦ ⟧. */
  revised: string;
};
/** A recording of a part. `state`: "recorded" (not submitted), "written" (written down, feedback still to ask:
 * Submit later) or "done". */
export type SpeakTry = {
  id: number;
  itemId: number;
  part: number;
  n: number;
  recordedAt: number;
  ms: number;
  path: string | null;
  state: "recorded" | "written" | "done";
  text: string | null;
  feedback: SpeakFeedback | null;
  submittedAt: number | null;
  expressions: SpeakExpression[] | null;
};
/** The recording under way, about ten times a second. `silent`: nothing at all comes from the microphone. */
/** `failed`: what is said can't be saved any more (a full disk), and the microphone is off. */
export type RecordingStatus = { ms: number; level: number; paused: boolean; silent: boolean; failed: boolean };

/** A show in search results, charts or recommendations. */
export type Listing = {
  appleId: string | null;
  title: string;
  author: string;
  feedUrl: string | null;
  artworkUrl: string | null;
  note: string | null;
};

export type Show = {
  id: number;
  feedUrl: string;
  appleId: string | null;
  title: string;
  author: string;
  description: string;
  artworkUrl: string | null;
  subscribed: boolean;
  refreshedAt: number | null;
  episodeCount: number;
  newCount: number;
};

export type Episode = {
  id: number;
  showId: number;
  title: string;
  publishedAt: number | null; // Unix seconds
  durationS: number | null;
  audioUrl: string;
  audioBytes: number | null;
  description: string;
  artworkUrl: string | null;
  itemId: number | null;
  itemState: ItemState | null;
  practice?: Practice | null;
};

/** Today's "New from your shows": an episode with its show's title. */
export type NewEpisode = Episode & { showTitle: string };

export type ItemState = "downloading" | "ready" | "failed" | "missing";

export type Item = {
  id: number;
  episodeId: number | null;
  showId: number | null;
  title: string;
  source: string;
  ownFile: boolean;
  path: string | null;
  bytes: number | null;
  durationS: number | null;
  state: ItemState;
  error: string | null;
  addedAt: number;
  lastPractisedAt: number | null;
  artworkUrl: string | null;
  transcriptState: TranscriptState;
  transcriptDoneMs: number;
  /** Where Listen or Watch was left; 0 to start from the beginning. */
  listenMs: number;
  /** The transcript came from a subtitles file beside the video, not from Whisper. */
  transcriptFromSubtitles?: boolean;
  practice?: Practice | null;
};

// ---------- dictation ----------

export type Mark = "correct" | "spelling" | "wrong" | "missing" | "extra" | "gap" | "ignored";
export type Marked = { text: string; mark: Mark };
export type Comparison = { original: Marked[]; typed: Marked[]; credit: number; total: number; spelling: number };

export type Attempt = {
  id: number;
  itemId: number;
  startedAt: number;
  updatedAt: number;
  finishedAt: number | null;
  /** The sentence to carry on from. */
  position: number;
  seconds: number;
};

export type AnswerKind = "typed" | "known" | "ad";
export type Answer = {
  idx: number;
  kind: AnswerKind;
  original: string;
  typed: string;
  plays: number;
  credit: number;
  total: number;
  spelling: number;
  comparison: Comparison | null;
};

/** A sentence to hear again: one with mistakes in the latest attempt at an episode, as chosen for the phone. */
export type MissedSentence = {
  itemId: number;
  attemptId: number;
  title: string;
  source: string;
  artworkUrl: string | null;
  /** The audio on this computer. */
  path: string;
  startMs: number;
  endMs: number;
  answeredAt: number;
  answer: Answer;
};

/** An attempt, its answers, the sentences flagged for the review, and those that go to the phone (null when this
 * attempt's can't: an older attempt, or the learner's own file). */
export type Session = { attempt: Attempt; answers: Answer[]; flagged: number[]; toPhone?: number[] | null };

export type Summary = {
  attempt: Attempt;
  done: number;
  known: number;
  withMistakes: number;
  ads: number;
  /** Sentences flagged for the review. */
  flagged: number;
  credit: number;
  total: number;
  spelling: number;
  accuracy: number | null;
  sentences: number;
  transcriptDone: boolean;
};

// ---------- dictionary and My words ----------

export type Entry = { headword: string; ipa: string; meaning: string; definition: string };
export type WordLine = { text: string; entry: Entry | null };
/** A selection looked up: the whole phrase, or the longest phrase inside it, and each word on its own. */
export type Lookup = { query: string; entry: Entry | null; whole: boolean; words: WordLine[]; source: string };

/** One language's dictionary: what the server offers and what's on this computer (Settings › Dictionaries). */
export type DictInfo = {
  lang: string;
  source: string;
  /** Packed download size; 0 when the server couldn't be asked. */
  downloadBytes: number;
  latestVersion: number | null;
  installedVersion: number | null;
  installedBytes: number;
};
export type DictionaryList = { dictionaries: DictInfo[]; offline: boolean };

/** What Eksigo keeps on this computer (Settings › Storage). */
export type StorageUsage = {
  dataDir: string;
  episodes: number;
  episodesBytes: number;
  ownFiles: number;
  ownFilesBytes: number;
  modelsBytes: number;
  dictionariesBytes: number;
  databaseBytes: number;
};

export type WordContext = {
  itemId: number | null;
  itemTitle: string | null;
  path: string | null;
  idx: number;
  sentence: string;
  typed: string;
  /** The saved words in the audio. */
  startMs: number;
  endMs: number;
  /** The whole sentence in the audio. */
  sentenceStartMs: number;
  sentenceEndMs: number;
  addedAt: number;
  /** The sentence is from a Real Talk conversation, so it has no episode and no audio. */
  realTalk?: boolean;
  /** The words were typed on Look up: the learner's own line, an AI example, or the word itself. No audio either. */
  lookedUp?: boolean;
  /** The sentence is from an AI answer about the episode's sentence: no audio has it (`path` is null). */
  fromAi?: boolean;
};
export type Level = "new" | "learning" | "familiar" | "known";
export type SavedWord = {
  id: number;
  text: string;
  headword: string;
  ipa: string;
  meaning: string;
  note: string;
  /** What it meant in its sentence, from the AI; empty without. */
  explanation: string;
  addedAt: number;
  level: Level;
  /** When it next comes up for practice; null while new. */
  dueAt: number | null;
  /** Times practised. */
  reviews: number;
  contexts: WordContext[];
};

/** A Real Talk conversation (realtalk.rs, design D26). `processing` and `asking` are *Getting it ready*; `doneMs` is
 * how much of it has been written down. Times: `startedAt` unix seconds, the rest ms. */
export type Conversation = {
  id: number;
  startedAt: number;
  ms: number;
  englishMs: number;
  doneMs: number;
  state: "listening" | "processing" | "asking" | "waiting" | "done" | "short";
  title: string;
  error: string | null;
};
/** The one being listened to now. `englishMs` runs a piece behind. */
/** `reviewed`: the sentences the AI has been through while listening goes on. */
export type RealTalkNow = { conversationId: number; ms: number; englishMs: number; reviewed: number; paused: boolean; silent: boolean };
export type RealTalkPage = {
  conversations: Conversation[];
  listening: RealTalkNow | null;
  /** The first screen has been through: the microphone is allowed. */
  setUp: boolean;
  modelsReady: boolean;
  downloading: boolean;
  downloadError: string | null;
  /** Another app holds the shortcut. */
  shortcutTaken: boolean;
  weekConversations: number;
  weekEnglishMs: number;
  /** Audio that should be gone couldn't be deleted yet. */
  audioStuck: boolean;
};
export type RealTalkHabit = { word: string; opener: boolean; count: number; alternatives: string[]; note: string };
/** The conversation as a whole. */
export type RealTalkFeedback = { title: string; summary: string; focus: string; sinceLast: string; habits: RealTalkHabit[] };
/** One sentence the learner said, with its review: `said` marks the wrong words with ⟦ ⟧, `better` what changed.
 * Reviewed without mistakes and `better`, it was said well. */
export type SaidLine = {
  atMs: number;
  said: string;
  reviewed: boolean;
  mistakes: { wrong: string; right: string; why: string }[];
  better: string;
  note: string;
  phrase: string;
  /** What `phrase` means; empty in older reviews. */
  meaning: string;
  /** How much its correction helps: higher is better (realtalk_feedback.rs). */
  help: number;
};
export type ConversationDetail = Conversation & {
  feedback: RealTalkFeedback | null;
  lines: SaidLine[];
  /** Some of its audio is still on this computer. */
  audioLeft: boolean;
};
/** A word or expression from a conversation's feedback, for My words. */
export type SaidWord = { text: string; headword: string; ipa: string; meaning: string; explanation: string; conversationId: number; sentence: string };

/** A word or phrase typed on Look up. `sentence`: one with the words in it, or empty. */
export type LookedUpWord = { text: string; headword: string; ipa: string; meaning: string; note: string; explanation: string; sentence: string };

/** Words due now, and new ones that may start today (at most 10 a day). */
export type PracticeCounts = { due: number; new: number; total: number };
/** The last seven days, today last, with seconds practised; the streak; new words started this week. */
export type Progress = {
  streak: number;
  bestStreak: number;
  weekSeconds: number;
  monthAccuracy: number | null;
  lastMonthAccuracy: number | null;
  wordsKnown: number;
  wordsTotal: number;
  /** The first day of the year grid, a Monday. */
  from: string;
  yearSeconds: number;
  days: { day: string; seconds: number }[];
  weeks: { start: string; accuracy: number | null; sentences: number }[];
  /** The kinds of words missed most in dictation, the last 90 days. */
  mishear: Mishear;
};
export type MishearKind = "stretch" | "linked" | "small" | "endings" | "numbers" | "names" | "spelling" | "other";
export type Mishear = {
  sentences: number;
  missed: number;
  /** Most missed kind first. */
  kinds: { kind: MishearKind; count: number; examples: string[] }[];
  /** Words missed more than once, most first. */
  words: { word: string; count: number }[];
};
export type Week = { days: { day: string; seconds: number }[]; streak: number; wordsStarted: number };
export type PracticeMode = "type" | "recall" | "pick";
/** One word to practise, in one of the sentences it was saved from. */
export type PracticeItem = {
  word: SavedWord;
  context: WordContext;
  /** The sentence split around the word; null when the word isn't found in it. */
  gap: [string, string, string] | null;
  /** The note, else the dictionary's first meaning. */
  answer: string;
  /** Four meanings for Pick the meaning; empty with fewer than four saved words. */
  choices: string[];
  /** Seconds until it comes back for Again, Hard, Good, Easy. */
  next: [number, number, number, number];
};
export type Graded = { level: Level; dueAt: number };
export type GradeArgs = {
  wordId: number;
  itemId: number | null;
  idx: number;
  mode: PracticeMode;
  grade: 1 | 2 | 3 | 4;
  correct: boolean | null;
  typed: string;
  seconds: number;
};
export type NewWord = {
  text: string;
  headword: string;
  ipa: string;
  meaning: string;
  note: string;
  /** What it means in this sentence, from the AI; empty without. */
  explanation?: string;
  itemId: number;
  idx: number;
  /** The selected written words of the sentence, from..=to. */
  from: number;
  to: number;
  typed: string;
  /** The sentence of an AI answer the word was picked from, kept as its example instead of the episode's. */
  aiSentence?: string;
};

/** The latest dictation of an item, for the Practice column. */
export type Practice = {
  attemptId: number;
  position: number;
  /** Sentences answered (typed or known). */
  done: number;
  sentences: number;
  transcriptDone: boolean;
  finished: boolean;
  accuracy: number | null;
};

export type InProgress = {
  itemId: number;
  attemptId: number;
  title: string;
  source: string;
  artworkUrl: string | null;
  position: number;
  done: number;
  sentences: number;
  transcriptDone: boolean;
  updatedAt: number;
  /** One of the learner's own files that was moved or deleted. */
  missing: boolean;
};

export type ShowPage = { show: Show; episodes: Episode[] };
export type EpisodePage = { episode: Episode; show: Show; item: Item | null };
export type LibraryPage = { items: Item[]; downloadsBytes: number };
export type Added = { ids: number[]; skipped: [path: string, reason: string][] };

export type DownloadProgress = { itemId: number; received: number; total: number | null };
export type PlaybackEvent = { id: number; playing: boolean; positionMs: number; error: string | null };

export const AUDIO_EXTENSIONS = ["mp3", "m4a", "mp4", "m4v", "mov", "aac", "wav", "flac", "ogg", "oga"];

const browserOs = () => (navigator.userAgent.includes("Mac") ? "macos" : navigator.userAgent.includes("Windows") ? "windows" : "linux");

function localGet(key: string): string | null {
  try {
    return localStorage.getItem(`eksigo.${key}`);
  } catch {
    return null;
  }
}

function localSet(key: string, value: string) {
  try {
    localStorage.setItem(`eksigo.${key}`, value);
  } catch {
    /* storage can be unavailable in private windows; settings then last for this visit only */
  }
}

/** Calls the Rust command in the app, or the sample stand-in in a browser. */
/** Pieces of an answer as it's written: a channel in the app (the preview pretends without one). */
function pieces(onText: (t: string) => void): Channel<string> | null {
  if (!inApp) return null;
  const c = new Channel<string>();
  c.onmessage = onText;
  return c;
}

function call<T>(command: string, args: Record<string, unknown>, fallback: () => T | Promise<T>): Promise<T> {
  if (inApp) return invoke<T>(command, args).catch((e: unknown) => Promise.reject(translated(e)));
  return Promise.resolve().then(fallback);
}

/** An error from the Rust side, in the language in use when it's one of the fixed messages. */
function translated(e: unknown): unknown {
  if (typeof e === "string") return t(e);
  if (e && typeof e === "object" && "message" in e && typeof (e as { message: unknown }).message === "string")
    return { ...e, message: t((e as { message: string }).message) };
  return e;
}

export const backend = {
  appInfo: () =>
    call<AppInfo>("app_info", {}, () => ({ version: "0.1.0", os: browserOs(), dataDir: "(browser preview)", schemaVersion: 0, whisperBackend: "—" })),

  getSetting: async (key: string) => (await call<string | null>("get_setting", { key }, () => localGet(key))) ?? null,
  setSetting: (key: string, value: string) => call<void>("set_setting", { key, value }, () => localSet(key, value)),

  // Speech models and transcripts
  models: () => call<ModelInfo[]>("models_list", {}, () => sample.models()),
  downloadModel: () => call<void>("model_download", {}, () => sample.downloadModel()),
  cancelModel: () => call<void>("model_cancel", {}, () => undefined),
  deleteModel: (id: string) => call<void>("model_delete", { id }, () => sample.deleteModel()),
  // The account. `signIn` resolves once the browser comes back: null when cancelled.
  account: () => call<Account | null>("account_get", {}, () => sample.account()),
  refreshAccount: () => call<Account | null>("account_refresh", {}, () => sample.account()),
  signIn: (provider: Provider) => call<Account | null>("account_sign_in", { provider }, () => sample.signIn(provider)),
  cancelSignIn: () => call<void>("account_cancel", {}, () => sample.cancelSignIn()),
  openSignInAgain: () => call<void>("account_open_again", {}, () => undefined),
  signOut: () => call<void>("account_sign_out", {}, () => sample.signOut()),
  deleteAccount: () => call<void>("account_delete", {}, () => sample.signOut()),

  // Sync. It runs by itself; `syncNow` is the button.
  syncStatus: () => call<SyncStatus>("sync_status", {}, () => sample.syncStatus()),
  syncNow: () => call<SyncStatus>("sync_now", {}, () => sample.syncNow()),
  heard: () => call<Heard[]>("sync_heard", {}, () => sample.heard()),
  /** The Library's episode for something heard on the phone (its show's feed is read if needed). */
  heardEpisode: (h: Heard) => call<number>("sync_episode", { audioUrl: h.audioUrl, feedUrl: h.feedUrl, guid: h.guid }, () => sample.heardEpisode()),

  // AI. `aiConnect` resolves once the browser comes back: null when cancelled. Failures of the requests below
  // are AiProblem objects (see aiProblem).
  aiStatus: () => call<AiStatus>("ai_status", {}, () => sample.aiStatus()),
  aiConnect: () => call<AiStatus | null>("ai_connect", {}, () => sample.aiConnect()),
  aiCancel: () => call<void>("ai_cancel", {}, () => sample.aiCancel()),
  aiOpenAgain: () => call<void>("ai_open_again", {}, () => undefined),
  /** Asks the server whether this account can use Eksigo AI, and how much is used. `back`: the learner came back
   * to Eksigo (ChatGPT's limit is checked then too). */
  aiRefresh: (back = true) => call<AiStatus>("ai_refresh", { back }, () => sample.aiStatus()),
  /** For Eksigo AI, only once the learner was told who gets the text and continued. */
  aiChoose: (provider: AiProvider) => call<AiStatus>("ai_choose", { provider }, () => sample.aiChoose(provider)),
  /** Opens Stripe's payment page, or the page to manage the plan, in the browser. */
  aiBuy: (interval: "month" | "year") => call<void>("ai_buy", { interval }, () => sample.aiBuy(interval)),
  aiManagePlan: () => call<void>("ai_manage_plan", {}, () => undefined),
  aiDisconnect: () => call<AiStatus>("ai_disconnect", {}, () => sample.aiDisconnect()),
  aiModels: () => call<AiModel[]>("ai_models", {}, () => sample.aiModels()),
  /** null: Eksigo picks a small model. */
  aiSetModel: (model: string | null) => call<AiStatus>("ai_set_model", { model }, () => sample.aiSetModel(model)),
  /** What words mean in their sentence (empty: typed on Look up), or (`question`) a question about them. The answer is
   * kept with the conversation, which goes along with the next question. */
  aiExplain: (lang: string, text: string, sentence: string, lookUp: boolean, question: string | null, onText: (t: string) => void) =>
    call<string>("ai_explain", { lang, text, sentence, lookUp, question, onText: pieces(onText) }, () => sample.aiExplain(lang, text, sentence, lookUp, question, onText)),
  wordsTalk: (lang: string, text: string, sentence: string) => call<Exchange[]>("words_talk", { lang, text, sentence }, () => sample.wordsTalk(lang, text, sentence)),
  /** Every conversation about a word in My words. */
  wordTalks: (text: string) => call<WordTalk[]>("word_talks", { text }, () => sample.wordTalks(text)),
  /** What was typed on Look up, newest first. */
  lookups: () => call<string[]>("lookups_list", {}, () => sample.lookups()),
  rememberLookup: (text: string) => call<void>("lookups_remember", { text }, () => sample.rememberLookup(text)),
  searchLookups: (lang: string, query: string) => call<FoundTalk[]>("lookups_search", { lang, query }, () => sample.searchLookups(lang, query)),
  clearLookups: () => call<void>("lookups_clear", {}, () => sample.clearLookups()),
  /** The conversation about one sentence; `attemptId` null on Listen. */
  aiThread: (itemId: number, attemptId: number | null, idx: number) => call<AiMessage[]>("ai_thread", { itemId, attemptId, idx }, () => sample.aiThread(itemId, attemptId, idx)),
  aiAsked: (itemId: number, attemptId: number | null) => call<number[]>("ai_asked", { itemId, attemptId }, () => sample.aiAsked(itemId, attemptId)),
  /** `why`: the *Why did I miss this?* chip, answered by reason (not in pieces). */
  aiAsk: (lang: string, itemId: number, attemptId: number | null, idx: number, question: string, why: boolean, onText: (t: string) => void) =>
    call<AiMessage>("ai_ask", { lang, itemId, attemptId, idx, question, why, onText: pieces(onText) }, () => sample.aiAsk(itemId, attemptId, idx, question, why, onText)),
  aiReview: (lang: string, attemptId: number) => call<EpisodeReview | null>("ai_review", { lang, attemptId }, () => sample.aiReview()),
  manageUsage: () => (inApp ? openUrl(MANAGE_USAGE) : Promise.resolve(void window.open(MANAGE_USAGE, "_blank"))),

  // Speak. Failures of `speakSplit`, `speakExpressions` and `speakFeedback` are AiProblem objects.
  speakParts: (itemId: number) => call<SpeakParts>("speak_parts", { itemId }, () => sample.speakParts(itemId)),
  speakSplit: (itemId: number) => call<SpeakParts>("speak_split", { itemId }, () => sample.speakSplit(itemId)),
  speakExpressions: (lang: string, itemId: number, part: number) =>
    call<SpeakExpression[]>("speak_expressions", { lang, itemId, part }, () => sample.speakExpressions(part)),
  // A question spoken to the AI, or words to look up: `voiceStop` gives what was said ("" for nothing), written down
  // on this computer. `about`: what the question is about; null for words to look up.
  // `voiceReady` gives the question's number, or null when the speech model has to be downloaded first.
  voiceReady: () => call<number | null>("voice_ready", {}, () => sample.voiceReady()),
  /** `id`: which wait for the download this is, to stop that one. */
  voicePrepare: (id: number) => call<void>("voice_prepare", { id }, () => sample.voicePrepare()),
  voicePrepareCancel: (id: number) => call<void>("voice_prepare_cancel", { id }, () => sample.voicePrepareCancel()),
  voiceStart: (id: number) => call<void>("voice_start", { id }, () => sample.voiceStart()),
  voiceStop: (id: number, lang: string, about: string | null) => call<string>("voice_stop", { id, lang, about }, () => sample.voiceStop(about)),
  voiceCancel: (id: number) => call<void>("voice_cancel", { id }, () => sample.voiceCancel()),

  recordStart: (itemId: number, part: number, expressions: SpeakExpression[] | null) =>
    call<void>("speak_record_start", { itemId, part, expressions }, () => sample.recordStart(itemId, part, expressions)),
  recordPause: (paused: boolean) => call<void>("speak_record_pause", { paused }, () => sample.recordPause(paused)),
  recordStop: () => call<SpeakTry>("speak_record_stop", {}, () => sample.recordStop()),
  recordCancel: () => call<void>("speak_record_cancel", {}, () => sample.recordCancel()),
  speakTries: (itemId: number, part: number) => call<SpeakTry[]>("speak_tries", { itemId, part }, () => sample.speakTries(itemId, part)),
  speakTry: (id: number) => call<SpeakTry>("speak_try", { id }, () => sample.speakTry(id)),
  speakDiscard: (id: number) => call<void>("speak_discard", { id }, () => sample.speakDiscard(id)),
  /** Submit, first step: the recording written down word for word on this computer. */
  speakWriteDown: (id: number) => call<SpeakTry>("speak_write_down", { id }, () => sample.speakWriteDown(id)),
  /** Submit, second step: only the text goes to the AI. */
  speakFeedback: (lang: string, id: number) => call<SpeakTry>("speak_feedback", { lang, id }, () => sample.speakFeedback(id)),
  speakWaveform: (id: number, bars: number) => call<number[]>("speak_waveform", { id, bars }, () => sample.speakWaveform(bars)),

  translationModel: () => call<TranslationModel>("translation_model", {}, () => sample.translationModel()),
  downloadTranslation: () => call<void>("translation_download", {}, () => sample.downloadTranslation()),
  /** `sentence`: the words are read in this one (an AI answer's) rather than the episode's. */
  translate: (lang: string, itemId: number, idx: number, text: string, sentence?: string) =>
    call<Translation>("phrase_translate", { lang, itemId, idx, text, sentence: sentence ?? null }, () => sample.translate(text)),
  transcribe: (itemId: number) => call<void>("transcribe", { itemId }, () => sample.transcribe(itemId)),
  cancelTranscript: (itemId: number) => call<void>("transcribe_cancel", { itemId }, () => undefined),
  transcriptStatus: (itemId: number) => call<TranscriptStatus>("transcript_status", { itemId }, () => sample.transcriptStatus(itemId)),
  sentences: (itemId: number) => call<Sentence[]>("transcript_sentences", { itemId }, () => sample.sentences(itemId)),

  // Podcasts
  forLearners: () => call<Listing[]>("podcasts_for_learners", {}, () => sample.learners),
  search: (term: string, country: string) => call<Listing[]>("podcasts_search", { term, country }, () => sample.search(term)),
  chart: (country: string, genre: number | null) => call<Listing[]>("podcasts_chart", { country, genre }, () => sample.chart(genre)),
  openListing: (listing: Listing) => call<number>("show_open", { listing }, () => sample.openListing(listing)),
  addFeed: (url: string) => call<number>("show_add_feed", { url }, () => sample.addFeed(url)),
  getShow: (id: number) => call<ShowPage>("show_get", { id }, () => sample.showPage(id)),
  refreshShow: (id: number) => call<ShowPage>("show_refresh", { id }, () => sample.showPage(id)),
  subscribe: (id: number, on: boolean) => call<void>("show_subscribe", { id, on }, () => sample.subscribe(id, on)),
  subscribed: () => call<Show[]>("shows_subscribed", {}, () => sample.subscribed()),
  newEpisodes: (refresh: boolean) => call<NewEpisode[]>("shows_new_episodes", { refresh }, () => sample.newEpisodes()),
  getEpisode: (id: number) => call<EpisodePage>("episode_get", { id }, () => sample.episodePage(id)),
  download: (id: number) => call<number>("episode_download", { id }, () => sample.download(id)),
  cancelDownload: (itemId: number) => call<boolean>("download_cancel", { itemId }, () => sample.cancel(itemId)),

  // The Library
  library: () => call<LibraryPage>("library_items", {}, () => sample.library()),
  item: (id: number) => call<Item>("library_item", { id }, () => sample.item(id)),
  /** Allows the window to play one of the learner's own videos; returns its path. */
  // The sample has no film to play, only the video's picture.
  videoOpen: (id: number) => call<string>("video_open", { id }, () => Promise.reject(new Error(`No video to play for ${id} in the sample.`))),
  /** The cover picture stored in a video file, as a data URL, or null. */
  videoCover: (id: number) => call<string | null>("video_cover", { id }, () => null),
  saveThumbnail: (id: number, dataUrl: string) => call<void>("video_thumbnail_save", { id, dataUrl }, () => sample.saveThumbnail(id, dataUrl)),
  saveListenPosition: (id: number, ms: number) => call<void>("listen_position_save", { id, ms: Math.round(ms) }, () => sample.saveListenPosition(id, ms)),
  addFiles: (paths: string[]) => call<Added>("library_add_files", { paths }, () => ({ ids: [], skipped: [] })),
  remove: (id: number) => call<void>("library_remove", { id }, () => sample.remove(id)),
  /** Looks for moved own files (same name and size) and reconnects them; how many were found. */
  findMoved: () => call<number>("library_find_moved", {}, () => 0),
  /** Points a moved own file's item at where the file is now; it must be the same length. */
  relink: (id: number, path: string) => call<Item>("library_relink", { id, path }, () => sample.item(id)),

  // Dictation
  startDictation: (itemId: number, again = false) => call<Session>("dictation_start", { itemId, again }, () => sample.startDictation(itemId, again)),
  answer: (attemptId: number, idx: number, kind: AnswerKind, typed: string, plays: number, seconds: number) =>
    call<Answer>("dictation_answer", { attemptId, idx, kind, typed, plays, seconds }, () => sample.answer(attemptId, idx, kind, typed, plays, seconds)),
  markAds: (attemptId: number, from: number, to: number, seconds: number) =>
    call<void>("dictation_mark_ads", { attemptId, from, to, seconds }, () => sample.markAds(attemptId, from, to, seconds)),
  savePosition: (attemptId: number, position: number, seconds: number) =>
    call<void>("dictation_position", { attemptId, position, seconds }, () => sample.savePosition(attemptId, position, seconds)),
  finishDictation: (attemptId: number) => call<Summary>("dictation_finish", { attemptId }, () => sample.finishDictation(attemptId)),
  session: (attemptId: number) => call<Session>("dictation_session", { attemptId }, () => sample.session(attemptId)),
  missedSentences: () => call<MissedSentence[]>("missed_sentences", {}, () => sample.missedSentences()),
  toPhone: (attemptId: number, idx: number, send: boolean) =>
    call<number[] | null>("dictation_to_phone", { attemptId, idx, send }, () => sample.toPhone(attemptId, idx, send)),
  flag: (attemptId: number, idx: number, on: boolean) => call<void>("dictation_flag", { attemptId, idx, on }, () => sample.flag(attemptId, idx, on)),
  summary: (attemptId: number) => call<Summary>("dictation_summary", { attemptId }, () => sample.summary(attemptId)),
  attempts: (itemId: number) => call<Summary[]>("dictation_attempts", { itemId }, () => sample.attempts(itemId)),
  inProgress: () => call<InProgress[]>("dictation_in_progress", {}, () => sample.inProgress()),

  // Dictionary and My words
  lookup: (lang: string, text: string) => call<Lookup>("dictionary_lookup", { lang, text }, () => sample.lookup(text, lang)),
  addLookedUp: (word: LookedUpWord) => call<SavedWord>("words_add_looked_up", { word }, () => sample.addLookedUp(word)),
  addSaidWord: (word: SaidWord) => call<SavedWord>("words_add_said", { word }, () => sample.addSaidWord(word)),

  // Real Talk
  realTalk: () => call<RealTalkPage>("realtalk_page", {}, () => sample.realTalk()),
  startListening: () => call<void>("realtalk_start", {}, () => sample.startListening()),
  stopListening: () => call<void>("realtalk_stop", {}, () => sample.stopListening()),
  pauseListening: (paused: boolean) => call<void>("realtalk_pause", { paused }, () => sample.pauseListening(paused)),
  allowMicrophone: () => call<void>("realtalk_allow_microphone", {}, () => sample.allowMicrophone()),
  prepareRealTalk: () => call<void>("realtalk_prepare", {}, () => sample.prepareRealTalk()),
  conversation: (id: number) => call<ConversationDetail>("realtalk_conversation", { id }, () => sample.conversation(id)),
  retryRealTalk: () => call<void>("realtalk_retry", {}, () => sample.retryRealTalk()),
  reviewConversation: (id: number) => call<void>("realtalk_review", { id }, () => sample.reviewConversation(id)),
  deleteConversation: (id: number) => call<void>("realtalk_delete", { id }, () => sample.deleteConversation(id)),
  realTalkLabels: (labels: Record<string, string>) => call<void>("realtalk_labels", { labels }, () => undefined),

  wordTimes: (itemId: number, idx: number) => call<[number, number][]>("sentence_word_times", { itemId, idx }, () => sample.wordTimes(itemId, idx)),
  addWord: (word: NewWord) => call<SavedWord>("words_add", { word }, () => sample.addWord(word)),
  words: () => call<SavedWord[]>("words_list", {}, () => sample.words()),
  wordSaved: (text: string) => call<number | null>("words_saved", { text }, () => sample.wordSaved(text)),
  setWordNote: (id: number, note: string) => call<void>("words_note", { id, note }, () => sample.setWordNote(id, note)),
  removeWord: (id: number) => call<void>("words_remove", { id }, () => sample.removeWord(id)),
  practiceCounts: () => call<PracticeCounts>("practice_counts", {}, () => sample.practiceCounts()),
  week: () => call<Week>("activity_week", {}, () => sample.week()),
  /** Adds seconds listened (the Listen page) to today; returns today's listening so far. */
  listened: (seconds: number) => call<number>("activity_listened", { seconds: Math.round(seconds) }, () => sample.listened(seconds)),
  progress: () => call<Progress>("progress_get", {}, () => sample.progress()),
  practiceQueue: () => call<PracticeItem[]>("practice_queue", {}, () => sample.practiceQueue()),
  practiceCheck: (expected: string, typed: string) => call<boolean>("practice_check", { expected, typed }, () => sample.practiceCheck(expected, typed)),
  practiceGrade: (args: GradeArgs) => call<Graded>("practice_grade", { args }, () => sample.practiceGrade(args)),
  practiceKnow: (id: number) => call<Graded>("practice_know", { id }, () => sample.practiceKnow(id)),
  dictionaries: () => call<DictionaryList>("dictionary_list", {}, () => sample.dictionaries()),
  updateDictionary: (lang: string) => call<void>("dictionary_update", { lang }, () => sample.updateDictionary(lang)),
  removeDictionary: (lang: string) => call<void>("dictionary_remove", { lang }, () => sample.removeDictionary(lang)),

  // Storage
  storage: () => call<StorageUsage>("storage_usage", {}, () => sample.storage()),
  /** Opens a web page in the default browser. */
  async openUrl(url: string) {
    if (inApp) await openUrl(url);
    else window.open(url, "_blank", "noopener");
  },
  /** Shows a file or folder in Finder or File Explorer. */
  async reveal(path: string) {
    if (inApp) await revealItemInDir(path);
  },

  // Playback
  play: (args: { id: number; path: string; startMs: number; endMs: number | null; speed: number }) =>
    call<void>("play", { args }, () => sample.play(args)),
  stopPlayback: () => call<void>("stop_playback", {}, () => sample.stop()),

  /** Opens the system file picker. Returns the chosen paths; empty when cancelled or in the browser. */
  async pickFiles(title: string, extensions: string[], multiple = false): Promise<string[]> {
    if (!inApp) return [];
    const picked = await open({ title, multiple, directory: false, filters: [{ name: title, extensions }] });
    if (picked === null) return [];
    return Array.isArray(picked) ? picked : [picked];
  },

};

type Events = {
  download: DownloadProgress;
  library: null;
  practice: null;
  words: null;
  playback: PlaybackEvent;
  transcript: TranscriptStatus;
  "model-download": ModelProgress;
  account: Account | null;
  ai: AiStatus;
  sync: SyncStatus;
  activity: null;
  heard: null;
  recording: RecordingStatus;
  /** The microphone while a question is spoken; and it was turned off because the window was closed. */
  "voice-question": RecordingStatus;
  "voice-question-cancelled": null;
  /** The window was closed while Speak recorded: the recording was finished then. */
  "recording-finished": { kept: SpeakTry | null; error: string | null };
  /** Real Talk: the one being listened to, or null when it stops. */
  realtalk: RealTalkNow | null;
  conversations: null;
  "realtalk-error": string;
  /** The shortcut or the tray asked for a page. */
  "open-page": string;
};

/** Listens to an event from the Rust core (sample.ts plays them in a browser). Returns the unlisten function. */
export function on<K extends keyof Events>(event: K, handler: (payload: Events[K]) => void): () => void {
  if (!inApp) return sample.on(event, handler as (p: unknown) => void);
  let unlisten: (() => void) | null = null;
  let cancelled = false;
  listen<Events[K]>(event, (e) => handler(e.payload)).then((u) => {
    if (cancelled) u();
    else unlisten = u;
  });
  return () => {
    cancelled = true;
    unlisten?.();
  };
}

/** Listens to files dropped on the window (the app only). */
export function onFileDrop(handlers: { over: (on: boolean) => void; drop: (paths: string[]) => void }): () => void {
  if (!inApp) return () => {};
  let unlisten: (() => void) | null = null;
  let cancelled = false;
  getCurrentWebview()
    .onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "enter" || p.type === "over") handlers.over(true);
      else if (p.type === "leave") handlers.over(false);
      else if (p.type === "drop") {
        handlers.over(false);
        handlers.drop(p.paths);
      }
    })
    .then((u) => {
      if (cancelled) u();
      else unlisten = u;
    });
  return () => {
    cancelled = true;
    unlisten?.();
  };
}

/** Cover art through api.eksigo.com, which scales it down and can reach hosts some countries block. */
export function artUrl(url: string | null): string | null {
  if (!url) return null;
  if (url.startsWith("data:") || url.startsWith("/")) return url;
  return `https://api.eksigo.com/v1/art?url=${encodeURIComponent(url)}`;
}
