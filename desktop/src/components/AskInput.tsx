// The field for a question to the AI, typed or spoken: under a sentence and in the word card. Spoken words (voice.tsx)
// land in the field, to be read and changed before they're sent, or are sent at once.

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { t } from "../lib/i18n";
import { Icon } from "./Icon";
import { Kbd } from "./Shell";
import { once, useVoice, type Phase } from "./voice";

/** A question takes no longer than this: then what was said waits in the field, like after Done. */
const LONGEST_MS = 120_000;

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
  const [text, setText] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  const taken = useRef(busy);
  taken.current = busy;

  const send = (q: string) => {
    // As it is now: a spoken question comes here a moment after its click.
    if (!q.trim() || taken.current) return;
    setText("");
    setNote(null);
    onSend(q.trim());
  };

  const { phase, elsewhere, under, meter, doneButton, speak, cancel, finish, setNote } = useVoice({
    about,
    longest: LONGEST_MS,
    words: {
      getting: t("Getting voice questions ready. This is needed only once."),
      ready: t("Ready. Click the microphone and ask."),
      failed: t("Voice questions couldn't be set up. Check your connection, then try again."),
      tooLong: t("Two minutes is the longest. Check your question, then send it."),
    },
    enter: "read",
    onSaid: (said, atOnce) => {
      const whole = [text.trim(), said].filter(Boolean).join(" ");
      if (atOnce && !taken.current) send(whole);
      else setText(whole);
    },
    onVoice,
  });

  useEffect(() => {
    if (autoFocus) field.current?.focus();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const before = useRef<Phase>("typing");
  useLayoutEffect(() => {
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
            {meter}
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
