// Stand-ins for the Rust core in a plain browser (`npm run dev`, the preview pane): a few shows, episodes
// and Library items kept in memory, with downloads and playback simulated by timers. Never used in the app.

import type {
  Account,
  Conversation,
  ConversationDetail,
  RealTalkFeedback,
  RealTalkNow,
  RealTalkPage,
  SaidLine,
  SaidWord,
  Heard,
  SyncStatus,
  AiProvider,
  AiStatus,
  AiMessage,
  AiModel,
  EpisodeReview,
  Provider,
  GradeArgs,
  Graded,
  Level,
  PracticeCounts,
  NewEpisode,
  Week,
  Progress,
  PracticeItem,
  DictInfo,
  DictionaryList,
  StorageUsage,
  Added,
  Answer,
  AnswerKind,
  MissedSentence,
  LookedUpWord,
  Lookup,
  NewWord,
  SavedWord,
  Attempt,
  Comparison,
  EpisodePage,
  Episode,
  InProgress,
  Item,
  LibraryPage,
  Listing,
  Marked,
  ModelInfo,
  Translation,
  TranslationModel,
  Exchange,
  FoundTalk,
  Piece,
  WordTalk,
  PlaybackEvent,
  Practice,
  Sentence,
  Session,
  Show,
  ShowPage,
  Summary,
  TranscriptStatus,
  SpeakParts,
  SpeakExpression,
  SpeakTry,
} from "./backend";
import { demo } from "./demo";
import videoPicture from "../assets/sample-video.svg";

// Made-up shows with drawn covers, so the sample (and the screenshots on eksigo.com) never borrows a real show's name,
// cover or words.
const cover = (bg: string, fg: string, letters: string) =>
  "data:image/svg+xml," +
  encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 300"><rect width="300" height="300" fill="${bg}"/>` +
      `<circle cx="236" cy="64" r="34" fill="${fg}" opacity=".18"/>` +
      `<text x="28" y="262" font-family="Helvetica,Arial,sans-serif" font-size="104" font-weight="700" fill="${fg}">${letters}</text></svg>`,
  );

const learners: Listing[] = [
  ["Slow Stories", "Short true stories, told slowly and clearly.", "#2f4a3a", "#e9f2dc", "Ss"],
  ["Small Science", "One curious question about the world, in ten minutes.", "#1f3550", "#d8e8ff", "S²"],
  ["Ordinary Money", "How everyday money works, without the jargon.", "#5a3a1e", "#ffe7c7", "O$"],
  ["Morning Walks", "Two friends talk about life on the way to work.", "#4a2f52", "#f3dcff", "Mw"],
  ["The Word Box", "One English expression a day, and where it comes from.", "#523030", "#ffdcdc", "Wb"],
  ["Kitchen Table Talk", "Unscripted conversations at natural speed.", "#3d4a24", "#eef7c9", "Kt"],
].map(([title, note, bg, fg, letters], i) => ({
  appleId: `sample-${i + 1}`,
  title,
  author: title,
  feedUrl: `https://example.com/show-${i + 1}.rss`,
  artworkUrl: cover(bg, fg, letters),
  note,
}));

const DAY = 86_400;
const now = () => Math.floor(Date.now() / 1000);

const shows: Show[] = [];
const episodes: Episode[] = [];
const items: Item[] = [];

function makeShow(l: Listing, subscribed: boolean, titles: string[] = TITLES[0]): Show {
  const show: Show = {
    id: shows.length + 1,
    feedUrl: l.feedUrl ?? `https://example.com/${shows.length + 1}.rss`,
    appleId: l.appleId,
    title: l.title,
    author: l.author,
    description: l.note ?? "",
    artworkUrl: l.artworkUrl,
    subscribed,
    refreshedAt: now(),
    episodeCount: 0,
    newCount: subscribed ? 1 : 0,
  };
  shows.push(show);
  titles.forEach((title, i) =>
    episodes.push({
      id: episodes.length + 1,
      showId: show.id,
      title,
      publishedAt: now() - i * 7 * DAY - DAY,
      durationS: 360 + ((i * 431) % 1400),
      audioUrl: `https://example.com/${show.id}-${i}.mp3`,
      audioBytes: 6_000_000 + i * 1_000_000,
      description:
        "Most of us have tried to change a habit and watched the plan fade within a week. This episode looks at why tiny, boring steps work better than ambitious plans, and how to start before you feel ready.",
      artworkUrl: null,
      itemId: null,
      itemState: null,
    }),
  );
  show.episodeCount = titles.length;
  return show;
}

const TITLES = [
  ["Why small habits beat big plans", "A market that only opens at dawn", "The town that gave up cars", "Letters to a stranger", "The last lighthouse keeper"],
  ["How octopuses taste with their arms", "Why mornings feel shorter in winter", "What a walk does to your thinking", "Sleep, coffee and the afternoon dip", "Why cats knock things off tables"],
  ["Why prices end in 99", "The quiet economics of public libraries", "Saying no to a bargain", "The two-minute rule, tested", "What a coffee really costs"],
];
makeShow(learners[0], true, TITLES[0]);
makeShow(learners[1], true, TITLES[1]);
makeShow(learners[2], true, TITLES[2]);

function addItem(ep: Episode, state: Item["state"], lastPractisedDaysAgo: number | null): Item {
  const show = shows.find((s) => s.id === ep.showId)!;
  const item: Item = {
    id: items.length + 1,
    episodeId: ep.id,
    showId: show.id,
    title: ep.title,
    source: show.title,
    ownFile: false,
    path: `/sample/${ep.id}.mp3`,
    bytes: ep.audioBytes,
    durationS: ep.durationS,
    state,
    error: null,
    addedAt: now() - 3 * DAY,
    lastPractisedAt: lastPractisedDaysAgo === null ? null : now() - lastPractisedDaysAgo * DAY,
    artworkUrl: show.artworkUrl,
    transcriptState: "none",
    transcriptDoneMs: 0,
    listenMs: 0,
  };
  items.push(item);
  ep.itemId = item.id;
  ep.itemState = state;
  return item;
}

addItem(episodes[0], "ready", 1);
addItem(episodes[5], "ready", 3);
addItem(episodes[10], "ready", null);
items.push({
  id: items.length + 1,
  episodeId: null,
  showId: null,
  title: "Listening test 4.mp3",
  source: "My files",
  ownFile: true,
  path: "/Users/you/Music/Listening test 4.mp3",
  bytes: 28_000_000,
  durationS: 1800,
  state: "ready",
  error: null,
  addedAt: now() - DAY,
  lastPractisedAt: now() - 3600,
  artworkUrl: null,
  transcriptState: "none",
  transcriptDoneMs: 0,
  listenMs: 0,
});
// A video of the learner's own, to watch with subtitles. There's no film in the sample, only a drawn picture of it.
const videoItem: Item = {
  id: items.length + 1,
  episodeId: null,
  showId: null,
  title: "Mountain lake.mp4",
  source: "My files",
  ownFile: true,
  path: "/Users/you/Movies/Mountain lake.mp4",
  bytes: 64_000_000,
  durationS: 420,
  state: "ready",
  error: null,
  addedAt: now() - 2 * DAY,
  lastPractisedAt: null,
  artworkUrl: videoPicture,
  transcriptState: "none",
  transcriptDoneMs: 0,
  listenMs: 0,
};
items.push(videoItem);


// ---------- transcripts ----------

// "Why small habits beat big plans", written for the sample.
const SAMPLE_TEXT = [
  "Most people wait for motivation, but it usually comes later.",
  "You start a new habit full of energy, and a week later the plan begins to fade.",
  "So today we're going to talk about why small steps work better than big plans.",
  "Researchers followed a group of people who wanted to exercise more.",
  "Half of them set ambitious goals, like running every single morning.",
  "The other half promised to put on their running shoes, and nothing else.",
  "Guess which group was still going after two months?",
  "The small promise felt almost too easy, and that was the point.",
  "Once the shoes were on, most people went for a run anyway.",
  "When a habit is that small, you don't have to argue with yourself.",
  "It also helps to tie the new habit to something you already do.",
  "After I pour my morning coffee, I read one page of a book.",
  "It sounds boring, but boring is exactly what lets you follow through.",
  "Motivation arrives once you've already started, not before.",
];

// The sample video's words, also made up.
const VIDEO_TEXT = [
  "High in the mountains, there is a lake that most maps don't even name.",
  "In winter it freezes so hard that people walk across it to the next village.",
  "But every spring, the ice breaks up in a single night.",
  "Locals say you can hear it crack from miles away.",
  "By morning, the water is open again, and very, very cold.",
  "The first boats go out a week later, once the wind has settled.",
];

const transcripts = new Map<number, { state: TranscriptStatus["state"]; sentences: Sentence[]; doneMs: number }>();
let modelInstalled = false;
let translationInstalled = false;
const SAMPLE_TRANSLATIONS: Record<string, string> = { "at the end of the day": "归根结底", "doubling down on": "加倍投入", "squash you": "压垮你" };
let listenedToday = 14 * 60;

function makeSentences(durationMs: number, upToMs: number, lines = SAMPLE_TEXT): Sentence[] {
  const out: Sentence[] = [];
  let t = 500;
  for (let i = 0; t < upToMs && t < durationMs; i++) {
    const text = lines[i % lines.length];
    const len = 1500 + text.length * 55;
    out.push({ idx: i, startMs: t, endMs: t + len, text });
    t += len + 200;
  }
  return out;
}

// ---------- events ----------

const listeners = new Map<string, Set<(p: unknown) => void>>();
let sampleAccount: Account | null = null;
let sampleAi: AiStatus = { using: null, eksigo: null, chatgpt: null };
/** Which Eksigo AI the preview pretends: `?eksigo=trial` (offered, the default), `plan`, `used`, `paused`, `failed` (the last payment), `off`. Not in the demo. */
const sampleEksigo = demo || typeof location === "undefined" ? "off" : (new URLSearchParams(location.search).get("eksigo") ?? "trial");

/** As the server would say it for whoever is signed in. */
function eksigoNow(): AiStatus["eksigo"] {
  if (sampleEksigo === "off") return null;
  if (!sampleAccount) return { agreed: false, source: "trial", state: "sign_in", usedPercent: 0, resetsAt: null, plan: null, prices: samplePrices };
  if (sampleAi.eksigo && sampleAi.eksigo.state !== "sign_in") return sampleAi.eksigo;
  const paid = sampleEksigo !== "trial" && sampleEksigo !== "failed";
  const next = new Date();
  next.setMonth(next.getMonth() + 1);
  return { agreed: false, source: paid ? "plan" : "trial", state: "ready", usedPercent: paid ? 30 : 0, resetsAt: paid ? next.toISOString() : null, plan: paid ? samplePlan("month") : sampleEksigo === "failed" ? { ...samplePlan("month"), renews: false, paid: false } : null, prices: samplePrices };
}

const samplePrices = { currency: "usd", month: 400, year: 3000 };

function samplePlan(interval: "month" | "year") {
  const until = new Date();
  until.setMonth(until.getMonth() + (interval === "year" ? 12 : 1));
  return { interval, until: until.toISOString(), renews: true, paid: true };
}

/** `?chatgpt=limit`: ChatGPT's limit is used up at the first question, and over 15 seconds later. */
let sampleLimit = typeof location !== "undefined" && new URLSearchParams(location.search).get("chatgpt") === "limit";

function setLimited(limited: boolean) {
  if (sampleAi.chatgpt) sampleAi = { ...sampleAi, chatgpt: { ...sampleAi.chatgpt, limited } };
  emit("ai", sampleAi);
}

/** Who answers, or why not; each answer uses some of Eksigo AI. */
function askSampleAi() {
  if (!sampleAi.using) throw { kind: "notSetUp" };
  if (sampleAi.using === "chatgpt" && sampleLimit) {
    if (!sampleAi.chatgpt?.limited) window.setTimeout(() => setLimited((sampleLimit = false)), 15_000);
    setLimited(true);
    throw { kind: "limit" };
  }
  if (sampleAi.using !== "eksigo" || !sampleAi.eksigo) return;
  const e = sampleAi.eksigo;
  const usedPercent = sampleEksigo === "used" ? 100 : Math.min(100, e.usedPercent + 4);
  sampleAi = { ...sampleAi, eksigo: { ...e, usedPercent, state: usedPercent === 100 ? "used_up" : "ready" } };
  emit("ai", sampleAi);
  if (sampleEksigo === "paused") {
    sampleAi = { ...sampleAi, eksigo: { ...e, state: "paused" } };
    emit("ai", sampleAi);
    throw { kind: "paused" };
  }
  if (e.state === "used_up" || sampleEksigo === "used") throw { kind: e.source === "plan" ? "monthUsedUp" : "trialUsedUp" };
}
const sampleThreads = new Map<string, AiMessage[]>();
/** The conversations about words, and what was typed on Look up. */
let sampleTalks: WordTalk[] = [];
let sampleLookups: string[] = [];

/** Hands an answer over a few characters at a time, as ChatGPT does. */
async function pretendWriting(text: string, onText: (t: string) => void): Promise<string> {
  await new Promise((r) => setTimeout(r, 600));
  for (let i = 0; i < text.length; i += 4) {
    onText(text.slice(i, i + 4));
    await new Promise((r) => setTimeout(r, 40));
  }
  return text;
}
let cancelSampleAi: (() => void) | null = null;
let cancelSampleSignIn: (() => void) | null = null;
let sampleSync: SyncStatus = { state: "synced", last: Date.now() - 2 * 60_000, error: null, first: false, words: 48, days: 23, episodes: 14 };

function emit(event: string, payload: unknown) {
  listeners.get(event)?.forEach((h) => h(payload));
}

const timers = new Map<number, number>();
let playTimer: number | null = null;

const notFound = (what: string) => new Error(`That ${what} isn't in the sample data.`);

// ---------- dictation ----------

const attempts: Attempt[] = [];
const answers = new Map<number, Map<number, Answer>>();
const flags = new Map<number, Set<number>>();
/** Which sentences the learner chose to send to the phone, or keep here (sample.toPhone). */
const phonePicks = new Map<number, Map<number, boolean>>();
// A few saved words, so My words and practice have something to show in a browser. Their episode isn't
// in the sample Library, so practice reads them with the computer's voice.
const SEED_WORDS: [string, string, number][] = [
  ["follow through", "坚持到底；贯彻执行", 12],
  ["fade", "逐渐消失；变淡", 1],
  ["ambitious", "雄心勃勃的；野心大的", 4],
  ["argue with yourself", "跟自己较劲", 9],
  ["tie to", "把…与…联系起来", 10],
  ["anyway", "反正；无论如何", 8],
  ["the point", "关键；要点", 7],
  ["pour", "倒（液体）", 11],
];
const savedWords: SavedWord[] = SEED_WORDS.map(([text, meaning, idx], i) => {
  const sentence = SAMPLE_TEXT[idx];
  return {
    id: i + 1,
    text,
    headword: "",
    ipa: "",
    meaning,
    note: "",
    explanation: "",
    addedAt: Math.floor(Date.now() / 1000) - (8 - i) * 86_400,
    level: (i < 2 ? "learning" : "new") as Level,
    dueAt: i < 2 ? Math.floor(Date.now() / 1000) - 3600 : null,
    reviews: i < 2 ? 2 : 0,
    contexts: [
      {
        itemId: null,
        itemTitle: "Why small habits beat big plans",
        path: null,
        idx,
        sentence,
        typed: "",
        startMs: 0,
        endMs: 0,
        sentenceStartMs: 0,
        sentenceEndMs: 0,
        addedAt: Math.floor(Date.now() / 1000) - (8 - i) * 86_400,
      },
    ],
  };
});
const NEXT: [number, number, number, number] = [86_400, 2 * 86_400, 4 * 86_400, 10 * 86_400];
const looseWords = (t: string) =>
  t
    .toLowerCase()
    .replace(/[’‘`]/g, "'")
    .split(/[^\p{L}\p{N}'-]+/u)
    .map((w) => w.replace(/^['-]+|['-]+$/g, ""))
    .filter(Boolean);
const SAMPLE_FORMS: Record<string, string> = { followed: "follow", arrives: "arrive", habits: "habit", talking: "talk", promised: "promise", freezes: "freeze", froze: "freeze" };
/** The words on the sample video and on Look up, in each language's dictionary, for the screenshots in every language. */
const SAMPLE_WORDS_BY_LANG: Record<string, Record<string, [string, string, string]>> = {
  "held up": {
    zh: ["/held ʌp/", "被耽搁, 被延误", "delayed"],
    en: ["/held ʌp/", "delayed", ""],
    ja: ["/held ʌp/", "遅れた, 足止めされた", ""],
    ko: ["/held ʌp/", "늦어진, 지연된", ""],
    fr: ["/held ʌp/", "retardé, retenu", ""],
    es: ["/held ʌp/", "retrasado, retenido", ""],
  },
  freeze: {
    zh: ["/friːz/", "v. 结冰, 冻结; (使)冷冻", "change from a liquid to a solid when cold"],
    en: ["/friːz/", "v. to become hard and turn to ice because of the cold", ""],
    ja: ["/friːz/", "〈水などが〉凍る, 凍結する", ""],
    ko: ["/friːz/", "얼다, 얼어붙다", ""],
    fr: ["/friːz/", "geler, se congeler", ""],
    es: ["/friːz/", "congelarse, helarse", ""],
  },
};
/** What the AI says about “held up” on Look up, in each language, for the screenshots too. */
const SAMPLE_LOOK_UP: Record<string, string> = {
  zh: "“held up” 最常见的意思是“被耽搁、被拖住”，因为有事而来晚了或没能按时做完。\n\n常用来解释迟到，口语和工作邮件里都很自然，不算随便。常见搭配：get held up at work、be held up in traffic。\n\n- Sorry I'm late, I got held up at work.\n抱歉来晚了，工作上有事耽搁了。\n- We were held up in traffic for an hour.\n我们堵车堵了一个小时。",
  en: "“held up” usually means delayed: something kept you from arriving or finishing on time.\n\nPeople say it to explain why they're late, in conversation and in work emails. It's neutral, neither formal nor slang. Common with: get held up at work, be held up in traffic.\n\n- Sorry I'm late, I got held up at work.\n- We were held up in traffic for an hour.",
  ja: "“held up” は「（用事や渋滞で）遅れた、足止めされた」という意味で使うのが一般的です。\n\n遅刻の理由を言うときの定番で、会話でも仕事のメールでも自然に使えます。よくある組み合わせ：get held up at work、be held up in traffic。\n\n- Sorry I'm late, I got held up at work.\n遅れてごめんなさい、仕事が長引いてしまって。\n- We were held up in traffic for an hour.\n渋滞で 1 時間足止めされました。",
  ko: "“held up”은 보통 ‘(일이나 교통 체증 때문에) 늦어진, 발이 묶인’이라는 뜻입니다.\n\n늦은 이유를 말할 때 자주 쓰며, 대화와 업무 이메일 모두에서 자연스럽습니다. 자주 쓰는 표현: get held up at work, be held up in traffic.\n\n- Sorry I'm late, I got held up at work.\n늦어서 미안해요, 회사 일이 늦게 끝났어요.\n- We were held up in traffic for an hour.\n차가 막혀서 한 시간 동안 발이 묶였어요.",
  fr: "« held up » veut dire le plus souvent « retardé, retenu » : quelque chose vous a empêché d’arriver ou de finir à l’heure.\n\nOn s’en sert pour expliquer un retard, à l’oral comme dans un e-mail de travail. Le ton est neutre. On dit souvent : get held up at work, be held up in traffic.\n\n- Sorry I'm late, I got held up at work.\nDésolé du retard, j’ai été retenu au travail.\n- We were held up in traffic for an hour.\nNous sommes restés bloqués une heure dans les embouteillages.",
  es: "«held up» suele significar «retrasado, retenido»: algo te impidió llegar o terminar a tiempo.\n\nSe usa para explicar un retraso, tanto al hablar como en correos de trabajo. Es neutro. Es frecuente en: get held up at work, be held up in traffic.\n\n- Sorry I'm late, I got held up at work.\nPerdón por el retraso, me entretuvieron en el trabajo.\n- We were held up in traffic for an hour.\nEstuvimos una hora parados en un atasco.",
};
const SAMPLE_DICT: Record<string, [string, string, string]> = {
  "follow through": ["", "坚持到底", ""],
  "talk about": ["/tɔ:k əˈbaut/", "讨论, 谈论; 考虑（做…）", ""],
  follow: ["/ˈfɒləʊ/", "v. 跟随, 接着, 遵循", "to travel behind, go after, come after"],
  arrive: ["/əˈraɪv/", "vi. 到达, 抵达", "reach a destination"],
  habit: ["/ˈhæbɪt/", "n. 习惯, 习性", "an established custom"],
  motivation: ["/ˌməʊtɪˈveɪʃn/", "n. 动力, 积极性", "the reason or wish to do something"],
  usually: ["/ˈjuːʒuəli/", "adv. 通常, 一般", "under normal conditions"],
  fade: ["/feɪd/", "v. 逐渐消失, 变淡", "to slowly disappear"],
  ambitious: ["/æmˈbɪʃəs/", "a. 雄心勃勃的", "having a strong wish to succeed"],
  promise: ["/ˈprɒmɪs/", "n. 承诺\nv. 答应, 承诺", "a statement that you will do something"],
  anyway: ["/ˈeniweɪ/", "adv. 反正, 无论如何", "in any case"],
  argue: ["/ˈɑːɡjuː/", "v. 争论, 争辩", "to disagree in words"],
  pour: ["/pɔː/", "v. 倒, 灌", "to make a liquid flow from a container"],
  boring: ["/ˈbɔːrɪŋ/", "a. 无聊的, 乏味的", "not interesting"],
  to: ["/tuː/", "prep. 到, 向", ""],
  from: ["/frɒm/", "prep. 从, 来自", ""],
  talk: ["/tɔːk/", "v. 说话, 谈论", "exchange thoughts; talk with"],
};
const flaggedOf = (attemptId: number) => [...(flags.get(attemptId) ?? [])].sort((x, y) => x - y);

/** A rough stand-in for compare.rs: exact words only, lined up by longest common subsequence. */
function roughCompare(original: string, typed: string): Comparison {
  const norm = (w: string) => w.toLowerCase().replace(/[^a-z0-9']/g, "");
  const o = original.split(/\s+/).filter(Boolean);
  const t = typed.split(/\s+/).filter(Boolean);
  const L = Array.from({ length: o.length + 1 }, () => new Array<number>(t.length + 1).fill(0));
  for (let i = o.length - 1; i >= 0; i--)
    for (let j = t.length - 1; j >= 0; j--) L[i][j] = norm(o[i]) === norm(t[j]) ? L[i + 1][j + 1] + 1 : Math.max(L[i + 1][j], L[i][j + 1]);
  const om: Marked[] = o.map((text) => ({ text, mark: "missing" }));
  const tm: Marked[] = t.map((text) => ({ text, mark: text === "_" ? "gap" : "extra" }));
  for (let i = 0, j = 0; i < o.length && j < t.length; ) {
    if (norm(o[i]) === norm(t[j])) {
      om[i].mark = tm[j].mark = "correct";
      i++;
      j++;
    } else if (L[i + 1][j] >= L[i][j + 1]) i++;
    else j++;
  }
  const credit = om.filter((m) => m.mark === "correct").length;
  return { original: om, typed: tm, credit, total: o.length, spelling: 0 };
}

function summaryOf(a: Attempt): Summary {
  const list = [...(answers.get(a.id)?.values() ?? [])];
  const scored = list.filter((x) => x.kind !== "ad");
  const credit = scored.reduce((n, x) => n + x.credit, 0);
  const total = scored.reduce((n, x) => n + x.total, 0);
  const t = transcripts.get(a.itemId);
  return {
    attempt: { ...a },
    done: scored.length,
    known: list.filter((x) => x.kind === "known").length,
    withMistakes: list.filter((x) => x.kind === "typed" && x.credit < x.total).length,
    ads: list.length - scored.length,
    flagged: flags.get(a.id)?.size ?? 0,
    credit,
    total,
    spelling: 0,
    accuracy: total ? credit / total : null,
    sentences: t?.sentences.length ?? 0,
    transcriptDone: t?.state === "done",
  };
}

function practiceOf(itemId: number | null): Practice | null {
  const mine = attempts.filter((x) => x.itemId === itemId);
  const a = mine[mine.length - 1];
  if (!a) return null;
  const s = summaryOf(a);
  return { attemptId: a.id, position: a.position, done: s.done, sentences: s.sentences, transcriptDone: s.transcriptDone, finished: a.finishedAt !== null, accuracy: s.accuracy };
}

function attemptById(id: number): Attempt {
  const a = attempts.find((x) => x.id === id);
  if (!a) throw notFound("dictation");
  return a;
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

const SAMPLE_DICTS: DictInfo[] = [
  ["zh", "ECDICT", 5265439],
  ["ja", "EJDict", 1534012],
  ["ko", "Wiktionary", 362855],
  ["es", "Wiktionary", 768685],
  ["fr", "Wiktionary", 689289],
  ["en", "ECDICT", 1731307],
].map(([lang, source, bytes]) => ({
  lang: lang as string,
  source: source as string,
  downloadBytes: bytes as number,
  latestVersion: 1,
  installedVersion: null,
  installedBytes: 0,
}));
const dictSource = (lang: string) => SAMPLE_DICTS.find((d) => d.lang === lang)?.source ?? "ECDICT";
const installedDicts = new Map<string, Partial<DictInfo>>([
  ["zh", { installedVersion: 1, installedBytes: 16_400_000 }],
  ["en", { installedVersion: 0, installedBytes: 5_100_000 }],
]);

// ---------- Speak ----------

const speakTitles = ["Why we all think we sleep badly", "What happens in the first 90 minutes", "Caffeine, alcohol and the afternoon dip", "Naps, and who should take them"];
let speakSplit = false;
const speakTries: SpeakTry[] = [];
let recordTimer: number | null = null;
let voicePreparing = false;
let voiceTimer = 0;
let voiceModel = false;
let voiceQuestions = 0;
let recording = { ms: 0, paused: false, itemId: 0, part: 0, expressions: null as SpeakExpression[] | null };

function speakPartsOf(itemId: number): SpeakParts {
  const quarter = 15 * 60_000;
  return {
    parts: speakSplit
      ? speakTitles.map((title, part) => {
          const tries = speakTries.filter((t) => t.itemId === itemId && t.part === part && t.state !== "recorded");
          return {
            part,
            first: part * 10,
            last: part * 10 + 9,
            startMs: part * quarter,
            endMs: (part + 1) * quarter,
            title,
            heard: part < 3 ? ("dictation" as const) : null,
            heardAt: part < 3 ? Math.floor(Date.now() / 1000) - 86_400 : null,
            tries: tries.length,
            lastTryAt: tries[0]?.recordedAt ?? null,
            unsent: speakTries.find((t) => t.itemId === itemId && t.part === part)?.state === "recorded",
            expressions: part === 2 ? 5 : 0,
          };
        })
      : [],
    adsMs: [31 * 60_000 + 20_000],
    spokenSeconds: speakTries.filter((t) => t.itemId === itemId).reduce((n, t) => n + Math.round(t.ms / 1000), 0),
    spokenToday: 0,
  };
}

const sampleExpressions: SpeakExpression[] = [
  { text: "the afternoon dip", meaning: "afternoon sleepiness", fromEpisode: true, idx: 0, sentence: "Most of us hit the afternoon dip somewhere around two or three.", startMs: 0, endMs: 4000 },
  { text: "wear off", meaning: "slowly stop having an effect", fromEpisode: true, idx: 1, sentence: "By the time the coffee wears off, you've already lost an hour of deep sleep.", startMs: 4000, endMs: 9000 },
  { text: "knock you out", meaning: "make you fall asleep fast", fromEpisode: true, idx: 2, sentence: "A glass of wine might knock you out, but it won't keep you under.", startMs: 9000, endMs: 13000 },
  { text: "it turns out (that)", meaning: "as it was found", fromEpisode: false, idx: null, sentence: "It turns out the coffee wasn't the real problem.", startMs: 0, endMs: 0 },
  { text: "as a rule of thumb", meaning: "as a rough guide", fromEpisode: false, idx: null, sentence: "As a rule of thumb, no coffee after noon.", startMs: 0, endMs: 0 },
];

export const speakSample = {
  async speakParts(itemId: number): Promise<SpeakParts> {
    return speakPartsOf(itemId);
  },
  async speakSplit(itemId: number): Promise<SpeakParts> {
    askSampleAi();
    await new Promise((r) => setTimeout(r, 1500));
    speakSplit = true;
    return speakPartsOf(itemId);
  },
  async speakExpressions(_part: number): Promise<SpeakExpression[]> {
    askSampleAi();
    await new Promise((r) => setTimeout(r, 1200));
    return sampleExpressions;
  },
  voiceReady: () => (voiceModel ? ++voiceQuestions : null),
  voicePrepare(): Promise<void> {
    const total = 190_085_487;
    let received = 0;
    voicePreparing = true;
    return new Promise((done, stopped) => {
      const timer = window.setInterval(() => {
        if (!voicePreparing) {
          window.clearInterval(timer);
          return stopped("cancelled");
        }
        received = Math.min(total, received + total / 8);
        voiceModel = received >= total;
        emit("model-download", { id: "small", received, total, state: voiceModel ? "done" : "downloading", error: null });
        if (!voiceModel) return;
        window.clearInterval(timer);
        done();
      }, 250);
    });
  },
  voicePrepareCancel() {
    voicePreparing = false;
  },
  voiceStart() {
    let ms = 0;
    window.clearInterval(voiceTimer);
    voiceTimer = window.setInterval(() => {
      ms += 100;
      emit("voice-question", { ms, level: Math.random() * 0.5, paused: false, silent: false, failed: false });
    }, 100);
  },
  async voiceStop(about: string | null): Promise<string> {
    window.clearInterval(voiceTimer);
    await new Promise((r) => setTimeout(r, 700));
    return about === null ? "held up" : "Can I use it with people too?";
  },
  voiceCancel() {
    window.clearInterval(voiceTimer);
  },

  recordStart(itemId: number, part: number, expressions: SpeakExpression[] | null) {
    recording = { ms: 0, paused: false, itemId, part, expressions };
    if (recordTimer) window.clearInterval(recordTimer);
    recordTimer = window.setInterval(() => {
      if (!recording.paused) recording.ms += 100;
      emit("recording", { ms: recording.ms, level: recording.paused ? 0 : Math.random() * 0.8, paused: recording.paused, silent: false, failed: false });
    }, 100);
  },
  recordPause(paused: boolean) {
    recording.paused = paused;
  },
  recordStop(): SpeakTry {
    const { itemId, part, expressions } = recording;
    if (recordTimer) window.clearInterval(recordTimer);
    recordTimer = null;
    const n = speakTries.filter((t) => t.itemId === itemId && t.part === part).length + 1;
    const tr: SpeakTry = {
      id: Date.now(),
      itemId,
      part,
      n,
      recordedAt: Math.floor(Date.now() / 1000),
      ms: Math.max(recording.ms, 1000),
      path: "/sample/recording.wav",
      state: "recorded",
      text: null,
      feedback: null,
      submittedAt: null,
      expressions: expressions ? [...expressions] : null,
    };
    speakTries.unshift(tr);
    return { ...tr };
  },
  recordCancel() {
    if (recordTimer) window.clearInterval(recordTimer);
    recordTimer = null;
  },
  speakTries: (itemId: number, part: number): SpeakTry[] => speakTries.filter((t) => t.itemId === itemId && t.part === part).map((t) => ({ ...t })),
  speakTry(id: number): SpeakTry {
    const t = speakTries.find((t) => t.id === id);
    if (!t) throw notFound("recording");
    return { ...t };
  },
  speakDiscard(id: number) {
    const i = speakTries.findIndex((t) => t.id === id);
    if (i >= 0) speakTries.splice(i, 1);
  },
  async speakWriteDown(id: number): Promise<SpeakTry> {
    await new Promise((r) => setTimeout(r, 1500));
    const t = speakTries.find((t) => t.id === id);
    if (!t) throw notFound("recording");
    t.state = "written";
    t.text = "Um, so this part is about coffee and alcohol. So the caffeine stay in your body for six hours, and if you drink coffee at afternoon you can't sleep well. And alcohol make you sleep fast but you will wake up many times.";
    t.submittedAt = Math.floor(Date.now() / 1000);
    return { ...t };
  },
  async speakFeedback(id: number): Promise<SpeakTry> {
    askSampleAi();
    await new Promise((r) => setTimeout(r, 2500));
    const t = speakTries.find((t) => t.id === id);
    if (!t) throw notFound("recording");
    const exps = t.expressions ?? sampleExpressions;
    t.state = "done";
    t.feedback = {
      summary: "You covered coffee and alcohol in the same order as the episode. The main things to work on are a few verb forms and some word-for-word phrasing.",
      improved: t.n > 1 ? "Last time \"he go\", this time right. Still the same: \"at afternoon\"." : "",
      grammar: [
        { said: "the caffeine ⟦stay⟧ in your body", fix: "caffeine ⟦stays⟧ in your body", why: "Caffeine is singular: the verb takes -s. This ending may be the transcription; listen to yourself.", atMs: 4000, endMs: 7000 },
        { said: "if you drink coffee ⟦at afternoon⟧", fix: "if you drink coffee ⟦in the afternoon⟧", why: "In the morning, in the afternoon; at night, at noon.", atMs: 8000, endMs: 10500 },
      ],
      natural: [{ said: "you will wake up many times", fix: "you get ⟦fragmented sleep⟧", why: "Said the way the episode says it.", atMs: 15000, endMs: 17000 }],
      expressions: exps.map((e) =>
        e.text === "wear off"
          ? { text: e.text, use: "notQuite" as const, quote: "the caffeine stay in your body", atMs: 4000, endMs: 7000 }
          : { text: e.text, use: "notUsed" as const, quote: "", atMs: null, endMs: null },
      ),
      leftOut: [{ point: "The afternoon dip comes from the body clock, not from lunch.", sentence: 3, ms: 28 * 60_000 + 40_000 }],
      revised: "This part was about why we get sleepy in the afternoon. Most of us ⟦hit the afternoon dip⟧ around two, and ⟦it turns out⟧ it's the body clock. Caffeine stays in your body for five or six hours, so by the time it ⟦wears off⟧ it's late. A drink might ⟦knock you out⟧, but you end up with fragmented sleep.",
    };
    return { ...t };
  },
  speakWaveform: (bars: number): number[] => Array.from({ length: bars }, (_, i) => 0.25 + 0.6 * Math.abs(Math.sin(i * 1.7) * Math.cos(i * 0.31))),
};

// ---------- Real Talk ----------

// In the browser: not connected at first (the no-ChatGPT screen), then the first time, then the downloads, then a
// conversation in every state. Start listening plays the listening one. In the address, "?taken": the shortcut is held;
// "?offline": the page's first load fails; "?stuck": audio couldn't be saved or deleted.

const hourAgo = () => now() - 3600;
let rtSetUp = false;
let rtModels: "missing" | "downloading" | "ready" = "missing";
let rtNow: RealTalkNow | null = null;
let rtTimer: number | null = null;
let rtConversations: Conversation[] = [
  { id: 4, startedAt: hourAgo(), ms: 9_600_000, englishMs: 1_140_000, doneMs: 6_000_000, state: "processing", title: "", error: null },
  { id: 3, startedAt: now() - 86_400, ms: 2_520_000, englishMs: 660_000, doneMs: 2_520_000, state: "waiting", title: "", error: "ChatGPT's limit is used up for now." },
  { id: 2, startedAt: now() - 2 * 86_400, ms: 5_400_000, englishMs: 2_880_000, doneMs: 5_400_000, state: "done", title: "Weekend plans and a job interview", error: null },
  { id: 1, startedAt: now() - 5 * 86_400, ms: 480_000, englishMs: 12_000, doneMs: 480_000, state: "short", title: "", error: null },
  { id: 0, startedAt: now() - 12 * 86_400, ms: 1_800_000, englishMs: 900_000, doneMs: 1_800_000, state: "done", title: "A film the other person liked", error: null },
];

const rtLine = (atMs: number, said: string, review: Partial<SaidLine> = {}): SaidLine => ({ atMs, said, reviewed: true, mistakes: [], better: "", note: "", phrase: "", meaning: "", help: 0, ...review });
const rtLines: SaidLine[] = [
  rtLine(12_000, "Hey, how was your weekend?"),
  rtLine(64_000, "Yesterday I ⟦go⟧ to the interview and it was very very long.", {
    mistakes: [{ wrong: "go", right: "went", why: "It happened yesterday, so the past tense." }],
    better: "I ⟦had⟧ the interview yesterday, and it ⟦went on forever⟧.",
    note: "“Went on forever” is how people complain about something long.",
    phrase: "went on forever",
    meaning: "took far too long",
    help: 25,
  }),
  rtLine(71_000, "They ⟦ask⟧ me ⟦many question⟧ about my last job.", {
    mistakes: [
      { wrong: "ask", right: "asked", why: "You're telling what happened." },
      { wrong: "many question", right: "many questions", why: "More than one, so the plural." },
    ],
    better: "They ⟦asked⟧ me ⟦a lot of questions⟧ about my last job.",
    phrase: "a lot of questions",
    meaning: "many questions",
    help: 22,
  }),
  rtLine(79_000, "I was so nervous that I forgot what I wanted to say."),
  rtLine(312_000, "I think we can meet ⟦at⟧ afternoon, if you are free.", {
    mistakes: [{ wrong: "at", right: "in the", why: "Parts of the day take “in the”." }],
    better: "We could ⟦meet up in the afternoon⟧, if you're free.",
    note: "“Meet up” is what friends say.",
    phrase: "meet up",
    meaning: "to see someone by arrangement",
    help: 21,
  }),
  rtLine(941_000, "I think the weather is very nice, so I want to ⟦make a travel⟧.", {
    mistakes: [{ wrong: "make a travel", right: "take a trip", why: "“Travel” isn't one journey; “a trip” is." }],
    better: "The weather's ⟦lovely⟧, so I want to ⟦take a trip⟧.",
    phrase: "take a trip",
    meaning: "to travel somewhere and come back",
    help: 24,
  }),
  rtLine(1_280_000, "Yeah, totally."),
  rtLine(1_820_000, "I think they will give me the answer in two ⟦week⟧.", {
    mistakes: [{ wrong: "week", right: "weeks", why: "More than one, so the plural." }],
    better: "I should ⟦hear back⟧ in ⟦a couple of weeks⟧.",
    note: "“Hear back” is the usual way to say that an answer comes.",
    phrase: "hear back",
    meaning: "to get an answer",
    help: 23,
  }),
];
const rtUnread = (l: SaidLine) => rtLine(l.atMs, l.said.replace(/[⟦⟧]/g, ""), { reviewed: false });

const rtFeedback: RealTalkFeedback = {
  title: "Weekend plans and a job interview",
  summary: "You kept the conversation going and explained the interview clearly. Most slips were in the past tense when you told a story.",
  focus: "Use the past tense when you tell what happened: “I went”, “they asked”.",
  sinceLast: "“Explain me” is gone. “Very” is still there, 9 times.",
  habits: [
    { word: "very", opener: false, count: 9, alternatives: ["really", "pretty", "super"], note: "" },
    { word: "I think", opener: true, count: 14, alternatives: ["I'd say", "To me", "Probably"], note: "You start most opinions this way." },
  ],
};
/** The older conversation, before its button was pressed: only some sentences were picked. */
let rtOldReviewed = false;

function rtTick() {
  if (!rtNow) return;
  if (!rtNow.paused) rtNow = { ...rtNow, ms: rtNow.ms + 1000, englishMs: rtNow.englishMs + (rtNow.ms % 3000 === 0 ? 1000 : 0), reviewed: Math.floor(rtNow.ms / 10_000) };
  emit("realtalk", rtNow);
}

let rtLoads = 0;
const rtStuck = () => location.search.includes("stuck");

export const realTalkSample = {
  realTalk(): RealTalkPage {
    // Fails twice: React's development mode asks twice.
    if (location.search.includes("offline") && ++rtLoads <= 2) throw "That didn't work.";
    const week = rtSetUp ? rtConversations.filter((c) => c.startedAt > now() - 7 * 86_400) : [];
    return {
      conversations: rtSetUp ? rtConversations.map((c) => ({ ...c })) : [],
      listening: rtNow,
      setUp: rtSetUp,
      modelsReady: rtModels === "ready",
      downloading: rtModels === "downloading",
      downloadError: null,
      shortcutTaken: location.search.includes("taken"),
      weekConversations: week.length,
      weekEnglishMs: week.reduce((a, c) => a + c.englishMs, 0),
      audioStuck: rtStuck(),
    };
  },
  allowMicrophone() {
    rtSetUp = true;
    realTalkSample.prepareRealTalk();
  },
  prepareRealTalk() {
    if (rtModels !== "missing") return;
    rtModels = "downloading";
    const total = 77_691_713;
    let received = 0;
    const timer = window.setInterval(() => {
      received = Math.min(total, received + total / 12);
      const done = received >= total;
      if (done) {
        window.clearInterval(timer);
        rtModels = "ready";
      }
      emit("model-download", { id: "tiny", received, total, state: done ? "done" : "downloading", error: null });
      if (done) emit("conversations", null);
    }, 350);
  },
  startListening() {
    rtNow = { conversationId: 99, ms: 0, englishMs: 0, reviewed: 0, paused: false, silent: false };
    rtTimer = window.setInterval(rtTick, 1000);
    emit("realtalk", rtNow);
  },
  pauseListening(paused: boolean) {
    if (!rtNow) return;
    rtNow = { ...rtNow, paused };
    emit("realtalk", rtNow);
  },
  stopListening() {
    if (!rtNow) return;
    if (rtTimer !== null) window.clearInterval(rtTimer);
    const id = Math.max(...rtConversations.map((c) => c.id)) + 1;
    rtConversations = [{ id, startedAt: now(), ms: rtNow.ms, englishMs: rtNow.englishMs, doneMs: rtNow.ms, state: rtNow.englishMs < 30_000 ? "short" : "asking", title: "", error: null }, ...rtConversations];
    rtNow = null;
    emit("realtalk", null);
    emit("conversations", null);
  },
  conversation(id: number): ConversationDetail {
    const c = rtConversations.find((x) => x.id === id);
    if (!c) throw "That conversation isn't there any more.";
    const feedback = c.state !== "done" ? null : id === 0 ? { ...rtFeedback, title: c.title, sinceLast: "" } : rtFeedback;
    const lines =
      id === 0 && !rtOldReviewed
        ? rtLines.map((l, i) => (i === 1 || i === 5 ? { ...l, reviewed: false } : rtUnread(l)))
        : c.state === "done"
          ? rtLines
          : c.state === "short"
            ? [rtUnread(rtLines[0])]
            : rtLines.map((l, i) => (c.state !== "processing" && i < 3 ? l : rtUnread(l)));
    const stuck = rtStuck() && c.state === "processing";
    const error = stuck ? "Part of the audio couldn't be saved yet. Free some space on this computer, then try again." : c.error;
    return { ...c, error, feedback, lines, audioLeft: c.state === "processing" || rtStuck() };
  },
  retryRealTalk() {
    emit("conversations", null);
  },
  reviewConversation(id: number) {
    rtOldReviewed = rtOldReviewed || id === 0;
    emit("conversations", null);
  },
  deleteConversation(id: number) {
    rtConversations = rtConversations.filter((c) => c.id !== id);
    emit("conversations", null);
  },
  addSaidWord(w: SaidWord): SavedWord {
    let saved = savedWords.find((x) => x.text.toLowerCase() === w.text.trim().toLowerCase());
    if (!saved) {
      saved = { id: Math.max(0, ...savedWords.map((x) => x.id)) + 1, text: w.text.trim(), headword: w.headword, ipa: w.ipa, meaning: w.meaning, note: "", explanation: w.explanation, addedAt: now(), level: "new", dueAt: null, reviews: 0, contexts: [] };
      savedWords.unshift(saved);
    }
    if (!saved.contexts.some((c) => c.sentence === w.sentence))
      saved.contexts.unshift({ itemId: null, itemTitle: "Real Talk", path: null, idx: w.conversationId, sentence: w.sentence, fromAi: true, realTalk: true, typed: "", startMs: 0, endMs: 0, sentenceStartMs: 0, sentenceEndMs: 0, addedAt: now() });
    emit("words", null);
    return { ...saved };
  },
};

export const sample = {
  ...speakSample,
  ...realTalkSample,
  learners,

  search(term: string): Listing[] {
    const t = term.toLowerCase();
    return learners.filter((l) => l.title.toLowerCase().includes(t) || l.author.toLowerCase().includes(t) || t.length < 3);
  },

  chart(genre: number | null): Listing[] {
    return learners
      .slice()
      .reverse()
      .map((l) => ({ ...l, feedUrl: null, note: genre ? "Education" : "Language Learning" }));
  },

  openListing(l: Listing): number {
    return (shows.find((s) => s.appleId === l.appleId || s.title === l.title) ?? makeShow(l, false)).id;
  },

  addFeed(url: string): number {
    if (!/^https?:\/\//.test(url)) throw new Error("A feed link starts with http:// or https://");
    return makeShow({ appleId: null, title: "A show from a feed link", author: "", feedUrl: url, artworkUrl: null, note: null }, false).id;
  },

  showPage(id: number): ShowPage {
    const show = shows.find((s) => s.id === id);
    if (!show) throw notFound("show");
    return { show: { ...show }, episodes: episodes.filter((e) => e.showId === id).map((e) => ({ ...e, artworkUrl: e.artworkUrl ?? show.artworkUrl, practice: practiceOf(e.itemId) })) };
  },

  subscribe(id: number, on: boolean) {
    const show = shows.find((s) => s.id === id);
    if (show) show.subscribed = on;
  },

  newEpisodes: (): NewEpisode[] =>
    shows
      .filter((s) => s.subscribed)
      .flatMap((s) => {
        const started = (e: Episode) => attempts.some((a) => a.itemId === e.itemId);
        const e = episodes.filter((e) => e.showId === s.id && !started(e)).sort((a, b) => (b.publishedAt ?? 0) - (a.publishedAt ?? 0))[0];
        return e ? [{ ...e, artworkUrl: e.artworkUrl ?? s.artworkUrl, showTitle: s.title }] : [];
      })
      .sort((a, b) => (b.publishedAt ?? 0) - (a.publishedAt ?? 0))
      .slice(0, 3),
  subscribed: (): Show[] => shows.filter((s) => s.subscribed).map((s) => ({ ...s })),

  episodePage(id: number): EpisodePage {
    const episode = episodes.find((e) => e.id === id);
    if (!episode) throw notFound("episode");
    const show = shows.find((s) => s.id === episode.showId)!;
    const item = items.find((i) => i.id === episode.itemId) ?? null;
    return {
      episode: { ...episode, artworkUrl: episode.artworkUrl ?? show.artworkUrl, practice: practiceOf(episode.itemId) },
      show: { ...show },
      item: item && { ...item, practice: practiceOf(item.id) },
    };
  },

  download(episodeId: number): number {
    const ep = episodes.find((e) => e.id === episodeId);
    if (!ep) throw notFound("episode");
    if (ep.itemId && ep.itemState !== "failed") return ep.itemId;
    const item = addItem(ep, "downloading", null);
    item.addedAt = now();
    const total = ep.audioBytes ?? 8_000_000;
    let received = 0;
    emit("library", null);
    timers.set(
      item.id,
      window.setInterval(() => {
        received = Math.min(total, received + total / 15);
        emit("download", { itemId: item.id, received, total });
        if (received >= total) {
          window.clearInterval(timers.get(item.id));
          timers.delete(item.id);
          item.state = "ready";
          ep.itemState = "ready";
          emit("library", null);
        }
      }, 200),
    );
    return item.id;
  },

  cancel(itemId: number): boolean {
    const t = timers.get(itemId);
    if (t === undefined) return false;
    window.clearInterval(t);
    timers.delete(itemId);
    sample.remove(itemId);
    return true;
  },

  library: (): LibraryPage => ({
    items: items
      .slice()
      .sort((a, b) => (b.lastPractisedAt ?? b.addedAt) - (a.lastPractisedAt ?? a.addedAt))
      .map((i) => ({ ...i, practice: practiceOf(i.id) })),
    downloadsBytes: items.filter((i) => !i.ownFile && i.state === "ready").reduce((n, i) => n + (i.bytes ?? 0), 0),
  }),

  item(id: number): Item {
    const item = items.find((i) => i.id === id);
    if (!item) throw notFound("item");
    return { ...item, practice: practiceOf(item.id) };
  },

  addFiles: (): Added => ({ ids: [], skipped: [] }),

  remove(id: number) {
    const at = items.findIndex((i) => i.id === id);
    if (at < 0) return;
    const [item] = items.splice(at, 1);
    const ep = episodes.find((e) => e.id === item.episodeId);
    if (ep) {
      ep.itemId = null;
      ep.itemState = null;
    }
    emit("library", null);
  },

  models: (): ModelInfo[] => [
    { id: "base.en", name: "Fast", bytes: 147_964_211, installed: modelInstalled, available: true, path: "(browser preview)/models/ggml-base.en.bin" },
    { id: "small.en", name: "Accurate", bytes: 487_614_201, installed: false, available: false, path: "(browser preview)/models/ggml-small.en.bin" },
  ],

  downloadModel(): Promise<void> {
    return new Promise((resolve) => {
      let received = 0;
      const total = 147_964_211;
      const t = window.setInterval(() => {
        received = Math.min(total, received + total / 12);
        const done = received >= total;
        emit("model-download", { id: "base.en", received, total, state: done ? "done" : "downloading", error: null });
        if (done) {
          window.clearInterval(t);
          modelInstalled = true;
          resolve();
        }
      }, 200);
    });
  },

  deleteModel() {
    modelInstalled = false;
  },

  // A pretend account: signing in "opens the browser" and comes back after two seconds.
  account: (): Account | null => sampleAccount,

  signIn(provider: Provider): Promise<Account | null> {
    return new Promise((resolve) => {
      const t = window.setTimeout(() => {
        cancelSampleSignIn = null;
        sampleAccount = { id: 1, name: "Alex Lin", email: provider === "google" ? "alex@example.com" : "x7k2@privaterelay.appleid.com", plan: "free", provider };
        emit("account", sampleAccount);
        resolve(sampleAccount);
      }, 2000);
      cancelSampleSignIn = () => {
        window.clearTimeout(t);
        resolve(null);
      };
    });
  },

  cancelSignIn() {
    cancelSampleSignIn?.();
    cancelSampleSignIn = null;
  },

  // Pretend AI: connecting ChatGPT "opens the browser" and comes back after two seconds.
  aiStatus(): AiStatus {
    const eksigo = eksigoNow();
    sampleAi = { ...sampleAi, eksigo, using: sampleAi.using === "eksigo" && !eksigo?.agreed ? (sampleAi.chatgpt ? "chatgpt" : null) : sampleAi.using };
    return sampleAi;
  },

  aiChoose(provider: AiProvider): AiStatus {
    const eksigo = eksigoNow();
    sampleAi = { ...sampleAi, using: provider, eksigo: eksigo && { ...eksigo, agreed: eksigo.agreed || provider === "eksigo" } };
    emit("ai", sampleAi);
    return sampleAi;
  },

  // Pretend payment: paid after six seconds.
  aiBuy(interval: "month" | "year") {
    window.setTimeout(() => {
      const next = new Date();
      next.setMonth(next.getMonth() + 1);
      const eksigo = eksigoNow();
      if (eksigo) sampleAi = { ...sampleAi, eksigo: { ...eksigo, source: "plan", state: "ready", usedPercent: 0, resetsAt: next.toISOString(), plan: samplePlan(interval) } };
    }, 6000);
  },

  aiConnect(): Promise<AiStatus | null> {
    return new Promise((resolve) => {
      const t = window.setTimeout(() => {
        cancelSampleAi = null;
        sampleAi = { ...sampleAi, using: "chatgpt", chatgpt: { email: "alex@example.com", plan: "plus", limited: false, reconnect: false, model: "gpt-5-mini", chosen: false } };
        emit("ai", sampleAi);
        resolve(sampleAi);
      }, 2000);
      cancelSampleAi = () => {
        window.clearTimeout(t);
        resolve(null);
      };
    });
  },

  aiCancel() {
    cancelSampleAi?.();
    cancelSampleAi = null;
  },

  async aiDisconnect(): Promise<AiStatus> {
    await new Promise((r) => setTimeout(r, 300));
    sampleAi = { ...sampleAi, chatgpt: null, using: sampleAi.eksigo?.agreed ? "eksigo" : null };
    emit("ai", sampleAi);
    return sampleAi;
  },

  async aiModels(): Promise<AiModel[]> {
    await new Promise((r) => setTimeout(r, 500));
    return [
      { slug: "gpt-5-mini", name: "GPT-5 mini", small: true },
      { slug: "gpt-5-nano", name: "GPT-5 nano", small: true },
      { slug: "gpt-5", name: "GPT-5", small: false },
      { slug: "gpt-5-pro", name: "GPT-5 pro", small: false },
    ];
  },

  async aiSetModel(model: string | null): Promise<AiStatus> {
    if (sampleAi.chatgpt) sampleAi = { ...sampleAi, chatgpt: { ...sampleAi.chatgpt, model: model ?? "gpt-5-mini", chosen: model !== null } };
    emit("ai", sampleAi);
    return sampleAi;
  },

  async aiExplain(lang: string, text: string, sentence: string, lookUp: boolean, question: string | null, onText: (t: string) => void): Promise<string> {
    askSampleAi();
    const answer = question
      ? `可以这样理解：“${text}” 强调的是把事情做完的过程。比如 She always follows through on her promises（她答应的事总会做到）。`
      : !lookUp || sentence
        ? `这里的 “${text}” 指把已经开始或答应的事真正做完，而不是半途而废。常见搭配：follow through on a plan / a promise。`
        : text === "recieve"
          ? "→ receive\n\n“receive” 的意思是“收到”。"
          : (SAMPLE_LOOK_UP[lang] ?? SAMPLE_LOOK_UP.zh).replace(/held up/g, text);
    await pretendWriting(answer, onText);
    const talk = sampleTalks.find((t) => t.lang === lang && t.text === text && t.sentence === sentence);
    if (talk) talk.said.push({ question: question ?? "", answer });
    else sampleTalks.push({ lang, text, sentence, said: [{ question: question ?? "", answer }] });
    return answer;
  },

  async wordsTalk(lang: string, text: string, sentence: string): Promise<Exchange[]> {
    return [...(sampleTalks.find((t) => t.lang === lang && t.text === text && t.sentence === sentence)?.said ?? [])];
  },
  async wordTalks(text: string): Promise<WordTalk[]> {
    return sampleTalks.filter((t) => t.text.toLowerCase() === text.toLowerCase());
  },
  async lookups(): Promise<string[]> {
    return sampleLookups;
  },
  async rememberLookup(text: string) {
    sampleLookups = [text, ...sampleLookups.filter((t) => t !== text)];
  },
  /** Simpler than the real one (Rust: lookups.rs). */
  async searchLookups(lang: string, query: string): Promise<FoundTalk[]> {
    const words = query.toLowerCase().replace(/’/g, "'").match(/[\p{L}\p{N}'-]+/gu) ?? [];
    if (!words.length) return [];
    const any = new RegExp(`(${words.join("|").replace(/'/g, "['’]")})`, "gi");
    const pieces = (text: string) => text.split(any).map((text, i) => ({ text, hit: i % 2 === 1 })).filter((p) => p.text);
    const has = (text: string) => words.every((w) => text.toLowerCase().replace(/’/g, "'").includes(w));
    const all = [...sampleLookups.map((text) => ({ text, sentence: "" })), ...sampleTalks.filter((t) => t.sentence)];
    const found = all.flatMap(({ text, sentence }) => {
      const title = pieces(text);
      if (has(text)) return [{ rank: 0, text, sentence, at: 0, title, excerpt: [] as Piece[] }];
      const said = sampleTalks.find((t) => t.lang === lang && t.text === text && t.sentence === sentence)?.said ?? [];
      const asked = said.findIndex((e) => has(`${text} ${e.question}`));
      const at = asked >= 0 ? asked : said.findIndex((e) => has(`${text} ${e.answer}`));
      if (at < 0) return [];
      return [{ rank: asked >= 0 ? 1 : 2, text, sentence, at, title, excerpt: pieces(asked >= 0 ? said[at].question : said[at].answer) }];
    });
    return found.sort((a, b) => a.rank - b.rank);
  },
  async clearLookups() {
    sampleLookups = [];
    sampleTalks = sampleTalks.filter((t) => t.sentence || savedWords.some((w) => w.text.toLowerCase() === t.text.toLowerCase()));
  },

  async aiThread(itemId: number, attemptId: number | null, idx: number): Promise<AiMessage[]> {
    return sampleThreads.get(`${itemId}|${attemptId}|${idx}`) ?? [];
  },

  async aiAsked(itemId: number, attemptId: number | null): Promise<number[]> {
    const prefix = `${itemId}|${attemptId}|`;
    return [...sampleThreads.keys()].filter((k) => k.startsWith(prefix)).map((k) => Number(k.slice(prefix.length)));
  },

  async aiAsk(itemId: number, attemptId: number | null, idx: number, question: string, why: boolean, onText: (t: string) => void): Promise<AiMessage> {
    askSampleAi();
    let m: AiMessage;
    if (why) {
      await new Promise((r) => setTimeout(r, 1500));
      m = {
        id: Date.now(),
        question: "Why did I miss this?",
        answer: "",
        why: {
          items: [
            { reason: "newWord", original: "follow through", typed: "follow true", said: "/ˌfɒləʊ ˈθruː/", meaning: "坚持做完", why: "两个词你都听到了，但 follow through 是一个短语动词，不认识它就容易把 through 听成 true。" },
            { reason: "soundsDifferent", original: "don't have to", typed: "_", said: "/ˈdəʊn ˈhæftə/", why: "三个词连成一口气：don't 的 t 不发音，have to 读成 “haf-ta”，听起来只有两个音节。", meaning: "" },
          ],
        },
      };
    } else {
      const answer = /grammar|语法/i.test(question)
        ? "这是一个比较句：were about twice as likely to do something，“做某事的可能性大约是两倍”。主语是 People who wrote down their plans，who 引导定语从句修饰 People。"
        : "delay 只是“推迟”，可能有正当理由，比如 The flight was delayed。procrastinate 是明知该做却一拖再拖，带一点自责的意味。";
      m = { id: Date.now(), question, why: null, answer: await pretendWriting(answer, onText) };
    }
    const key = `${itemId}|${attemptId}|${idx}`;
    sampleThreads.set(key, [...(sampleThreads.get(key) ?? []), m]);
    return m;
  },

  async aiReview(): Promise<EpisodeReview | null> {
    askSampleAi();
    await new Promise((r) => setTimeout(r, 2500));
    return {
      summary: "听得不错。漏听的地方几乎都不是生词，而是快语速下的连读、弱读和吞音。",
      patterns: [
        { reason: "soundsDifferent", count: 3, words: ["have to", "going to"], explanation: "这些词你都认识，连读后才没听出来：have to 读成 haf-ta，going to 读成 gonna。", sentences: [1, 2] },
        { reason: "newWord", count: 2, words: ["procrastinate", "follow through"], explanation: "音节都听到了，只是还不认识这些词。", sentences: [1, 3] },
        { reason: "didntCatch", count: 1, words: ["sixty-six"], explanation: "数字说得快，又只出现一次。", sentences: [2] },
      ],
      next: "用 0.85× 再听这几句，先跟着读一遍再听写。",
    };
  },

  // Pretend sync: synced two minutes ago while signed in; Sync now takes a second.
  syncStatus: (): SyncStatus => ({ ...sampleSync, state: sampleAccount ? sampleSync.state : "off", first: false }),

  async syncNow(): Promise<SyncStatus> {
    if (!sampleAccount) return sample.syncStatus();
    sampleSync = { ...sampleSync, state: "syncing" };
    emit("sync", sample.syncStatus());
    await new Promise((r) => setTimeout(r, 1000));
    sampleSync = { ...sampleSync, state: "synced", last: Date.now() };
    emit("sync", sample.syncStatus());
    return sample.syncStatus();
  },

  heard: (): Heard[] =>
    sampleAccount
      ? [
          { audioUrl: "https://sample/dawn.mp3", feedUrl: null, guid: null, title: "A market that only opens at dawn", show: "Slow Stories", artworkUrl: null, durationS: 1080, positionS: 1080, finished: true, listenedAt: Date.now() - 3 * 3600_000, practised: false },
          { audioUrl: "https://sample/octopus.mp3", feedUrl: null, guid: null, title: "How octopuses taste with their arms", show: "Small Science", artworkUrl: null, durationS: 1860, positionS: 724, finished: false, listenedAt: Date.now() - 4 * 3600_000, practised: false },
          { audioUrl: "https://sample/libraries.mp3", feedUrl: null, guid: null, title: "The quiet economics of public libraries", show: "Ordinary Money", artworkUrl: null, durationS: 1620, positionS: 1620, finished: true, listenedAt: Date.now() - 26 * 3600_000, practised: true },
        ]
      : [],

  heardEpisode(): number {
    throw new Error("Practising a phone episode needs the app: the sample has no feeds to read.");
  },

  async signOut() {
    await new Promise((r) => setTimeout(r, 300));
    sampleAccount = null;
    emit("account", null);
  },

  translationModel: (): TranslationModel => ({ id: "hy-mt-1.5", name: "HY-MT 1.5", bytes: 1_133_080_512, installed: translationInstalled, downloading: false }),

  downloadTranslation(): Promise<void> {
    return new Promise((resolve) => {
      let received = 0;
      const total = 1_133_080_512;
      const t = window.setInterval(() => {
        received = Math.min(total, received + total / 20);
        const done = received >= total;
        emit("model-download", { id: "hy-mt-1.5", received, total, state: done ? "done" : "downloading", error: null });
        if (done) {
          window.clearInterval(t);
          translationInstalled = true;
          resolve();
        }
      }, 200);
    });
  },

  async translate(text: string): Promise<Translation> {
    if (!translationInstalled) return { text: null, missing: true };
    await new Promise((r) => setTimeout(r, 400));
    return { text: SAMPLE_TRANSLATIONS[text.toLowerCase().trim()] ?? "（机器翻译）", missing: false };
  },

  transcriptStatus(itemId: number): TranscriptStatus {
    const item = items.find((i) => i.id === itemId);
    const t = transcripts.get(itemId);
    return {
      itemId,
      title: item?.title ?? "",
      state: t?.state ?? "none",
      doneMs: t?.doneMs ?? 0,
      durationMs: item?.durationS ? item.durationS * 1000 : null,
      sentences: t?.sentences.length ?? 0,
      error: null,
    };
  },

  sentences: (itemId: number): Sentence[] => transcripts.get(itemId)?.sentences ?? [],

  saveListenPosition(itemId: number, ms: number) {
    const item = items.find((i) => i.id === itemId);
    if (item) item.listenMs = Math.round(ms);
  },

  saveThumbnail(itemId: number, dataUrl: string) {
    const item = items.find((i) => i.id === itemId);
    if (item) item.artworkUrl = dataUrl;
    emit("library", null);
  },

  async transcribe(itemId: number) {
    const item = items.find((i) => i.id === itemId);
    if (!item || transcripts.get(itemId)?.state === "running") return;
    const duration = (item.durationS ?? 300) * 1000;
    const t = { state: "queued" as TranscriptStatus["state"], sentences: [] as Sentence[], doneMs: 0 };
    transcripts.set(itemId, t);
    const update = () => {
      item.transcriptState = t.state;
      item.transcriptDoneMs = t.doneMs;
      emit("transcript", sample.transcriptStatus(itemId));
    };
    update();
    if (!modelInstalled) {
      t.state = "model";
      update();
      await sample.downloadModel();
    }
    t.state = "running";
    update();
    const timer = window.setInterval(() => {
      t.doneMs = Math.min(duration, t.doneMs + (t.doneMs === 0 ? 30_000 : 90_000));
      t.sentences = makeSentences(duration, t.doneMs, item.path === videoItem.path ? VIDEO_TEXT : SAMPLE_TEXT);
      if (t.doneMs >= duration) {
        t.state = "done";
        window.clearInterval(timer);
      }
      update();
    }, 700);
  },

  startDictation(itemId: number, again: boolean): Session {
    let a = attempts.find((x) => x.itemId === itemId && x.finishedAt === null);
    if (a && again) a.finishedAt = now();
    if (!a || again) {
      a = { id: attempts.length + 1, itemId, startedAt: now(), updatedAt: now(), finishedAt: null, position: 0, seconds: 0 };
      attempts.push(a);
      answers.set(a.id, new Map());
    }
    emit("practice", null);
    return sample.session(a.id);
  },

  session(attemptId: number): Session {
    const a = attemptById(attemptId);
    const list = [...(answers.get(a.id)?.values() ?? [])].sort((x, y) => x.idx - y.idx);
    const flagged = flaggedOf(a.id);
    // As the desktop decides (dictation.rs TO_PHONE): the learner's pick, else flags and real mistakes, not spelling slips.
    const toPhone = list
      .filter((n) => (n.kind === "typed" && n.credit < n.total) || flagged.includes(n.idx))
      .filter((n) => phonePicks.get(a.id)?.get(n.idx) ?? (flagged.includes(n.idx) || n.credit + n.spelling * 0.5 < n.total))
      .map((n) => n.idx);
    return { attempt: { ...a }, answers: list, flagged, toPhone };
  },

  // Word practice, with fixed intervals instead of FSRS.
  progress(): Progress {
    const iso = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    const today = new Date();
    today.setHours(12, 0, 0, 0);
    const monday = new Date(today.getTime() - ((today.getDay() + 6) % 7) * 86_400_000);
    const from = new Date(monday.getTime() - 52 * 7 * 86_400_000);
    // A made-up year that starts slowly and gets more regular.
    const days: Progress["days"] = [];
    for (let t = from.getTime(), i = 0; t <= today.getTime(); t += 86_400_000, i++) {
      const r = Math.abs(Math.sin(i * 12.9898) * 43758.5453) % 1;
      if (r < 0.75 - (i / 371) * 0.45) continue;
      const minutes = Math.round(5 + r * 55);
      days.push({ day: iso(new Date(t)), seconds: minutes * 60 });
    }
    const weeks = Array.from({ length: 12 }, (_, i) => ({
      start: iso(new Date(monday.getTime() - (11 - i) * 7 * 86_400_000)),
      accuracy: 0.62 + i * 0.016 + (i % 3 === 1 ? -0.02 : 0),
      sentences: 80 + i * 6,
    }));
    const recent = days.filter((d) => d.day >= iso(new Date(today.getTime() - 6 * 86_400_000)));
    return {
      streak: 4,
      bestStreak: 19,
      weekSeconds: recent.reduce((n, d) => n + d.seconds, 0),
      monthAccuracy: 0.79,
      lastMonthAccuracy: 0.73,
      wordsKnown: savedWords.filter((w) => w.level === "known").length,
      wordsTotal: savedWords.length,
      from: iso(from),
      yearSeconds: days.reduce((n, d) => n + d.seconds, 0),
      days,
      weeks,
      mishear: {
        sentences: 412,
        missed: 236,
        kinds: [
          { kind: "linked", count: 74, examples: ["want to", "kind of", "a lot of", "going to"] },
          { kind: "small", count: 61, examples: ["the", "to", "of", "it's"] },
          { kind: "stretch", count: 38, examples: ["and that's why we …", "if you think about …"] },
          { kind: "endings", count: 27, examples: ["walked", "plans", "habits"] },
          { kind: "other", count: 22, examples: ["ambitious", "boring", "fade"] },
          { kind: "numbers", count: 9, examples: ["fifteen", "2019"] },
          { kind: "names", count: 5, examples: ["neil", "sam"] },
        ],
        words: [
          { word: "the", count: 18 },
          { word: "to", count: 15 },
          { word: "of", count: 11 },
          { word: "and", count: 9 },
          { word: "want", count: 6 },
          { word: "it's", count: 5 },
          { word: "habits", count: 4 },
          { word: "going", count: 3 },
        ],
      },
    };
  },
  listened(seconds: number): number {
    listenedToday += Math.max(0, Math.round(seconds));
    return listenedToday;
  },
  week(): Week {
    const minutes = [20, 40, 0, 50, 30, 15, 25];
    const days = minutes.map((m, i) => {
      const d = new Date(Date.now() - (6 - i) * 86_400_000);
      const day = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
      return { day, seconds: m * 60 };
    });
    return { days, streak: 4, wordsStarted: 5 };
  },
  practiceCounts(): PracticeCounts {
    const t = now();
    const due = savedWords.filter((w) => w.level !== "new" && (w.dueAt ?? 0) <= t).length;
    const fresh = Math.min(10, savedWords.filter((w) => w.level === "new").length);
    return { due, new: fresh, total: due + fresh };
  },
  practiceQueue(): PracticeItem[] {
    const t = now();
    const due = savedWords.filter((w) => w.level !== "new" && (w.dueAt ?? 0) <= t).sort((a, b) => (a.dueAt ?? 0) - (b.dueAt ?? 0));
    const fresh = savedWords.filter((w) => w.level === "new").sort((a, b) => a.addedAt - b.addedAt);
    const answerOf = (w: SavedWord) => w.note || w.meaning.split("\n")[0];
    return [...due, ...fresh].slice(0, 20).map((w) => {
      const c = w.contexts[0];
      const i = c.sentence.toLowerCase().indexOf(w.text.toLowerCase());
      const others = [...new Set(savedWords.filter((o) => o.id !== w.id).map(answerOf))].sort(() => Math.random() - 0.5).slice(0, 3);
      return {
        word: { ...w },
        context: c,
        gap: i >= 0 ? [c.sentence.slice(0, i), c.sentence.slice(i, i + w.text.length), c.sentence.slice(i + w.text.length)] : null,
        answer: answerOf(w),
        choices: others.length === 3 ? [...others, answerOf(w)].sort(() => Math.random() - 0.5) : [],
        next: NEXT,
      };
    });
  },
  practiceCheck(expected: string, typed: string): boolean {
    const e = looseWords(expected);
    return e.length > 0 && e.join(" ") === looseWords(typed).join(" ");
  },
  practiceGrade(a: GradeArgs): Graded {
    const w = savedWords.find((x) => x.id === a.wordId)!;
    w.level = (["learning", "learning", "familiar", "known"] as Level[])[a.grade - 1];
    w.dueAt = now() + NEXT[a.grade - 1];
    w.reviews += 1;
    emit("words", null);
    return { level: w.level, dueAt: w.dueAt };
  },
  practiceKnow(id: number): Graded {
    const w = savedWords.find((x) => x.id === id)!;
    w.level = "known";
    w.dueAt = now() + 365 * 86_400;
    emit("words", null);
    return { level: w.level, dueAt: w.dueAt };
  },

  // Settings › Dictionaries and Storage.
  async dictionaries(): Promise<DictionaryList> {
    await wait(300);
    return { dictionaries: SAMPLE_DICTS.map((d) => ({ ...d, ...installedDicts.get(d.lang) })), offline: false };
  },
  async updateDictionary(lang: string) {
    await wait(1200);
    const d = SAMPLE_DICTS.find((x) => x.lang === lang)!;
    installedDicts.set(lang, { installedVersion: d.latestVersion, installedBytes: d.downloadBytes * 3 });
  },
  async removeDictionary(lang: string) {
    installedDicts.delete(lang);
  },
  storage(): StorageUsage {
    return {
      dataDir: "~/Library/Application Support/com.eksigo.desktop",
      episodes: 6,
      episodesBytes: 412e6,
      ownFiles: 2,
      ownFilesBytes: 96e6,
      modelsBytes: 148e6,
      dictionariesBytes: [...installedDicts.values()].reduce((n, d) => n + (d.installedBytes ?? 0), 0),
      databaseBytes: 3.4e6,
    };
  },

  // A few words, so the look-up card has something to show in a browser.
  lookup(text: string, lang = "zh"): Lookup {
    const words = text.toLowerCase().replace(/[^a-z' \-]/g, " ").split(/\s+/).filter(Boolean);
    const query = words.join(" ");
    const get = (w: string) => {
      const base = SAMPLE_FORMS[w] ?? w;
      const m = SAMPLE_WORDS_BY_LANG[base]?.[lang] ?? SAMPLE_DICT[base];
      return m ? { headword: base, ipa: m[0], meaning: m[1], definition: m[2] } : null;
    };
    if (words.length === 1) {
      const e = get(words[0]);
      return { query, entry: e, whole: !!e, words: [], source: dictSource(lang) };
    }
    let entry = get(query);
    const whole = !!entry;
    for (let len = words.length - 1; !entry && len >= 2; len--)
      for (let i = 0; !entry && i + len <= words.length; i++) entry = get(words.slice(i, i + len).join(" "));
    return { query, entry, whole, words: words.map((w) => ({ text: w, entry: get(w) })), source: dictSource(lang) };
  },

  addLookedUp(w: LookedUpWord): SavedWord {
    let saved = savedWords.find((x) => x.text.toLowerCase() === w.text.trim().toLowerCase());
    if (!saved) {
      saved = { ...w, id: Math.max(0, ...savedWords.map((x) => x.id)) + 1, text: w.text.trim(), addedAt: now(), level: "new", dueAt: null, reviews: 0, contexts: [] };
      savedWords.unshift(saved);
    }
    saved.explanation ||= w.explanation;
    const sentence = w.sentence || saved.text;
    if (!saved.contexts.some((c) => c.sentence === sentence)) {
      saved.contexts = saved.contexts.filter((c) => !(c.lookedUp && c.sentence === saved.text));
      saved.contexts.unshift({ itemId: null, itemTitle: null, path: null, idx: saved.contexts.length, sentence, fromAi: true, lookedUp: true, typed: "", startMs: 0, endMs: 0, sentenceStartMs: 0, sentenceEndMs: 0, addedAt: now() });
    }
    emit("words", null);
    return { ...saved };
  },

  wordTimes(itemId: number, idx: number): [number, number][] {
    const s = transcripts.get(itemId)?.sentences[idx];
    if (!s) return [];
    const n = s.text.split(/\s+/).filter(Boolean).length;
    const step = (s.endMs - s.startMs) / Math.max(1, n);
    return Array.from({ length: n }, (_, i) => [Math.round(s.startMs + i * step), Math.round(s.startMs + (i + 1) * step)]);
  },

  addWord(w: NewWord): SavedWord {
    let saved = savedWords.find((x) => x.text.toLowerCase() === w.text.trim().toLowerCase());
    if (!saved) {
      saved = {
        id: Math.max(0, ...savedWords.map((x) => x.id)) + 1,
        text: w.text.trim(),
        headword: w.headword,
        ipa: w.ipa,
        meaning: w.meaning,
        note: w.note.trim(),
        explanation: w.explanation?.trim() ?? "",
        addedAt: now(),
        level: "new",
        dueAt: null,
        reviews: 0,
        contexts: [],
      };
      savedWords.unshift(saved);
    } else if (!saved.note) saved.note = w.note.trim();
    const item = items.find((i) => i.id === w.itemId);
    const s = transcripts.get(w.itemId)?.sentences[w.idx];
    const times = sample.wordTimes(w.itemId, w.idx);
    const fromAi = !!w.aiSentence?.trim();
    if (s && !saved.contexts.some((c) => c.itemId === w.itemId && c.idx === w.idx))
      saved.contexts.unshift({
        itemId: w.itemId,
        itemTitle: item?.title ?? null,
        path: fromAi ? null : (item?.path ?? null),
        idx: w.idx,
        sentence: fromAi ? w.aiSentence!.trim() : s.text,
        fromAi,
        typed: w.typed,
        startMs: times[w.from]?.[0] ?? s.startMs,
        endMs: times[w.to]?.[1] ?? s.endMs,
        sentenceStartMs: s.startMs,
        sentenceEndMs: s.endMs,
        addedAt: now(),
      });
    emit("words", null);
    return { ...saved };
  },
  words: (): SavedWord[] => savedWords.map((w) => ({ ...w })).sort((a, b) => b.addedAt - a.addedAt),
  wordSaved: (text: string): number | null => savedWords.find((x) => x.text.toLowerCase() === text.trim().toLowerCase())?.id ?? null,
  setWordNote(id: number, note: string) {
    const w = savedWords.find((x) => x.id === id);
    if (w) w.note = note.trim();
    emit("words", null);
  },
  removeWord(id: number) {
    const i = savedWords.findIndex((x) => x.id === id);
    if (i >= 0) savedWords.splice(i, 1);
    emit("words", null);
  },

  missedSentences(): MissedSentence[] {
    const latest = new Map<number, Attempt>();
    for (const a of attempts) if (!latest.has(a.itemId) || latest.get(a.itemId)!.startedAt <= a.startedAt) latest.set(a.itemId, a);
    const out: MissedSentence[] = [];
    for (const a of [...latest.values()].sort((x, y) => y.startedAt - x.startedAt)) {
      const item = items.find((i) => i.id === a.itemId);
      const s = sample.session(a.id);
      for (const n of s.answers) {
        const sen = transcripts.get(a.itemId)?.sentences[n.idx];
        if (!item?.path || !sen || !s.toPhone?.includes(n.idx)) continue;
        out.push({ itemId: a.itemId, attemptId: a.id, title: item.title, source: item.source, artworkUrl: item.artworkUrl ?? null, path: item.path, startMs: sen.startMs, endMs: sen.endMs, answeredAt: a.updatedAt, answer: n });
      }
    }
    return out;
  },

  toPhone(attemptId: number, idx: number, send: boolean): number[] | null {
    if (!phonePicks.has(attemptId)) phonePicks.set(attemptId, new Map());
    phonePicks.get(attemptId)!.set(idx, send);
    emit("practice", null);
    return sample.session(attemptId).toPhone ?? null;
  },

  flag(attemptId: number, idx: number, on: boolean) {
    if (!flags.has(attemptId)) flags.set(attemptId, new Set());
    if (on) flags.get(attemptId)!.add(idx);
    else flags.get(attemptId)!.delete(idx);
    emit("practice", null);
  },

  answer(attemptId: number, idx: number, kind: AnswerKind, typed: string, plays: number, seconds: number): Answer {
    const a = attemptById(attemptId);
    const original = transcripts.get(a.itemId)?.sentences[idx]?.text;
    if (original === undefined) throw new Error(`Sentence ${idx + 1} isn't transcribed yet.`);
    const comparison = kind === "typed" ? roughCompare(original, typed) : kind === "known" ? { ...roughCompare(original, original), typed: [] } : null;
    const ans: Answer = {
      idx,
      kind,
      original,
      typed: kind === "typed" ? typed.trim() : "",
      plays,
      credit: comparison?.credit ?? 0,
      total: comparison?.total ?? 0,
      spelling: 0,
      comparison,
    };
    answers.get(a.id)!.set(idx, ans);
    sample.savePosition(attemptId, idx + 1, seconds);
    return ans;
  },

  markAds(attemptId: number, from: number, to: number, seconds: number) {
    for (let i = from; i < to; i++) sample.answer(attemptId, i, "ad", "", 0, 0);
    sample.savePosition(attemptId, to, seconds);
  },

  savePosition(attemptId: number, position: number, seconds: number) {
    const a = attemptById(attemptId);
    a.position = position;
    a.seconds += Math.min(180, Math.max(0, seconds));
    a.updatedAt = now();
    const item = items.find((i) => i.id === a.itemId);
    if (item) item.lastPractisedAt = now();
    emit("practice", null);
  },

  finishDictation(attemptId: number): Summary {
    const a = attemptById(attemptId);
    a.finishedAt ??= now();
    emit("practice", null);
    return summaryOf(a);
  },

  summary: (attemptId: number): Summary => summaryOf(attemptById(attemptId)),
  attempts: (itemId: number): Summary[] => attempts.filter((a) => a.itemId === itemId).reverse().map(summaryOf),
  inProgress: (): InProgress[] =>
    attempts
      .filter((a) => a.finishedAt === null)
      .sort((x, y) => y.updatedAt - x.updatedAt)
      .map((a) => {
        const item = items.find((i) => i.id === a.itemId);
        const s = summaryOf(a);
        return {
          itemId: a.itemId,
          attemptId: a.id,
          title: item?.title ?? "",
          source: item?.source ?? "",
          artworkUrl: item?.artworkUrl ?? null,
          position: a.position,
          done: s.done,
          sentences: s.sentences,
          transcriptDone: s.transcriptDone,
          updatedAt: a.updatedAt,
          missing: item?.state === "missing",
        };
      }),

  play(args: { id: number; path?: string; startMs: number; endMs: number | null; speed: number }) {
    sample.stop();
    let pos = args.startMs;
    const end = args.endMs ?? args.startMs + 5 * 60_000;
    emit("playback", { id: args.id, playing: true, positionMs: pos, error: null } satisfies PlaybackEvent);
    playTimer = window.setInterval(() => {
      pos += 100 * args.speed;
      const done = pos >= end;
      emit("playback", { id: args.id, playing: !done, positionMs: Math.min(pos, end), error: null } satisfies PlaybackEvent);
      if (done) sample.stop();
    }, 100);
  },

  stop() {
    if (playTimer !== null) window.clearInterval(playTimer);
    playTimer = null;
  },

  on(event: string, handler: (p: unknown) => void): () => void {
    if (!listeners.has(event)) listeners.set(event, new Set());
    listeners.get(event)!.add(handler);
    return () => listeners.get(event)?.delete(handler);
  },
};

// ---------- the screenshots on eksigo.com ----------

/** The app as someone a week in would have it: an episode transcribed and half dictated, ChatGPT connected,
 * Real Talk set up with conversations, the speech model in place. */
function seedDemo() {
  modelInstalled = true;
  translationInstalled = true;
  const first = items[0];
  const sentences = makeSentences(600_000, 600_000).slice(0, SAMPLE_TEXT.length);
  first.durationS = Math.ceil(sentences[sentences.length - 1].endMs / 1000) + 1;
  transcripts.set(first.id, { state: "done", sentences, doneMs: first.durationS * 1000 });
  first.transcriptState = "done";
  first.transcriptDoneMs = first.durationS * 1000;
  const ep = episodes.find((e) => e.id === first.episodeId);
  if (ep) ep.durationS = first.durationS;

  // The video, transcribed, left a few seconds into its second sentence, where Watch opens on it.
  const lines = makeSentences(600_000, 600_000, VIDEO_TEXT).slice(0, VIDEO_TEXT.length);
  transcripts.set(videoItem.id, { state: "done", sentences: lines, doneMs: videoItem.durationS! * 1000 });
  videoItem.transcriptState = "done";
  videoItem.transcriptDoneMs = videoItem.durationS! * 1000;
  videoItem.listenMs = lines[1].startMs + 2500;

  const session = sample.startDictation(first.id, false);
  const typed = [
    "Most people wait for motivation but it usual comes later",
    "You start a new habit full of energy and a week later the plan begin to fade",
    "So today we're going to talk about why small steps work better than big plans",
    "Researchers follow a group of people who want to exercise more",
  ];
  typed.forEach((text, i) => sample.answer(session.attempt.id, i, "typed", text, 2, 40));

  sampleAi = { using: "chatgpt", eksigo: null, chatgpt: { email: "alex@example.com", plan: "plus", limited: false, reconnect: false, model: "gpt-5-mini", chosen: false } };
  rtSetUp = true;
  rtModels = "ready";
}

if (demo) seedDemo();
