// The microphone of a field: what the learner says is written down on this computer (voice_question.rs in the Rust
// core) and given to the field. Used by a question to the AI (AskInput.tsx) and by Look up (pages/LookUp.tsx).

import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type MouseEvent } from "react";
import { backend, on, QUESTIONS_MODEL, type RecordingStatus } from "../lib/backend";
import { bytes, clock } from "../lib/format";
import { t } from "../lib/i18n";
import { isMac } from "../lib/platform";
import { useMeaningLanguage } from "../lib/words";

const LEVELS = 24;
const QUIET: RecordingStatus = { ms: 0, level: 0, paused: false, silent: false, failed: false };

/** For a button: the second click of a double-click is not for what has appeared under the mouse meanwhile. */
export const once = (act: () => void) => (e: MouseEvent) => {
  if (e.detail < 2) act();
};

/** The field that is being spoken into: there may be several on the page, and one microphone. */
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
export type Phase = "typing" | "getting" | "starting" | "on" | "writing";

export function useVoice({
  about,
  longest,
  words,
  onSaid,
  onVoice,
}: {
  /** What the question is about, so its words are recognised. Null: English words to look up. */
  about: string | null;
  /** Nobody speaks longer than this, in ms: then what was said waits in the field. */
  longest: number;
  words: { getting: string; ready: string; failed: string; tooLong: string };
  /** What was said. `atOnce`: to be sent without reading it first. */
  onSaid: (said: string, atOnce: boolean) => void;
  /** The microphone is in use, or no longer: the keys are the field's meanwhile. */
  onVoice?: (inUse: boolean) => void;
}) {
  const [lang] = useMeaningLanguage();
  const [phase, setPhase] = useState<Phase>("typing");
  const [status, setStatus] = useState(QUIET);
  const [levels, setLevels] = useState<number[]>([]);
  const [got, setGot] = useState<{ received: number; total: number } | null>(null);
  const [note, setNote] = useState<string | null>(null);
  /** The button that ends it: it has the focus while the microphone is on. */
  const doneButton = useRef<HTMLButtonElement>(null);
  /** Each use of the microphone has its number: what comes back for one that was cancelled is dropped. */
  const turn = useRef(0);
  /** What is being spoken, as the Rust core knows it: it never ends one for another. */
  const question = useRef(0);
  const preparing = useRef(0);
  const live = useRef<Phase>("typing");
  live.current = phase;
  const give = useRef(onSaid);
  give.current = onSaid;
  /** Another field on the page has the microphone. */
  const [me] = useState(() => ({}));
  const elsewhere = useSyncExternalStore(onSpeaker, () => speaker !== null && speaker !== me);

  useEffect(
    () => () => {
      // Closed while speaking: nothing is asked.
      turn.current++;
      if (live.current === "starting" || live.current === "on") backend.voiceCancel(question.current);
    },
    [],
  );

  /** Back to typing. */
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
          return over() ? undefined : type(words.failed);
        }
        // The microphone doesn't turn itself on minutes after the click.
        return over() ? undefined : type(words.ready);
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

  /** The microphone turns off, and the words go to the field. */
  const finish = async (atOnce: boolean, why: string | null = null) => {
    if (live.current !== "on") return;
    live.current = "writing";
    const mine = turn.current;
    setPhase("writing");
    try {
      const said = await backend.voiceStop(question.current, lang, about);
      if (turn.current !== mine) return;
      if (!said) return type(t("Nothing was heard. Click the microphone and try again."));
      type(why);
      give.current(said, atOnce);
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
  const tooLong = phase === "on" && status.ms >= longest;
  useEffect(() => {
    if (tooLong) finish(false, words.tooLong);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tooLong]);

  // While the learner speaks, Enter ends it, like Done, and Esc cancels; the page's own keys (Space, R, A …) wait.
  const speaking = phase === "starting" || phase === "on" || phase === "writing";
  const keys = useRef<(e: KeyboardEvent) => void>(() => {});
  keys.current = (e) => {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    // For the list of a Chinese, Japanese or Korean keyboard, in another field. WebKit says so only with 229.
    if (e.isComposing || e.keyCode === 229) return;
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
  useLayoutEffect(() => {
    if (phase === "on") doneButton.current?.focus();
  }, [phase]);

  /** The line under the field. */
  const under =
    speaking && status.silent
      ? t(isMac ? "Eksigo can't hear the microphone. Check that it's allowed in System Settings › Privacy & Security › Microphone and not muted, then try again." : "Eksigo can't hear the microphone. Check that it's allowed in Settings › Privacy & security › Microphone and not muted, then try again.")
      : speaking
        ? t("Your voice stays on this computer. Only its text is sent.")
        : phase === "getting"
          ? words.getting
          : note;

  /** In the field's place meanwhile: how the download goes, the moving picture of the voice, or that it's being written down. */
  const meter =
    phase === "getting" || phase === "writing" ? (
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
    );

  return { phase, speaking, elsewhere, under, meter, doneButton, speak, cancel, finish, setNote };
}
