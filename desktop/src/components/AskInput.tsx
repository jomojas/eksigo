// The field for a question to the AI, typed or spoken: under a sentence and in the word card. The microphone writes
// what the learner says down on this computer (voice_question.rs in the Rust core). The words land in the field, to be
// read and changed before they're sent, or are sent at once.

import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type MouseEvent } from "react";
import { backend, on, QUESTIONS_MODEL, type RecordingStatus } from "../lib/backend";
import { bytes, clock } from "../lib/format";
import { t } from "../lib/i18n";
import { isMac } from "../lib/platform";
import { useMeaningLanguage } from "../lib/words";
import { Icon } from "./Icon";
import { Kbd } from "./Shell";

/** A question takes no longer than this: then what was said waits in the field, like after Done. */
const LONGEST_MS = 120_000;
const LEVELS = 24;
const QUIET: RecordingStatus = { ms: 0, level: 0, paused: false, silent: false, failed: false };

/** For a button: the second click of a double-click is not for what has appeared under the mouse meanwhile. */
const once = (act: () => void) => (e: MouseEvent) => {
  if (e.detail < 2) act();
};

/** The field whose question is being spoken: there may be several on the page, and one microphone. */
let speaker: object | null = null;
/** Waits for the speech model so far, in every field. */
let prepared = 0;
const waiting = new Set<() => void>();
const speakerIs = (who: object | null) => {
  speaker = who;
  waiting.forEach((tell) => tell());
};
const speakerWas = (who: object) => {
  if (speaker === who) speakerIs(null);
};
const onSpeaker = (tell: () => void) => {
  waiting.add(tell);
  return () => void waiting.delete(tell);
};

/** `getting`: the speech model is on its way (once). `on`: the microphone listens. `writing`: turning it into text. */
type Phase = "typing" | "getting" | "starting" | "on" | "writing";

export function AskInput({
  about,
  placeholder,
  label,
  busy,
  onSend,
  onEscape,
  onVoice,
  small = false,
  autoFocus = false,
}: {
  /** What the question is about, so its words are recognised. */
  about: string;
  placeholder: string;
  label: string;
  /** An answer is being written: nothing can be sent. */
  busy: boolean;
  onSend: (question: string) => void;
  onEscape?: () => void;
  /** The microphone is in use, or no longer: the keys are the field's meanwhile. */
  onVoice?: (inUse: boolean) => void;
  small?: boolean;
  autoFocus?: boolean;
}) {
  const [lang] = useMeaningLanguage();
  const [text, setText] = useState("");
  const [phase, setPhase] = useState<Phase>("typing");
  const [status, setStatus] = useState(QUIET);
  const [levels, setLevels] = useState<number[]>([]);
  const [got, setGot] = useState<{ received: number; total: number } | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const doneButton = useRef<HTMLButtonElement>(null);
  /** Each use of the microphone has its number: what comes back for one that was cancelled is dropped. */
  const turn = useRef(0);
  /** The question being spoken, as the Rust core knows it: it never ends one question for another. */
  const question = useRef(0);
  const preparing = useRef(0);
  const live = useRef<Phase>("typing");
  live.current = phase;
  const taken = useRef(busy);
  taken.current = busy;
  const sendIt = useRef(onSend);
  sendIt.current = onSend;
  /** Another field on the page has the microphone. */
  const [me] = useState(() => ({}));
  const elsewhere = useSyncExternalStore(onSpeaker, () => speaker !== null && speaker !== me);

  useEffect(() => {
    if (autoFocus) field.current?.focus();
    return () => {
      // Closed while speaking: nothing is asked.
      turn.current++;
      if (live.current === "starting" || live.current === "on") backend.voiceCancel(question.current);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const send = (q: string) => {
    // As it is now: a spoken question comes here a moment after its click.
    if (!q.trim() || taken.current) return;
    setText("");
    setNote(null);
    sendIt.current(q.trim());
  };

  /** Back to typing (the cursor goes to the field, below). */
  const type = (why: string | null = null) => {
    turn.current++;
    speakerWas(me);
    setPhase("typing");
    setNote(why);
  };

  const speak = async () => {
    const mine = ++turn.current;
    const over = () => turn.current !== mine;
    setNote(null);
    setStatus(QUIET);
    setLevels([]);
    try {
      const id = await backend.voiceReady();
      if (id === null) {
        if (over()) return;
        setGot(null);
        setPhase("getting");
        try {
          await backend.voicePrepare((preparing.current = ++prepared));
        } catch {
          return over() ? undefined : type(t("Voice questions couldn't be set up. Check your connection, then try again."));
        }
        // The microphone doesn't turn itself on minutes after the click.
        return over() ? undefined : type(t("Ready. Click the microphone and ask."));
      }
      if (over()) return;
      if (speaker && speaker !== me) return type();
      question.current = id;
      speakerIs(me);
      setPhase("starting");
      // Nothing plays into the microphone (the Rust core stops the audio).
      document.querySelectorAll("video").forEach((v) => v.pause());
      window.speechSynthesis?.cancel();
      await backend.voiceStart(id);
      if (over()) return backend.voiceCancel(id);
      setPhase("on");
    } catch (e) {
      if (!over()) type(String(e));
    }
  };

  const cancel = () => {
    if (phase === "starting" || phase === "on") backend.voiceCancel(question.current);
    if (phase === "getting") backend.voicePrepareCancel(preparing.current);
    type();
  };

  /** The microphone turns off and the words are written into the field, or sent at once. */
  const finish = async (atOnce: boolean, why: string | null = null) => {
    if (live.current !== "on") return;
    live.current = "writing";
    const mine = turn.current;
    setPhase("writing");
    try {
      const said = await backend.voiceStop(question.current, lang, about);
      if (turn.current !== mine) return;
      if (!said) return type(t("Nothing was heard. Click the microphone and try again."));
      const whole = [text.trim(), said].filter(Boolean).join(" ");
      if (atOnce && !taken.current) {
        type();
        send(whole);
      } else {
        setText(whole);
        type(why);
      }
    } catch (e) {
      if (turn.current === mine) type(String(e));
    }
  };

  useEffect(() => {
    if (phase !== "starting" && phase !== "on") return;
    return on("voice-question", (s) => {
      setStatus(s);
      setLevels((l) => [...l.slice(1 - LEVELS), s.level]);
    });
  }, [phase]);
  // The window was closed: the microphone is off or doesn't turn on, and what is still being written down isn't asked.
  // The page may live on behind the menu bar icon. (With `typing` this ends a click that is still on its way.)
  useEffect(() => on("voice-question-cancelled", () => (live.current === "typing" ? void turn.current++ : type())), []);
  useEffect(() => {
    if (phase !== "getting") return;
    return on("model-download", (p) => p.id === QUESTIONS_MODEL && p.state === "downloading" && setGot(p));
  }, [phase]);
  const microphone = phase === "starting" || phase === "on";
  useEffect(() => {
    if (microphone) return () => speakerWas(me);
  }, [microphone, me]);
  const tooLong = phase === "on" && status.ms >= LONGEST_MS;
  useEffect(() => {
    if (tooLong) finish(false, t("Two minutes is the longest. Check your question, then send it."));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tooLong]);

  // While the learner speaks, Enter is Done (Enter again sends) and Esc cancels; the page's own keys (Space, R, A …) wait.
  const speaking = phase === "starting" || phase === "on" || phase === "writing";
  const keys = useRef<(e: KeyboardEvent) => void>(() => {});
  keys.current = (e) => {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    // Another field may still be writing its question down: a key is for the one being spoken in, and for one only.
    if (speaker && speaker !== me) return;
    e.stopImmediatePropagation();
    // A key held down is one press: it doesn't finish what it started.
    if (e.key === "Enter" && (e.repeat || e.shiftKey)) return e.preventDefault();
    if (e.key === "Escape") {
      e.preventDefault();
      cancel();
    } else if (e.key === "Enter" && !(e.target instanceof HTMLButtonElement)) {
      e.preventDefault();
      finish(false);
    }
  };
  useEffect(() => {
    onVoice?.(speaking);
    if (!speaking) return;
    const onKey = (e: KeyboardEvent) => keys.current(e);
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      onVoice?.(false);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [speaking]);
  const before = useRef<Phase>("typing");
  useLayoutEffect(() => {
    if (phase === "on") doneButton.current?.focus();
    const f = field.current;
    if (phase === "typing" && before.current !== "typing" && f) {
      // The cursor goes behind the words, ready to change them or to add some.
      f.focus();
      f.setSelectionRange(f.value.length, f.value.length);
      f.scrollTop = f.scrollHeight;
    }
    before.current = phase;
  }, [phase]);

  const height = small ? 24 : 26;
  const sendIcon = <Icon name="send" size={12} stroke={2} />;
  const under =
    speaking && status.silent
      ? t(isMac ? "Eksigo can't hear the microphone. Check that it's allowed in System Settings › Privacy & Security › Microphone and not muted, then try again." : "Eksigo can't hear the microphone. Check that it's allowed in Settings › Privacy & security › Microphone and not muted, then try again.")
      : speaking
        ? t("Your voice stays on this computer. Only its text is sent.")
        : phase === "getting"
          ? t("Getting voice questions ready. This is needed only once.")
          : note;

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
      <form
        className={small ? "ask-field lookup-ask" : "ask-field"}
        onSubmit={(e) => {
          e.preventDefault();
          if (phase === "typing") send(text);
        }}
      >
        {phase === "typing" ? (
          <>
            {/* As high as its text, and the buttons go below when they'd squeeze it (app.css): a spoken question is often
                longer than one line. */}
            <span className="ask-text" data-text={text}>
              <textarea
                ref={field}
                rows={1}
                value={text}
                onChange={(e) => setText(e.target.value)}
                onKeyDown={(e) => {
                  // Enter and Esc that belong to the Chinese, Japanese or Korean keyboard. WebKit says so only with 229.
                  if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                  if (e.key === "Enter" && !e.shiftKey) {
                    e.preventDefault();
                    // Still held down from Done: the words are to be read first.
                    if (!e.repeat) send(text);
                  } else if (e.key === "Escape" && onEscape) {
                    e.preventDefault();
                    e.stopPropagation();
                    onEscape();
                  }
                }}
                placeholder={placeholder}
                aria-label={label}
              />
            </span>
            <span className="ask-buttons">
              {!small && text.trim() && <Kbd keys="Enter" />}
              <button type="button" className="btn btn-sm btn-ghost" style={{ height, padding: "0 6px" }} aria-label={t("Ask by voice")} title={t("Ask by voice")} disabled={busy || elsewhere} onClick={once(speak)}>
                <Icon name="podcasts" size={14} stroke={1.8} />
              </button>
              <button type="submit" className={small ? "btn btn-sm btn-ghost" : "btn btn-sm btn-primary"} style={{ height, padding: small ? "0 6px" : "0 8px" }} aria-label={t("Send")} disabled={!text.trim() || busy}>
                {sendIcon}
              </button>
            </span>
          </>
        ) : (
          <>
            {phase === "getting" || phase === "writing" ? (
              <span className={phase === "writing" ? "ask-meter ask-voice" : "ask-voice"} role="status">
                {phase === "writing" ? t("Writing it down…") : got ? `${bytes(got.received)} / ${bytes(got.total)}` : "…"}
              </span>
            ) : (
              <span className="ask-meter">
                <span className="sp-recdot" role="img" aria-label={t("Recording")} />
                <span className="ask-levels" aria-hidden="true">
                  {[...Array(Math.max(0, LEVELS - levels.length)).fill(0), ...levels].map((l, i) => (
                    <i key={i} style={{ height: Math.max(3, Math.round(Math.sqrt(l) * 18)) }} />
                  ))}
                </span>
                <span className="mono" style={{ fontSize: 12, color: "var(--ink-subtle)" }} role="timer" aria-live="off">
                  {clock(status.ms / 1000)}
                </span>
              </span>
            )}
            <span className="ask-buttons">
              <button type="button" className="btn btn-sm btn-ghost" style={{ height, padding: "0 6px" }} aria-label={t("Cancel")} title={t("Cancel")} onClick={cancel}>
                <Icon name="x" size={13} />
              </button>
              {/* They stay while it's written down, so × doesn't move under the mouse. */}
              {phase !== "getting" && (
                <>
                  <button ref={doneButton} type="button" className="btn btn-sm btn-primary" style={{ height, padding: "0 10px" }} title={t("Read it before you send it")} disabled={phase !== "on"} onClick={once(() => finish(false))}>
                    {t("Done")}
                  </button>
                  <button type="button" className="btn btn-sm btn-ghost" style={{ height, padding: "0 6px" }} aria-label={t("Send now")} title={t("Send now")} disabled={phase !== "on"} onClick={once(() => finish(true))}>
                    {sendIcon}
                  </button>
                </>
              )}
            </span>
          </>
        )}
      </form>
      {under && (
        <div className="lookup-sub" style={{ fontSize: 12 }} role="status">
          {under}
        </div>
      )}
    </div>
  );
}
