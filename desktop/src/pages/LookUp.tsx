// Look up: a word, a phrase or a whole line from something watched or read outside Eksigo (a film, a series, a video
// anywhere). The learner types or says what the subtitles say; the word card explains it and adds it to My words.

import { useEffect, useLayoutEffect, useRef, useState, type FormEvent } from "react";
import { useLocation, useNavigate, useSearchParams } from "react-router";
import { LookupCard, type Selection } from "../components/LookupCard";
import { Icon } from "../components/Icon";
import { Kbd, Page } from "../components/Shell";
import { once, useVoice, type Phase } from "../components/voice";
import { t } from "../lib/i18n";
import { clearLookups, remember, useLookups } from "../lib/lookups";

/** A long subtitle, twice over. */
const LONGEST = 300;
/** And no longer to say: then what was said waits in the field. */
const LONGEST_MS = 30_000;

export const lookUpPath = (text: string) => `/look-up?q=${encodeURIComponent(text)}`;

const typed = (text: string): Selection => ({ itemId: 0, idx: 0, from: 0, to: 0, text, typed: "", sentence: "", rect: new DOMRect(), fromAi: true, lookedUp: true });

export function LookUp() {
  const [params] = useSearchParams();
  const asked = params.get("q") ?? "";
  const { state } = useLocation();
  const navigate = useNavigate();
  const before = useLookups();
  const [clearing, setClearing] = useState(false);
  const [text, setText] = useState(asked);
  const field = useRef<HTMLInputElement>(null);
  const toField = () => {
    field.current?.focus();
    field.current?.select();
  };

  useEffect(() => setText(asked), [asked]);
  // Ready to type: when the page opens, on Mod L, and on coming back from the film for the next word.
  const focus = (state as { focus?: number } | null)?.focus;
  useEffect(() => {
    if (!asked || focus) toField();
  }, [asked, focus]);
  useEffect(() => {
    const back = () => {
      const at = document.activeElement;
      // Unless they were writing a question.
      if (at === field.current || !at?.closest("input, textarea")) toField();
    };
    window.addEventListener("focus", back);
    return () => window.removeEventListener("focus", back);
  }, []);

  const open = (words: string) => {
    remember(words);
    navigate(lookUpPath(words));
    // So that A adds the word.
    field.current?.blur();
  };

  // Spoken words wait in the field after Done, to be read and put right, like a question to the AI. Look up is the quick
  // way: at once.
  const { phase, speaking, elsewhere, under, meter, doneButton, speak, cancel, finish, setNote } = useVoice({
    about: null,
    longest: LONGEST_MS,
    words: {
      getting: t("Getting the microphone ready for you. This is needed only once."),
      ready: t("Ready. Click the microphone and speak."),
      failed: t("Speaking couldn't be set up. Check your connection, then try again."),
      tooLong: t("That's long. Shorten it, then press Enter."),
    },
    onSaid: (said, atOnce) => {
      setText(said);
      const now = atOnce && said.length <= LONGEST;
      after.current = now ? "look" : "change";
      if (now) open(said);
      else if (said.length > LONGEST) setNote(t("That's long. Shorten it, then press Enter."));
    },
  });
  /** What comes next with the words just said; nothing when it was cancelled. */
  const after = useRef<"look" | "change" | null>(null);
  const last = useRef<Phase>("typing");
  useLayoutEffect(() => {
    // The field is back: ready to type, unless the words are looked up (so that A adds them).
    if (phase === "typing" && last.current !== "typing" && after.current !== "look") {
      toField();
      if (after.current === "change") field.current?.setSelectionRange(LONGEST * 9, LONGEST * 9);
    }
    after.current = null;
    last.current = phase;
  }, [phase]);
  /** Clicked instead: what was being said is dropped, and the microphone goes off. */
  const pick = (words: string) => {
    if (speaking) {
      after.current = "look";
      cancel();
    }
    open(words);
  };
  const clear = () => {
    setClearing(false);
    // Its card goes with the list.
    navigate("/look-up");
    clearLookups();
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (phase !== "typing") return;
    const words = text.replace(/\s+/g, " ").trim();
    setNote(null);
    if (words) open(words);
  };

  return (
    <Page crumbs={["Look up"]} keys={[["Enter", "Look up"], ["A", "Add to My words"], ["Mod L", "Next word"]]}>
      <div style={{ display: "flex", minHeight: "100%" }}>
        <div className={asked ? "page look-up" : "page"} style={{ flexGrow: 1, minWidth: 0 }}>
          <div>
            <h1 className="h1">{t("Look up")}</h1>
            {!asked && (
              <p className="muted" style={{ marginTop: 8, fontSize: 14, lineHeight: 1.5 }}>
                {t("Watching or reading something outside Eksigo? Type or say a word, a phrase or a whole line from the subtitles.")}
              </p>
            )}
          </div>
          <div>
            <form onSubmit={submit} style={{ display: "flex", gap: 8 }}>
              {phase === "typing" ? (
                <div className="input input-lg look-up-field">
                  <label>
                    <Icon name="search" size={15} />
                    <input
                      ref={field}
                      type="text"
                      value={text}
                      onChange={(e) => setText(e.target.value)}
                      // Still held down from Done: the words are to be read first.
                      onKeyDown={(e) => e.key === "Enter" && e.repeat && e.preventDefault()}
                      maxLength={LONGEST}
                      placeholder={t("A word, a phrase or a whole line")}
                      aria-label={t("A word, a phrase or a whole line")}
                      autoComplete="off"
                      autoCorrect="off"
                      autoCapitalize="off"
                      spellCheck={false}
                    />
                  </label>
                  <button type="button" className="btn btn-sm btn-ghost" aria-label={t("Say it")} title={t("Say it")} disabled={elsewhere} onClick={once(speak)}>
                    <Icon name="podcasts" size={16} stroke={1.8} />
                  </button>
                </div>
              ) : (
                <div className="input input-lg look-up-field">
                  {meter}
                  <button type="button" className="btn btn-sm btn-ghost" aria-label={t("Cancel")} title={t("Cancel")} onClick={cancel}>
                    <Icon name="x" size={14} />
                  </button>
                  {phase !== "getting" && (
                    <button ref={doneButton} type="button" className="btn btn-sm btn-primary" title={t("Read it before you look it up")} disabled={phase !== "on"} onClick={once(() => finish(false))}>
                      {t("Done")}
                    </button>
                  )}
                </div>
              )}
              {/* While speaking, it looks the words up without reading them first. */}
              {phase === "typing" ? (
                <button key="type" type="submit" className="btn btn-primary" style={{ height: 40 }} disabled={!text.trim()}>
                  {t("Look up")}
                </button>
              ) : (
                <button key="say" type="button" className="btn" style={{ height: 40 }} title={t("Look it up now")} disabled={phase !== "on"} onClick={once(() => finish(true))}>
                  {t("Look up")}
                </button>
              )}
            </form>
            {under && (
              <div className="lookup-sub" style={{ marginTop: 6 }} role="status">
                {under}
              </div>
            )}
          </div>
          {asked && before && <LookupCard key={asked} sel={typed(asked)} path={null} docked onClose={toField} onInstead={pick} asleep={speaking} />}
        </div>
        {!!before?.length && (
          <aside className="insp" aria-label={t("Looked up before")}>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <span className="eyebrow" style={{ flexGrow: 1 }}>
                {t("Looked up before")}
              </span>
              {!clearing && (
                <button type="button" className="btn btn-sm btn-ghost" onClick={() => setClearing(true)}>
                  {t("Clear")}
                </button>
              )}
            </div>
            {clearing && (
              <div className="lately-clear" role="alertdialog" aria-describedby="clear-text">
                <div id="clear-text">{t("Clear the whole list? The AI's answers to your questions go too, except for words in My words.")}</div>
                <div style={{ display: "flex", gap: 8 }}>
                  <button type="button" className="btn btn-sm btn-danger" onClick={clear}>
                    {t("Clear")}
                  </button>
                  <button type="button" className="btn btn-sm btn-ghost" onClick={() => setClearing(false)} autoFocus>
                    {t("Keep it")}
                  </button>
                </div>
              </div>
            )}
            <div className="lately">
              {before.map((text) => (
                <button key={text} type="button" className="lately-word" aria-current={text === asked || undefined} title={text} onClick={() => pick(text)}>
                  {text}
                </button>
              ))}
            </div>
          </aside>
        )}
      </div>
    </Page>
  );
}

/** On My words: where words from outside Eksigo come in. */
export function LookUpButton() {
  const navigate = useNavigate();
  return (
    <button type="button" className="btn" onClick={() => navigate("/look-up")}>
      {t("Look up a word")} <Kbd keys="Mod L" />
    </button>
  );
}
