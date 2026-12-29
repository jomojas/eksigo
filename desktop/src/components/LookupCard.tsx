// The card for words selected in a review or on Listen (DESIGN.md, "Results"): one word's meaning from the
// dictionary, or for several words one translation of them from the translator on this computer; the words as
// said in the episode or read slowly; and Add to My words. With AI set up (design D19), Explain (E) says what they
// mean in this sentence, and questions about them follow; the AI is asked by itself only when neither the
// dictionary nor the translator found anything. The explanation is kept with the word when it's added.
// On Look up (pages/LookUp.tsx) the words were typed, with no sentence around them: the AI is asked at once.

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useNavigate } from "react-router";
import { aiProblem, backend, isTranslationModel, on, type AiProblem, type Entry, type Exchange, type Lookup } from "../lib/backend";
import { SETTINGS_AI, useAi } from "../lib/ai";
import { usePlayer } from "../lib/playback";
import { useActivity } from "../lib/transcripts";
import { askOnce, exampleOf, explained, explainedKey, keepAnswer, meantBy, withoutDash } from "../lib/lookups";
import { firstLine, speak, useMeaningLanguage } from "../lib/words";
import { AskInput } from "./AskInput";
import { ChatScroll } from "./ChatScroll";
import { AiProblemLine, AiSource, AnswerText, type AnswerPick } from "./Ask";
import { Icon } from "./Icon";
import { Kbd } from "./Shell";
import { t } from "../lib/i18n";
import { isVideoPath } from "../lib/video";

export type Selection = {
  itemId: number;
  idx: number;
  /** The selected written words of the sentence, from..=to. */
  from: number;
  to: number;
  text: string;
  typed: string;
  /** The whole sentence, for explaining the words in it. */
  sentence: string;
  rect: DOMRect;
  /** Picked in an AI answer about sentence `idx`: `sentence` is the answer's, and no audio has the words. */
  fromAi?: boolean;
  /** Typed on Look up (`sentence` is empty), or picked there in the line or its explanation: there's no episode. */
  lookedUp?: boolean;
};

/** The words the open card is about were picked once more, as the second click of a double-click does. */
export const samePick = (open: Selection | null, s: Selection) => !!open && open.idx === s.idx && open.from === s.from && open.to === s.to && open.sentence === s.sentence;

const WIDTH = 360;

/** The translation of a selection of several words. */
type Machine = { state: "loading" } | { state: "done"; text: string } | { state: "missing" } | { state: "failed" };

type AskingWords = { question: string; text: string; problem: AiProblem | null };

/** Ready to show: the first translation also loads the model, which takes a few seconds. */
let translatorWarm = false;

/** `docked`: in a side panel (Listen) rather than floating by the selection. `onSaved`: told the text saved.
 * `onInstead`: looks up the right spelling of words typed wrongly. `onBack`: this card is for words picked in
 * another card's explanation, and goes back to it (`backTo`). */
export function LookupCard({
  sel,
  path,
  onClose,
  docked = false,
  onSaved,
  onInstead,
  onBack,
  backTo,
  asleep = false,
}: {
  sel: Selection;
  path: string | null;
  onClose: () => void;
  docked?: boolean;
  onSaved?: (text: string) => void;
  onInstead?: (text: string) => void;
  onBack?: () => void;
  backTo?: string;
  /** The next words are being spoken on Look up: the keys are theirs. */
  asleep?: boolean;
}) {
  // Words picked in the explanation open in their own card in this one's place, with a way back.
  const [inner, setInner] = useState<Selection | null>(null);
  const pickInner = (p: AnswerPick) =>
    setInner({ itemId: sel.itemId, idx: sel.idx, from: 0, to: 0, text: p.text, typed: "", sentence: withoutDash(p.sentence), rect: p.rect, fromAi: true, lookedUp: sel.lookedUp });
  /** Typed on its own, with no sentence to read it in. */
  const alone = !!sel.lookedUp && !sel.sentence;
  const [lang] = useMeaningLanguage();
  const [result, setResult] = useState<Lookup | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [savedId, setSavedId] = useState<number | null>(null);
  const [note, setNote] = useState("");
  const [times, setTimes] = useState<[number, number][]>([]);
  const player = usePlayer(path);
  const card = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ top: sel.rect.bottom + 8, left: sel.rect.left });
  const [machine, setMachine] = useState<Machine | null>(null);
  const [translatorReady, setTranslatorReady] = useState(0);
  const { translation: translatorProgress } = useActivity();
  const { status: ai } = useAi();
  const navigate = useNavigate();
  // The conversation about these words: the explanation first (no question), then the learner's questions.
  const key = explainedKey(lang, sel.sentence, sel.text);
  const [talk, setTalk] = useState<Exchange[]>(() => {
    const known = explained.get(key);
    return known ? [{ question: "", answer: known }] : [];
  });
  const [asking, setAsking] = useState<AskingWords | null>(null);
  /** Questions sent from here, and how far the card was scrolled when another took its place. */
  const [questions, setQuestions] = useState(0);
  const place = useRef(0);
  const usingAi = !!ai?.using;
  /** A question is being spoken: the keys are the field's (Esc stops only that). */
  const speaking = useRef(false);
  const busy = !!asking && !asking.problem;
  /** On Look up, what was added from this card, as it is in My words. */
  const savedHere = useRef("");
  // Another selection starts its own conversation; answers still coming for the last one are dropped.
  const generation = useRef(0);
  const shownKey = useRef(key);
  if (shownKey.current !== key) {
    shownKey.current = key;
    generation.current++;
  }
  useEffect(() => {
    const known = explained.get(key);
    setTalk(known ? [{ question: "", answer: known }] : []);
    setAsking(null);
  }, [key]);

  /** Added before the answer came: the word gets the explanation now, unless it was removed meanwhile. */
  const fillIn = (text: string, answer: string) =>
    backend.wordSaved(text).then((id) => {
      if (id) backend.addLookedUp({ text, headword: "", ipa: "", meaning: "", note: "", explanation: answer, sentence: sel.sentence || exampleOf(answer, text) });
    });

  const ask = (q: string | null, again = false) => {
    if (!usingAi || (busy && !again) || (q === null && talk.length > 0)) return;
    const mine = generation.current;
    const mineToo = () => mine === generation.current;
    setAsking({ question: q ?? "", text: "", problem: null });
    if (q) setQuestions((n) => n + 1);
    const onText = (t: string) => mineToo() && setAsking((a) => (a ? { ...a, text: a.text + t } : a));
    const start = (onText: (t: string) => void) => (alone ? backend.aiLookUp(lang, sel.text, talk, q, onText) : backend.aiExplain(lang, sel.text, sel.sentence, talk, q, onText));
    (q === null ? askOnce(`${ai?.using}|${key}`, onText, start) : start(onText)).then(
      (answer) => {
        if (talk.length === 0) {
          explained.set(key, answer);
          if (alone) keepAnswer(sel.text, lang, answer);
          if (savedHere.current) fillIn(savedHere.current, answer);
        }
        if (!mineToo()) return;
        setTalk((t) => [...t, { question: q ?? "", answer }]);
        setAsking(null);
      },
      (e) => mineToo() && setAsking((a) => (a ? { ...a, problem: aiProblem(e) } : a)),
    );
  };

  useEffect(() => {
    let live = true;
    setResult(null);
    setError(null);
    backend.lookup(lang, sel.text).then(
      (r) => live && setResult(r),
      (e) => live && setError(String(e)),
    );
    backend.wordSaved(sel.text).then((id) => live && setSavedId(id));
    if (!sel.fromAi) backend.wordTimes(sel.itemId, sel.idx).then((t) => live && setTimes(t), () => {});
    return () => {
      live = false;
    };
  }, [lang, sel.text, sel.itemId, sel.idx, sel.fromAi]);

  // Several words get one translation, read in their sentence; the learner doesn't need to know where it came
  // from. If the translator isn't here yet it starts downloading (normally it came when the app first opened),
  // and the translation follows once it has. Meanings in English have nothing to translate into, so they,
  // and a translation that fails, show the dictionary instead: the phrase, or each word.
  const several = !!result && result.words.length > 0;
  // On its own, a phrase the dictionary has is better explained there.
  const wantsMachine = several && lang !== "en" && !(alone && result.whole);
  useEffect(() => on("model-download", (p) => isTranslationModel(p.id) && p.state === "done" && setTranslatorReady((n) => n + 1)), []);
  useEffect(() => {
    if (!wantsMachine) return setMachine(null);
    let live = true;
    setMachine({ state: "loading" });
    backend.translate(lang, sel.itemId, sel.idx, sel.text, sel.fromAi ? sel.sentence || sel.text : undefined).then(
      (t) => {
        if (!live) return;
        if (t.missing) {
          setMachine({ state: "missing" });
          backend.downloadTranslation().catch(() => {});
        } else if (t.text) {
          translatorWarm = true;
          setMachine({ state: "done", text: t.text });
        } else setMachine({ state: "failed" }); // it has nothing for these words
      },
      () => live && setMachine({ state: "failed" }),
    );
    return () => {
      live = false;
    };
  }, [wantsMachine, lang, sel.text, sel.itemId, sel.idx, sel.fromAi, sel.sentence, translatorReady]);

  // Below the selection, or above it when there's no room; always inside the window.
  useLayoutEffect(() => {
    if (docked) return;
    const h = card.current?.offsetHeight ?? 300;
    const below = sel.rect.bottom + 8;
    const top = below + h > window.innerHeight - 12 ? Math.max(12, sel.rect.top - h - 8) : below;
    const left = Math.min(Math.max(12, sel.rect.left), window.innerWidth - WIDTH - 12);
    setPos({ top, left });
  }, [sel.rect, result, error, docked, machine, talk.length, !!asking]);
  // It moves up when an answer or a question makes it higher than the room below.
  useEffect(() => {
    const el = card.current;
    if (docked || !el) return;
    const grown = new ResizeObserver(() =>
      setPos((p) => {
        const top = Math.max(12, Math.min(p.top, window.innerHeight - 12 - el.offsetHeight));
        return top === p.top ? p : { ...p, top };
      }),
    );
    grown.observe(el);
    return () => grown.disconnect();
    // Another card takes this one's place while `inner` is open, and it comes back as a new element.
  }, [docked, !!inner]);

  /** The translation will be the word's meaning. */
  const canSave = !!result && machine?.state !== "loading";
  const save = async () => {
    if (!result || !canSave || savedId) return;
    const entry = result.entry;
    const translated = machine?.state === "done" ? machine.text : null;
    const words = result.words.map((w) => `${w.text}${w.entry && w.entry.headword !== w.text ? ` (${w.entry.headword})` : ""}: ${w.entry ? firstLine(w.entry.meaning) : "—"}`);
    const fromDictionary = !translated && !!entry && result.whole;
    const meaning =
      translated ??
      // On Look up the AI has explained it, or it will be the learner's own note.
      (sel.lookedUp && nothingFound ? "" : null) ??
      (fromDictionary ? entry.meaning : machine && machine.state !== "failed" ? "" : [entry ? `${entry.headword}: ${firstLine(entry.meaning)}` : null, ...words].filter(Boolean).join("\n"));
    try {
      if (sel.lookedUp) {
        const w = await backend.addLookedUp({
          // A whole line stays as it was typed, and so does a short one like "Let's eat, Grandma!".
          text: result.words.length > 5 || /[,;:.!?…—]\s/.test(sel.text) ? sel.text : result.query || sel.text,
          headword: fromDictionary ? entry.headword : "",
          ipa: fromDictionary ? entry.ipa : "",
          meaning,
          note,
          explanation: talk[0]?.answer ?? "",
          sentence: sel.sentence || exampleOf(talk[0]?.answer ?? "", result.query),
        });
        savedHere.current = w.text;
        const late = explained.get(key);
        if (late && talk.length === 0) fillIn(w.text, late);
        setSavedId(w.id);
        onSaved?.(w.text);
        return;
      }
      const w = await backend.addWord({
        text: result.query || sel.text,
        headword: fromDictionary ? entry.headword : "",
        ipa: fromDictionary ? entry.ipa : "",
        meaning,
        note,
        explanation: talk[0]?.answer ?? "",
        itemId: sel.itemId,
        idx: sel.idx,
        from: sel.from,
        to: sel.to,
        typed: sel.typed,
        aiSentence: sel.fromAi ? sel.sentence : "",
      });
      setSavedId(w.id);
      onSaved?.(w.text);
    } catch (e) {
      setError(String(e));
    }
  };

  const asSaid = () => {
    const a = times[sel.from];
    const b = times[Math.min(sel.to, times.length - 1)];
    // A little air at both ends: word timings are a guess to within a tenth of a second or so.
    if (a && b) player.play(Math.max(0, a[0] - 100), b[1] + 120, 1);
  };

  // A adds, E explains, Esc closes; typing in the note is left alone.
  const keys = useRef<(e: KeyboardEvent) => void>(() => {});
  keys.current = (e) => {
    if (inner || asleep || speaking.current) return;
    // Esc closes the list of a Chinese, Japanese or Korean keyboard, not the card. WebKit says so only with 229.
    if (e.isComposing || e.keyCode === 229) return;
    const typing = (e.target as HTMLElement | null)?.closest?.("input, textarea");
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      (onBack ?? onClose)();
    } else if (!typing && !e.metaKey && !e.ctrlKey && !e.altKey && e.key.toLowerCase() === "a") {
      e.preventDefault();
      save();
    } else if (!typing && !e.metaKey && !e.ctrlKey && !e.altKey && e.key.toLowerCase() === "e" && result) {
      e.preventDefault();
      ask(null);
    }
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => keys.current(e);
    // Floating by the selection, a click elsewhere closes it; in the side panel (Listen) it stays until
    // another selection replaces it, or Esc.
    const onDown = (e: MouseEvent) => {
      // The second press of a double-click on a word: the first click just opened this card.
      if (e.detail > 1) return;
      if (!docked && card.current && !card.current.contains(e.target as Node)) onClose();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("mousedown", onDown, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("mousedown", onDown, true);
    };
  }, [onClose, docked]);

  const entry = result?.entry ?? null;
  const single = result ? result.words.length === 0 : !sel.text.trim().includes(" ");
  // The dictionary is shown for one word, and for several only when there's no translation to show.
  const dictionary = !!result && (single || !wantsMachine || machine?.state === "failed");
  const translated = machine?.state === "done";
  const title = dictionary && result?.whole && entry ? entry.headword : sel.text.replace(/^[^\p{L}\p{N}']+|[^\p{L}\p{N}']+$/gu, "");
  // Neither the dictionary nor the translator has anything: the AI is asked by itself.
  const nothingFound = !!result && !result.entry && result.words.every((w) => !w.entry) && (!wantsMachine || machine?.state === "failed");
  // On Look up it is asked at once: typing the words was asking.
  const askNow = nothingFound || alone;
  const askedFor = useRef("");
  useEffect(() => {
    if (!askNow || !usingAi || talk.length > 0 || asking || askedFor.current === key) return;
    askedFor.current = key;
    ask(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [askNow, usingAi, key]);
  const explaining = talk.length > 0 || !!asking;
  const meant = alone && onInstead ? meantBy(talk[0]?.answer ?? "") : null;
  /** A whole line: the AI explains it, a list of its words doesn't help. */
  const line = alone && usingAi && !!result && result.words.length > 5;
  // Nothing found and the AI explains it instead: no need for the learner's own note.
  const aiExplains = nothingFound && usingAi && explaining && !asking?.problem;

  if (inner)
    return (
      <LookupCard
        key={`${inner.sentence}|${inner.text}`}
        sel={inner}
        path={null}
        docked={docked}
        onClose={onClose}
        onSaved={onSaved}
        onBack={() => {
          setInner(null);
          window.getSelection()?.removeAllRanges();
        }}
        backTo={title}
      />
    );

  return (
    <div ref={card} className={docked ? "lookup lookup-docked" : "lookup"} role="dialog" aria-label={title} style={docked ? undefined : { top: pos.top, left: pos.left, width: WIDTH }}>
      <ChatScroll className="lookup-body" asked={questions} place={place}>
        <div>
          {onBack && (
            <button type="button" className="btn btn-sm btn-ghost" style={{ marginLeft: -8, marginBottom: 6 }} onClick={onBack}>
              <Icon name="chevron-left" size={12} />
              {backTo}
            </button>
          )}
          <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
            <div className="h2" style={{ fontSize: 18, minWidth: 0, overflowWrap: "anywhere" }}>
              {alone && title.includes(" ") ? <AnswerText text={dictionary && result?.whole ? title : sel.text} onPick={pickInner} style={{ font: "inherit", color: "inherit" }} /> : title}
            </div>
            <CopyButton text={title} />
          </div>
          {dictionary && result?.whole && entry && entry.headword !== result.query && <div className="lookup-sub">{t("from “{word}”", { word: result.query })}</div>}
          {dictionary && result?.whole && entry?.ipa && <div className="lookup-sub mono">{entry.ipa}</div>}
          {dictionary && result && !result.whole && !single && !line && <div className="lookup-sub">{t("Not in the dictionary as a phrase · each word")}</div>}
        </div>
        <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
          {!sel.fromAi && (
            <button type="button" className="btn btn-sm" onClick={asSaid} disabled={!path || times.length === 0}>
              <Icon name="play" size={11} />
              {t(isVideoPath(path) ? "As said in the video" : "As said in the episode")}
            </button>
          )}
          <button type="button" className="btn btn-sm btn-ghost" onClick={() => speak(sel.text)} title={t("Read by your computer's voice")}>
            <Icon name="speaker" size={14} />
            {t("Slow voice")}
          </button>
        </div>

        {error && (
          <div className="notice notice-error" role="alert" style={{ fontSize: 13 }}>
            {error}
          </div>
        )}
        {!result && !error && <div className="lookup-sub">Looking it up… (the dictionary downloads once, about 5 MB)</div>}

        {machine && !dictionary && (
          <div aria-live="polite">
            {machine.state === "done" ? (
              <div className="lookup-translation">{machine.text}</div>
            ) : machine.state === "loading" ? (
              <div className="lookup-sub">{t(translatorWarm ? "Translating…" : "Translating… the first one takes a few seconds")}</div>
            ) : (
              <div className="lookup-sub">
                {translatorProgress
                  ? t("The translator is downloading · {pct}%. The translation shows here when it's ready.", { pct: Math.round((translatorProgress.received / translatorProgress.total) * 100) })
                  : t("The translator is downloading. The translation shows here when it's ready.")}
              </div>
            )}
          </div>
        )}
        {dictionary && result.whole && entry && <Meaning entry={entry} />}
        {dictionary && !result.whole && entry && (
          <div className="lookup-found">
            <div className="lookup-sub">{t("Phrase inside")}</div>
            <b>{entry.headword}</b>
            <span>{firstLine(entry.meaning)}</span>
          </div>
        )}
        {dictionary && single && !entry && (
          <div className="lookup-sub">{t(aiExplains ? "Not in the dictionary · explained by AI" : "Not in the dictionary. Add it with your own note.")}</div>
        )}
        {dictionary && result.words.length > 0 && !line && !(alone && result.whole) && (
          <div>
            {result.words.map((w, i) => (
              <div key={i} className="wordline">
                <b>{w.text}</b>
                <span>
                  {w.entry ? (
                    <>
                      <span className="mono lookup-ipa">
                        {w.entry.headword !== w.text && `→ ${w.entry.headword} `}
                        {w.entry.ipa}
                      </span>{" "}
                      {firstLine(w.entry.meaning)}
                    </>
                  ) : (
                    <span style={{ color: "var(--ink-tertiary)" }}>{t("not found")}</span>
                  )}
                </span>
              </div>
            ))}
          </div>
        )}

        {dictionary && result?.source && <div className="lookup-credit">{t("Meanings: {source}", { source: result.source })}</div>}

        {result && !translated && (!dictionary || !result.whole || !entry) && !savedId && !aiExplains && !line && (
          <label className="lookup-note">
            {t("Your note")}
            <span className="input">
              <input type="text" value={note} onChange={(e) => setNote(e.target.value)} placeholder={t("Your own meaning, in any language")} />
            </span>
          </label>
        )}

        {(result || alone) && usingAi && explaining && (
          <div style={{ display: "flex", flexDirection: "column", gap: 8, paddingTop: 12, borderTop: "1px solid var(--hairline)" }} aria-live="polite">
            <div style={{ display: "flex", alignItems: "center" }}>
              <span className="eyebrow">{t(alone ? "Meaning and use" : "In this sentence")}</span>
              <span style={{ flexGrow: 1 }} />
              <AiSource ai={ai} />
            </div>
            {talk.map((t, i) => (
              <div key={i} style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                {t.question && <div className="ask-me">{t.question}</div>}
                <AnswerText text={t.answer} onPick={pickInner} />
              </div>
            ))}
            {asking && (
              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                {asking.question && <div className="ask-me">{asking.question}</div>}
                {asking.problem ? (
                  <AiProblemLine problem={asking.problem} onRetry={() => ask(asking.question || null, true)} onLeave={onClose} />
                ) : asking.text ? (
                  <div className="ai-text">
                    {asking.text}
                    <span className="caret" aria-hidden="true" />
                  </div>
                ) : (
                  <div className="lookup-sub">{t("Explaining…")}</div>
                )}
              </div>
            )}
          </div>
        )}
      </ChatScroll>

      <div className="lookup-foot">
        {(result || alone) && usingAi && talk.length > 0 && (
          <AskInput
            key={key}
            about={`${sel.text}. ${sel.sentence}`.trim()}
            placeholder={t("Ask about these words…")}
            label={t("Ask about these words")}
            busy={busy}
            onSend={ask}
            onVoice={(inUse) => (speaking.current = inUse)}
            small
          />
        )}
        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
          {meant && (
            <button type="button" className="btn btn-sm btn-primary" onClick={() => onInstead?.(meant)}>
              {t("Look up “{word}”", { word: meant })}
            </button>
          )}
          {savedId ? (
            <span className="flag-label" style={{ color: "var(--semantic-success)" }}>
              <Icon name="check" size={14} />
              {t("In My words")}
            </span>
          ) : (
            <button type="button" className={meant ? "btn btn-sm btn-ghost" : "btn btn-sm btn-primary"} onClick={save} disabled={!canSave}>
              <Icon name="plus" size={13} />
              {t("Add to My words")} <Kbd keys="A" />
            </button>
          )}
          {result && usingAi && !explaining && !alone && (
            <button type="button" className="btn btn-sm btn-ghost" style={{ color: "var(--ink)" }} onClick={() => ask(null)}>
              {t("Explain in this sentence")} <Kbd keys="E" />
            </button>
          )}
          {result && ai && !usingAi && (
            <button
              type="button"
              className="btn btn-sm btn-ghost"
              title={t(alone ? "When to use it, with examples, needs AI" : "Explaining words in their sentence needs AI")}
              onClick={() => {
                onClose();
                navigate(SETTINGS_AI);
              }}
            >
              {t("Set up AI to explain")}
            </button>
          )}
          {!savedId && talk.length > 0 && <span className="lookup-sub">{t("The explanation is saved with it.")}</span>}
        </div>
      </div>
    </div>
  );
}

/** Copies the word or phrase, to paste into a note, a search or another dictionary; says so for a moment. */
function CopyButton({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const id = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(id);
  }, [copied]);
  useEffect(() => setCopied(false), [text]);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      // Some webviews refuse the Clipboard API; the older way still works from a click.
      const area = document.createElement("textarea");
      area.value = text;
      area.style.position = "fixed";
      area.style.opacity = "0";
      document.body.appendChild(area);
      area.select();
      document.execCommand("copy");
      area.remove();
    }
    setCopied(true);
  };
  return (
    <button
      type="button"
      className="btn btn-sm btn-ghost"
      style={{ flexShrink: 0, color: copied ? "var(--semantic-success)" : undefined }}
      onClick={copy}
      title={t("Copy the word or phrase")}
      aria-label={t("Copy the word or phrase")}
    >
      <Icon name={copied ? "check" : "copy"} size={13} />
      <span aria-live="polite">{copied ? t("Copied") : t("Copy")}</span>
    </button>
  );
}

function Meaning({ entry }: { entry: Entry }) {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
      <div style={{ fontSize: 14, lineHeight: 1.55, color: "var(--ink)", whiteSpace: "pre-line" }}>{entry.meaning}</div>
      {entry.definition && <div style={{ fontSize: 13, lineHeight: 1.5, color: "var(--ink-subtle)", whiteSpace: "pre-line" }}>{entry.definition}</div>}
    </div>
  );
}
