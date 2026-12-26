// Asking the AI about one sentence (design D17): *Why did I miss this?*, answered by reason, and the learner's own
// questions, answered as they're written. The conversation is kept with the sentence: per attempt on Results, per
// episode on Listen. Also the pieces other AI places share: the reason tags and the line for a problem.

import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { useNavigate } from "react-router";
import { chatGptCanFillIn, chooseAi, canUpgrade, limitOver, problemText, saveWordFrom, SETTINGS_AI, SETTINGS_PLANS, useAi } from "../lib/ai";
import { aiProblem, backend, type AiMessage, type AiProblem, type AiStatus, type Reason, type WhyItem } from "../lib/backend";
import { useMeaningLanguage } from "../lib/words";
import { Icon, type IconName } from "./Icon";
import { LookupCard, type Selection } from "./LookupCard";
import { Kbd } from "./Shell";
import { t } from "../lib/i18n";

export const REASONS: Record<Reason, { label: string; many: string; icon: IconName | null }> = {
  newWord: { label: "New word", many: "New words", icon: "book" },
  soundsDifferent: { label: "Sounds different", many: "Sounds different", icon: "speaker" },
  didntCatch: { label: "Didn’t catch it", many: "Didn’t catch it", icon: "ear" },
  spelling: { label: "Spelling", many: "Spelling", icon: "pencil" },
  guessed: { label: "Guessed", many: "Guessed", icon: "guess" },
};

export function ReasonTag({ reason, many = false }: { reason: Reason; many?: boolean }) {
  const r = REASONS[reason] ?? REASONS.didntCatch;
  return (
    <span className="tag">
      {r.icon && <Icon name={r.icon} size={11} stroke={1.8} />}
      {t(many ? r.many : r.label)}
    </span>
  );
}

export const sourceName = (ai: AiStatus | undefined) => (ai?.using === "eksigo" ? "Eksigo AI" : ai?.using === "chatgpt" ? t("ChatGPT plan") : "");

export function AiSource({ ai, children }: { ai: AiStatus | undefined; children?: ReactNode }) {
  return (
    <span className="ai-source">
      <span className="dot dot-ok" aria-hidden="true" />
      {sourceName(ai)}
      {children}
    </span>
  );
}

/** What went wrong, and the one thing to do about it. */
export function AiProblemLine({ problem, onRetry, onLeave }: { problem: AiProblem; onRetry?: () => void; onLeave?: () => void }) {
  const { status } = useAi();
  return (
    <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }} role="alert">
      <span className="lookup-sub" style={{ flexGrow: 1, minWidth: 180 }}>
        {limitOver(problem, status) ? t("ChatGPT can be used again.") : problemText(problem)}
      </span>
      <AiWayOut problem={problem} onRetry={onRetry} onLeave={onLeave} />
    </div>
  );
}

/** The button for a problem: use ChatGPT instead, raise its limit, try again, or go to the settings. */
export function AiWayOut({ problem, onRetry, onLeave }: { problem: AiProblem; onRetry?: () => void; onLeave?: () => void }) {
  const { status } = useAi();
  const navigate = useNavigate();
  const { kind } = problem;
  if ((kind === "monthUsedUp" || kind === "trialUsedUp" || kind === "paused") && chatGptCanFillIn(status)) return <UseChatGpt onDone={onRetry} />;
  if (kind === "trialUsedUp" && canUpgrade(status))
    return (
      <button
        type="button"
        className="btn btn-sm btn-primary"
        onClick={() => {
          onLeave?.();
          navigate(SETTINGS_PLANS);
        }}
      >
        {t("See plans")}
      </button>
    );
  const over = limitOver(problem, status);
  if (kind === "limit" && !over)
    return (
      <button type="button" className="btn btn-sm" onClick={() => backend.manageUsage()}>
        {t("Manage usage")}
        <Icon name="external" size={12} />
      </button>
    );
  if (kind === "failed" || kind === "paused" || over)
    return onRetry ? (
      <button type="button" className="btn btn-sm btn-ghost" onClick={onRetry}>
        {t("Try again")}
      </button>
    ) : null;
  const account = kind === "signIn";
  return (
    <button
      type="button"
      className="btn btn-sm"
      onClick={() => {
        onLeave?.();
        navigate(account ? "/settings?s=account" : SETTINGS_AI);
      }}
    >
      {t(account ? "Account and sync" : "Settings › AI")}
    </button>
  );
}

/** ChatGPT answers until Eksigo AI starts again; then (`onDone`) what was asked is asked again. */
export function UseChatGpt({ onDone }: { onDone?: () => void }) {
  return (
    <button type="button" className="btn btn-sm btn-primary" onClick={() => chooseAi("chatgpt").then(onDone, () => {})}>
      {t("Use ChatGPT instead")}
    </button>
  );
}

/** English words picked in an AI answer (a click, or a drag), and the sentence of the answer they're in. */
export type AnswerPick = { text: string; sentence: string; rect: DOMRect };

const WORD_CHAR = /[\p{L}\p{N}'’-]/u;
/** English only: answers often mix in the learner's own language, which stays plain text to copy. */
const ENGLISH = /^[A-Za-z][A-Za-z'’-]*(?: [A-Za-z][A-Za-z'’-]*){0,7}$/;
const SENTENCE_END = /[.!?。！？\n]/;

/** The whole English words a selection inside `root` touches, or null for anything else (Chinese, a paragraph). */
export function pickInAnswer(root: HTMLElement): AnswerPick | null {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || sel.isCollapsed) return null;
  const range = sel.getRangeAt(0);
  if (!root.contains(range.commonAncestorContainer)) return null;
  const full = root.textContent ?? "";
  const before = document.createRange();
  before.selectNodeContents(root);
  before.setEnd(range.startContainer, range.startOffset);
  let a = before.toString().length;
  let b = Math.min(full.length, a + range.toString().length);
  // Out to whole words, then in past spaces and punctuation at the ends.
  while (a > 0 && WORD_CHAR.test(full[a - 1])) a--;
  while (b < full.length && WORD_CHAR.test(full[b])) b++;
  while (a < b && !/[A-Za-z]/.test(full[a])) a++;
  while (b > a && !/[A-Za-z]/.test(full[b - 1])) b--;
  const text = full.slice(a, b).replace(/\s+/g, " ");
  if (!ENGLISH.test(text)) return null;
  let s = a;
  while (s > 0 && !SENTENCE_END.test(full[s - 1])) s--;
  let e = b;
  while (e < full.length && !SENTENCE_END.test(full[e])) e++;
  if (e < full.length && full[e] !== "\n") e++;
  const sentence = full.slice(s, e).replace(/\s+/g, " ").trim().slice(0, 400);
  return { text, sentence, rect: range.getBoundingClientRect() };
}

/** The English word at a point inside `root`, for a click. */
function wordAtPoint(root: HTMLElement, x: number, y: number): Range | null {
  const at = document.caretRangeFromPoint(x, y);
  const node = at?.startContainer;
  if (!at || !(node instanceof Text) || !root.contains(node)) return null;
  const full = node.data;
  let a = at.startOffset;
  let b = a;
  while (a > 0 && WORD_CHAR.test(full[a - 1])) a--;
  while (b < full.length && WORD_CHAR.test(full[b])) b++;
  // A word in quotes, without them.
  while (a < b && /['’-]/.test(full[a])) a++;
  while (b > a && /['’-]/.test(full[b - 1])) b--;
  if (!ENGLISH.test(full.slice(a, b))) return null;
  const word = document.createRange();
  word.setStart(node, a);
  word.setEnd(node, b);
  // In the empty space beside a line, the nearest word is found: that's not a click on it.
  if (![...word.getClientRects()].some((r) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)) return null;
  return word;
}

/** A click waits this long for a second one: a card opened by the first would take the place of what's clicked. */
const DOUBLE_CLICK_MS = 250;
let clicking = 0;
window.addEventListener("mousedown", () => window.clearTimeout(clicking), true);

/** An AI answer whose English words look up like a sentence's: a click, or a drag across a phrase. */
export function AnswerText({ text, onPick, style }: { text: string; onPick: (p: AnswerPick) => void; style?: CSSProperties }) {
  return (
    <div
      className="ai-text selectable"
      style={{ cursor: "text", ...style }}
      onMouseUp={(e) => {
        const { currentTarget: root, clientX: x, clientY: y } = e;
        const plain = e.button === 0 && !e.ctrlKey;
        const pick = () => {
          const p = pickInAnswer(root);
          if (p) onPick(p);
        };
        window.setTimeout(() => {
          const sel = window.getSelection();
          if (!sel?.isCollapsed) return pick();
          // Found now, not after the wait: scrolling meanwhile puts another word under the same point.
          const word = plain ? wordAtPoint(root, x, y) : null;
          if (!word) return;
          clicking = window.setTimeout(() => {
            sel.removeAllRanges();
            sel.addRange(word);
            pick();
          }, DOUBLE_CLICK_MS);
        }, 0);
      }}
    >
      {text}
    </div>
  );
}

const PICK_HINT = "eksigo.answerPickHint";
const hintSeen = () => {
  try {
    return localStorage.getItem(PICK_HINT) === "1";
  } catch {
    return false;
  }
};

export const WHY = "Why did I miss this?";
const MEANING = "What does it mean?";
const GRAMMAR = "Explain the grammar";

type Pending = { question: string; why: boolean; text: string; problem: AiProblem | null };

/** The conversation about one sentence, under its row (Results) or in the side panel (Listen). */
export function AskPanel({
  itemId,
  attemptId,
  idx,
  sentence,
  typed,
  mistakes,
  onPlaySlowly,
  onClose,
  docked = false,
}: {
  itemId: number;
  attemptId: number | null;
  idx: number;
  /** The sentence as written, and what was typed: for adding a new word to My words. */
  sentence: string;
  typed: string;
  /** There are mistakes to explain: offers *Why did I miss this?*. */
  mistakes: boolean;
  onPlaySlowly: (() => void) | null;
  onClose: () => void;
  docked?: boolean;
}) {
  const { status: ai } = useAi();
  const [lang] = useMeaningLanguage();
  const navigate = useNavigate();
  const [messages, setMessages] = useState<AiMessage[] | null>(null);
  const [pending, setPending] = useState<Pending | null>(null);
  const [input, setInput] = useState("");
  const field = useRef<HTMLInputElement>(null);
  const thread = useRef<HTMLDivElement>(null);
  // Words looked up in an answer: the card floats over the conversation, which stays as it was.
  const [pick, setPick] = useState<Selection | null>(null);
  const [hint, setHint] = useState(() => !hintSeen());
  const onPick = (p: AnswerPick) => {
    setPick({ itemId, idx, from: 0, to: 0, text: p.text, typed: "", sentence: p.sentence, rect: p.rect, fromAi: true });
    if (hint) {
      setHint(false);
      try {
        localStorage.setItem(PICK_HINT, "1");
      } catch {
        /* only a hint */
      }
    }
  };
  const closePick = () => {
    setPick(null);
    window.getSelection()?.removeAllRanges();
  };

  useEffect(() => {
    let live = true;
    backend.aiThread(itemId, attemptId, idx).then(
      (m) => live && setMessages(m),
      () => live && setMessages([]),
    );
    return () => {
      live = false;
    };
  }, [itemId, attemptId, idx]);

  useEffect(() => {
    field.current?.focus();
  }, []);

  // The newest at the bottom stays in view while it's written.
  useEffect(() => {
    const t = thread.current;
    if (t) t.scrollTop = t.scrollHeight;
  }, [messages, pending?.text, pending?.problem]);

  const send = (question: string, why: boolean) => {
    const q = question.trim();
    if ((!q && !why) || (pending && !pending.problem)) return;
    setInput("");
    setPending({ question: why ? WHY : q, why, text: "", problem: null });
    backend
      .aiAsk(lang, itemId, attemptId, idx, q, why, (t) => setPending((p) => (p ? { ...p, text: p.text + t } : p)))
      .then(
        (m) => {
          setMessages((ms) => [...(ms ?? []), m]);
          setPending(null);
        },
        (e) => setPending((p) => (p ? { ...p, problem: aiProblem(e) } : p)),
      );
  };

  const label = t("Ask about sentence {n}", { n: idx + 1 });
  if (ai && !ai.using)
    return (
      <div className={docked ? "ask ask-docked ask-off" : "ask ask-off"} role="region" aria-label={t("AI not set up")}>
        <div style={{ flexGrow: 1 }}>
          <div className="account-row-t">{t("Ask the AI about this sentence")}</div>
          <div className="account-row-h">{t("Why you missed it, what it means, the grammar, or your own question. Set it up once, in Settings › AI.")}</div>
        </div>
        <button type="button" className="btn btn-sm" onClick={() => navigate(SETTINGS_AI)}>
          {t("Set up AI")}
        </button>
      </div>
    );

  const asked = new Set((messages ?? []).map((m) => m.question));
  const chips = [mistakes && WHY, MEANING, GRAMMAR].filter((c): c is string => !!c && !asked.has(c));
  const empty = messages !== null && messages.length === 0 && !pending;
  const busy = !!pending && !pending.problem;

  return (
    <div className={docked ? "ask ask-docked" : "ask"} role="region" aria-label={label}>
      <div className="ask-head">
        <span className="h2" style={{ fontSize: 13 }}>
          {docked ? label : t("Ask about this sentence")}
        </span>
        {!docked && <AiSource ai={ai} />}
        <span style={{ flexGrow: 1 }} />
        {!docked && <span className="ai-source">{t(attemptId !== null ? "The sentence, what you typed, and the sentences around it are sent" : "The sentence and the sentences around it are sent")}</span>}
        <button type="button" className="btn btn-ghost ask-close" aria-label={t("Close")} onClick={onClose}>
          <Icon name="x" size={13} />
        </button>
      </div>
      <div className="ask-thread" ref={thread} aria-live="polite">
        {empty && (
          <div className="lookup-sub" style={{ fontSize: 13 }}>
            {t(mistakes ? "Ask anything about sentence {n}: why you missed it, what it means, the grammar. In any language." : "Ask anything about sentence {n}: what it means, the grammar. In any language.", { n: idx + 1 })}
          </div>
        )}
        {messages?.map((m) => (
          <Exchange key={m.id} question={m.question}>
            {m.why ? (
              m.why.items.map((w, k) => (
                <ReasonCard key={k} item={w} onPlaySlowly={onPlaySlowly} onPick={onPick} save={(explanation) => saveWordFrom(lang, { itemId, idx, sentence, typed, text: w.original, meaning: w.meaning, explanation })} />
              ))
            ) : (
              <AnswerText text={m.answer} onPick={onPick} />
            )}
          </Exchange>
        ))}
        {hint && !pending && (messages?.length ?? 0) > 0 && (
          <div className="lookup-sub" style={{ fontSize: 12 }}>
            {t("Click an English word in an answer, or drag across a phrase, to see its meaning and save it to My words.")}
          </div>
        )}
        {pending && (
          <Exchange question={pending.question}>
            {pending.problem ? (
              <AiProblemLine problem={pending.problem} onRetry={() => send(pending.why ? "" : pending.question, pending.why)} />
            ) : pending.why ? (
              <div role="status" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                <span className="lookup-sub">{t("Working out why…")}</span>
                <div className="skel" style={{ width: "86%" }} />
                <div className="skel" style={{ width: "64%" }} />
              </div>
            ) : (
              <div className="ai-text">
                {pending.text}
                <span className="caret" aria-hidden="true" />
              </div>
            )}
          </Exchange>
        )}
      </div>
      <div className="ask-composer">
        {chips.length > 0 && (
          <div className="ask-chips">
            {chips.map((c) => (
              <button key={c} type="button" className="ask-chip" disabled={busy} onClick={() => send(c === WHY ? "" : c, c === WHY)}>
                {t(c)}
              </button>
            ))}
          </div>
        )}
        <form
          className="ask-field"
          onSubmit={(e) => {
            e.preventDefault();
            send(input, false);
          }}
        >
          <input
            ref={field}
            type="text"
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                e.stopPropagation();
                onClose();
              }
            }}
            placeholder={t(messages?.length ? "Ask a follow-up…" : "Ask about this sentence…")}
            aria-label={label}
          />
          {!docked && <Kbd keys="Enter" />}
          <button type="submit" className="btn btn-sm btn-primary" style={{ height: 26, padding: "0 8px" }} aria-label={t("Send")} disabled={!input.trim() || busy}>
            <Icon name="send" size={12} stroke={2} />
          </button>
        </form>
      </div>
      {pick && createPortal(<LookupCard key={`${pick.sentence}|${pick.text}`} sel={pick} path={null} onClose={closePick} />, document.body)}
    </div>
  );
}

function Exchange({ question, children }: { question: string; children: ReactNode }) {
  return (
    <>
      <div className="ask-me">{t(question)}</div>
      <div className="ask-ai">{children}</div>
    </>
  );
}

/** One reason a mistake happened, with what helps: a new word goes to My words, a sound is played slowly. */
function ReasonCard({
  item: w,
  onPlaySlowly,
  onPick,
  save,
}: {
  item: WhyItem;
  onPlaySlowly: (() => void) | null;
  onPick: (p: AnswerPick) => void;
  save: (explanation: string) => Promise<unknown>;
}) {
  const [saved, setSaved] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (w.reason !== "newWord") return;
    let live = true;
    backend.wordSaved(w.original).then((id) => live && setSaved(id !== null));
    return () => {
      live = false;
    };
  }, [w.reason, w.original]);
  return (
    <div className="reason">
      <ReasonTag reason={w.reason} />
      <div>
        <span className="w w-missing">{w.original}</span>
        {w.typed && (
          <>
            {" "}
            <span className="muted">→</span> <span className="w w-wrong">{w.typed}</span>
          </>
        )}
        {(w.said || w.meaning) && <div className="why-said">{[w.said, w.meaning].filter(Boolean).join(" · ")}</div>}
        <AnswerText text={w.why} onPick={onPick} style={{ marginTop: 6 }} />
        {error && (
          <div className="lookup-sub" role="alert" style={{ color: "var(--semantic-error)" }}>
            {error}
          </div>
        )}
      </div>
      {w.reason === "newWord" ? (
        saved ? (
          <span className="flag-label" style={{ color: "var(--semantic-success)", whiteSpace: "nowrap" }}>
            <Icon name="check" size={14} />
            {t("In My words")}
          </span>
        ) : (
          <button
            type="button"
            className="btn btn-sm btn-primary"
            disabled={saved === null}
            onClick={() =>
              save(w.why).then(
                () => setSaved(true),
                (e) => setError(String(e)),
              )
            }
          >
            <Icon name="plus" size={12} />
            {t("Add to My words")}
          </button>
        )
      ) : (w.reason === "soundsDifferent" || w.reason === "didntCatch") && onPlaySlowly ? (
        <button type="button" className="btn btn-sm" onClick={onPlaySlowly}>
          <Icon name="play" size={11} />
          {t("Play at 0.7×")}
        </button>
      ) : (
        <span />
      )}
    </div>
  );
}
