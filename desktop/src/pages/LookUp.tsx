// Look up: a word, a phrase or a whole line from something watched or read outside Eksigo (a film, a series, a video
// anywhere). The learner types or says what the subtitles say; the word card explains it and adds it to My words.

import { useEffect, useLayoutEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { useLocation, useNavigate, useSearchParams } from "react-router";
import { LookupCard, type Selection } from "../components/LookupCard";
import { Icon } from "../components/Icon";
import { Kbd, Page } from "../components/Shell";
import { once, useVoice, type Phase } from "../components/voice";
import { backend, type FoundTalk, type Piece } from "../lib/backend";
import { t } from "../lib/i18n";
import { clearLookups, remember, useLookups } from "../lib/lookups";
import { useMeaningLanguage } from "../lib/words";

/** A long subtitle, twice over. */
const LONGEST = 300;
/** And no longer to say: then what was said waits in the field. */
const LONGEST_MS = 30_000;

/** `sentence`: the words were clicked in it, in a line or an answer on Look up. */
export const lookUpPath = (text: string, sentence = "") => `/look-up?q=${encodeURIComponent(text)}${sentence && `&in=${encodeURIComponent(sentence)}`}`;

const picked = (text: string, sentence: string): Selection => ({ itemId: 0, idx: 0, from: 0, to: 0, text, typed: "", sentence, rect: new DOMRect(), fromAi: true, lookedUp: true });

export function LookUp() {
  const [params] = useSearchParams();
  const asked = params.get("q") ?? "";
  const within = params.get("in") ?? "";
  const { state } = useLocation();
  const navigate = useNavigate();
  const before = useLookups();
  const [clearing, setClearing] = useState(false);
  const [query, setQuery] = useState("");
  const [searching, setSearching] = useState(false);
  const { found, fresh } = useFound(query);
  const [text, setText] = useState(asked);
  const field = useRef<HTMLInputElement>(null);
  const toField = () => {
    field.current?.focus();
    field.current?.select();
  };

  useEffect(() => setText(asked), [asked]);
  // Ready to type: when the page opens, on Mod L, and on coming back from the film for the next word.
  const { focus, at } = (state ?? {}) as { focus?: number; at?: number };
  // Clicked again, it shows the place again.
  const show = useMemo(() => (at === undefined ? null : { at }), [state]);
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
  const quiet = () => {
    if (!speaking) return;
    after.current = "look";
    cancel();
  };
  const pick = (words: string) => {
    quiet();
    open(words);
  };
  /** The conversation opens where the search found it. */
  const pickFound = (f: FoundTalk) => {
    quiet();
    if (!f.sentence) remember(f.text);
    navigate(lookUpPath(f.text, f.sentence), { state: f.excerpt.length ? { at: f.at } : null });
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
    // Spoken, it can be longer than the field takes.
    if (words.length > LONGEST) return setNote(t("That's long. Shorten it, then press Enter."));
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
          {asked && within && <div className="lookup-sub ell">“{within}”</div>}
          {asked && before && (
            <LookupCard key={`${within}|${asked}`} sel={picked(asked, within)} path={null} docked onClose={toField} onInstead={pick} asleep={speaking || searching} show={show} />
          )}
        </div>
        {!!before?.length && (
          <aside className="insp" style={{ gap: 14 }} aria-label={t("Looked up before")}>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <span className="eyebrow" style={{ flexGrow: 1 }}>
                {t("Looked up before")}
              </span>
              {/* It clears the whole list, not what the search shows. */}
              {!clearing && !query.trim() && (
                <button type="button" className="btn btn-sm btn-ghost" onClick={() => setClearing(true)}>
                  {t("Clear")}
                </button>
              )}
            </div>
            {clearing && (
              <div className="lately-clear" role="alertdialog" aria-describedby="clear-text">
                <div id="clear-text">{t("Clear the whole list? The AI's answers to your questions go too, except for words in My words or in an episode.")}</div>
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
            {!clearing && (
              <label className="input" style={{ flexShrink: 0 }}>
                <Icon name="search" size={13} />
                <input
                  type="search"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  onFocus={() => setSearching(true)}
                  onBlur={() => setSearching(false)}
                  onKeyDown={(e) => {
                    // Those keys belong to the list of a Chinese, Japanese or Korean keyboard while it is open.
                    if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                    if (e.key === "Enter" && fresh && found?.[0]) pickFound(found[0]);
                    if (e.key !== "Escape") return;
                    e.preventDefault();
                    if (query) setQuery("");
                    else toField();
                  }}
                  placeholder={t("Search words and chats")}
                  aria-label={t("Search what you looked up and the conversations")}
                  autoComplete="off"
                  autoCorrect="off"
                  autoCapitalize="off"
                  spellCheck={false}
                />
              </label>
            )}
            <div className="lately">
              {found
                ? found.map((f) => (
                    <button
                      key={`${f.sentence}|${f.text}`}
                      type="button"
                      className="lately-word"
                      aria-current={(f.text === asked && f.sentence === within) || undefined}
                      title={f.text}
                      onClick={() => fresh && pickFound(f)}
                    >
                      <Marked pieces={f.title} />
                      {f.excerpt.length > 0 && (
                        <span className="lately-said">
                          <Marked pieces={f.excerpt} />
                        </span>
                      )}
                    </button>
                  ))
                : before.map((text) => (
                    <button key={text} type="button" className="lately-word" aria-current={(text === asked && !within) || undefined} title={text} onClick={() => pick(text)}>
                      {text}
                    </button>
                  ))}
              <div role="status">
                {found?.length === 0 && (
                  <div className="lookup-sub" style={{ padding: "6px 8px", overflowWrap: "anywhere" }}>
                    {t("Nothing matches “{query}”.", { query: query.trim() })}
                  </div>
                )}
              </div>
            </div>
          </aside>
        )}
      </div>
    </Page>
  );
}

/** What the search finds; null while nothing is searched for. What it found last stays until there is something newer:
 * `fresh` is false until then. */
function useFound(query: string): { found: FoundTalk[] | null; fresh: boolean } {
  const [lang] = useMeaningLanguage();
  const [found, setFound] = useState<{ found: FoundTalk[]; by: string } | null>(null);
  const words = query.trim();
  const by = `${lang} ${words}`;
  useEffect(() => {
    if (!words) return setFound(null);
    let live = true;
    backend.searchLookups(lang, words).then(
      (found) => live && setFound({ found, by }),
      () => live && setFound({ found: [], by }),
    );
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [by]);
  return { found: words ? (found?.found ?? null) : null, fresh: found?.by === by };
}

const Marked = ({ pieces }: { pieces: Piece[] }) => pieces.map((p, i) => (p.hit ? <mark key={i}>{p.text}</mark> : p.text));

/** On My words: where words from outside Eksigo come in. */
export function LookUpButton() {
  const navigate = useNavigate();
  return (
    <button type="button" className="btn" onClick={() => navigate("/look-up")}>
      {t("Look up a word")} <Kbd keys="Mod L" />
    </button>
  );
}
