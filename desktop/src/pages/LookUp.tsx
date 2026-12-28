// Look up: a word, a phrase or a whole line from something watched or read outside Eksigo (a film, a series, a video
// anywhere). The learner types what the subtitles say; the word card explains it and adds it to My words.

import { useEffect, useRef, useState, type FormEvent } from "react";
import { useLocation, useNavigate, useSearchParams } from "react-router";
import { LookupCard, type Selection } from "../components/LookupCard";
import { Icon } from "../components/Icon";
import { Kbd, Page } from "../components/Shell";
import { t } from "../lib/i18n";
import { clearLookups, remember, useLookups } from "../lib/lookups";
import { useMeaningLanguage } from "../lib/words";

/** A long subtitle, twice over. */
const LONGEST = 300;

export const lookUpPath = (text: string) => `/look-up?q=${encodeURIComponent(text)}`;

const typed = (text: string): Selection => ({ itemId: 0, idx: 0, from: 0, to: 0, text, typed: "", sentence: "", rect: new DOMRect(), fromAi: true, lookedUp: true });

export function LookUp() {
  const [params] = useSearchParams();
  const asked = params.get("q") ?? "";
  const { state } = useLocation();
  const navigate = useNavigate();
  const [lang] = useMeaningLanguage();
  const lately = useLookups();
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
      if (!at || at === document.body || at === field.current) toField();
    };
    window.addEventListener("focus", back);
    return () => window.removeEventListener("focus", back);
  }, []);

  const open = (words: string) => {
    remember(words, lang);
    navigate(lookUpPath(words));
    // So that A adds the word and the arrow keys scroll.
    field.current?.blur();
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const words = text.replace(/\s+/g, " ").trim();
    if (words) open(words);
  };

  return (
    <Page crumbs={["Look up"]} keys={[["Enter", "Look up"], ["A", "Add to My words"], ["Mod L", "Next word"]]}>
      <div style={{ display: "flex", minHeight: "100%" }}>
        <div className="page" style={{ flexGrow: 1, minWidth: 0 }}>
          <div>
            <h1 className="h1">{t("Look up")}</h1>
            <p className="muted" style={{ marginTop: 8, fontSize: 14, lineHeight: 1.5, maxWidth: 640 }}>
              {t("Watching or reading something outside Eksigo? Type a word, a phrase or a whole line from the subtitles.")}
            </p>
          </div>
          <form onSubmit={submit} style={{ display: "flex", gap: 8, maxWidth: 640 }}>
            <label className="input input-lg" style={{ flexGrow: 1, minWidth: 0 }}>
              <Icon name="search" size={15} />
              <input
                ref={field}
                type="text"
                value={text}
                onChange={(e) => setText(e.target.value)}
                maxLength={LONGEST}
                placeholder={t("A word, a phrase or a whole line")}
                aria-label={t("A word, a phrase or a whole line")}
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="off"
                spellCheck={false}
              />
            </label>
            <button type="submit" className="btn btn-primary" style={{ height: 40 }} disabled={!text.trim()}>
              {t("Look up")}
            </button>
          </form>
          {asked && lately && (
            <div style={{ maxWidth: 640 }}>
              <LookupCard key={asked} sel={typed(asked)} path={null} docked onClose={toField} onInstead={open} />
            </div>
          )}
        </div>
        {!!lately?.length && (
          <aside className="insp" aria-label={t("Looked up lately")}>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <span className="eyebrow" style={{ flexGrow: 1 }}>
                {t("Looked up lately")}
              </span>
              <button type="button" className="btn btn-sm btn-ghost" onClick={() => clearLookups()}>
                {t("Clear")}
              </button>
            </div>
            <div className="lately">
              {lately.map((l) => (
                <button key={l.text} type="button" className="lately-word" aria-current={l.text === asked || undefined} title={l.text} onClick={() => open(l.text)}>
                  {l.text}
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
