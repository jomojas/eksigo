// Real Talk (DESIGN.md section 2, "Real Talk: your own conversations"; designs D26–D28). The conversations the
// learner had on this computer, listened to through their own microphone (D26), and the feedback on one of them
// (D28). Listening itself has no window of ours (D27): it lives in the menu bar or tray (tray.rs), so this page only
// repeats its Pause and Stop. It needs ChatGPT; without it, the page says what Real Talk does and offers Connect
// ChatGPT. The audio is deleted once written down: only the English text is kept, here.

import { useCallback, useEffect, useState, type ReactNode } from "react";
import { useNavigate, useParams } from "react-router";
import { Icon } from "../components/Icon";
import { Kbd, Page } from "../components/Shell";
import { cancelConnect, connectChatGpt, useAi } from "../lib/ai";
import {
  backend,
  on,
  type Conversation,
  type ConversationDetail,
  type ModelProgress,
  type RealTalkFeedback,
  type RealTalkFix,
  type RealTalkNow,
  type RealTalkPage,
} from "../lib/backend";
import { clock, whenDay } from "../lib/format";
import { locale, t } from "../lib/i18n";
import { conversationPath, length, saveSaid, setProblem, SHORTCUT, useProblem } from "../lib/realtalk";
import { unmarked } from "../lib/speak";
import { useMeaningLanguage } from "../lib/words";
import { AddAll, AddWord, Marked } from "./Speak";

const timeOfDay = (unix: number) => new Date(unix * 1000).toLocaleTimeString(locale(), { hour: "numeric", minute: "2-digit" });
const when = (c: Conversation) => `${whenDay(c.startedAt)}, ${timeOfDay(c.startedAt)}`;
const named = (c: Conversation) => c.title || t("Conversation");
const written = (c: Conversation) => (c.ms ? Math.min(100, Math.round((c.doneMs / c.ms) * 100)) : 0);

/** The page's data, kept up to date while Real Talk listens, writes down and asks. */
function useRealTalkPage() {
  const [page, setPage] = useState<RealTalkPage | null>(null);
  const [download, setDownload] = useState<ModelProgress | null>(null);
  /** Why the page couldn't be read at all. */
  const [failed, setFailed] = useState<string | null>(null);
  const load = useCallback(() => {
    setFailed(null);
    backend.realTalk().then(
      (p) => {
        setPage(p);
        setFailed(null);
      },
      (e) => setFailed(String(e)),
    );
  }, []);
  useEffect(() => {
    load();
    const offs = [
      on("conversations", load),
      on("realtalk", (listening: RealTalkNow | null) => setPage((p) => (p ? { ...p, listening } : p))),
      on("model-download", (p) => {
        if (p.id !== "tiny" && p.id !== "base.en") return;
        setDownload(p.state === "downloading" ? p : null);
        if (p.state !== "downloading") load();
      }),
    ];
    return () => offs.forEach((off) => off());
  }, [load]);
  return { page, download, failed, load };
}

export function RealTalk() {
  const { status } = useAi();
  const { page, download, failed, load } = useRealTalkPage();
  const problem = useProblem();
  const [busy, setBusy] = useState(false);
  const connected = !!status?.using;

  // The models are fetched by themselves; a failed download waits for Try again.
  const missing = !!page?.setUp && !page.modelsReady && !page.downloading && !page.downloadError;
  useEffect(() => {
    if (missing) backend.prepareRealTalk().then(load);
  }, [missing, load]);

  const run = async (what: () => Promise<unknown>) => {
    setBusy(true);
    setProblem(null);
    try {
      await what();
    } catch (e) {
      setProblem(String(e));
    }
    setBusy(false);
    load();
  };

  if (!page || !status) {
    return (
      <Page crumbs={["Real Talk"]}>
        <section className="page">
          <h1 className="h1">{t("Real Talk")}</h1>
          {failed ? (
            <div className="notice notice-error" role="alert">
              <Icon name="alert" size={14} />
              <span style={{ flexGrow: 1 }}>
                {t("Real Talk couldn't be opened.")} {t(failed)}
              </span>
              <button type="button" className="btn btn-sm" onClick={load}>
                {t("Try again")}
              </button>
            </div>
          ) : (
            <div className="notice" role="status">
              <span className="spin spin-sm" aria-hidden="true" />
              {t("Loading…")}
            </div>
          )}
        </section>
      </Page>
    );
  }
  const firstTime = connected && !page.setUp;

  return (
    <Page crumbs={["Real Talk"]} keys={connected && page.setUp && !page.shortcutTaken ? [[SHORTCUT, "Start or stop listening"]] : []}>
      <div style={{ display: "flex", minHeight: "100%" }}>
        <section className="page" style={{ flexGrow: 1, minWidth: 0 }}>
          <div style={{ display: "flex", alignItems: "flex-end", gap: 16, flexWrap: "wrap" }}>
            <div style={{ display: "flex", flexDirection: "column", gap: 6, flex: "1 1 280px", minWidth: 0 }}>
              <h1 className="h1">{t("Real Talk")}</h1>
              <p style={{ fontSize: 14, color: "var(--ink-subtle)", maxWidth: 560 }}>
                {t("Eksigo listens to your side of a real conversation, then points out what to say better.")}
              </p>
            </div>
            {connected && page.setUp && !page.listening && (
              <button type="button" className="btn btn-primary" disabled={busy || !page.modelsReady} onClick={() => run(backend.startListening)}>
                <span className="sp-recdot" aria-hidden="true" />
                {t("Start listening")}
                {!page.shortcutTaken && <Kbd keys={SHORTCUT} />}
              </button>
            )}
          </div>

          {failed && (
            <div className="notice notice-error" role="alert">
              <Icon name="alert" size={14} />
              <span style={{ flexGrow: 1 }}>{t(failed)}</span>
              <button type="button" className="btn btn-sm" onClick={load}>
                {t("Try again")}
              </button>
            </div>
          )}
          {page.audioStuck && (
            <div className="notice notice-error" role="alert">
              <Icon name="alert" size={14} />
              {t("Some audio couldn't be deleted yet. Eksigo keeps trying.")}
            </div>
          )}
          {problem && (
            <div className="notice notice-error" role="alert">
              <Icon name="alert" size={14} />
              <span style={{ flexGrow: 1 }}>{problem}</span>
              <button type="button" className="btn btn-sm btn-ghost" aria-label={t("Close")} onClick={() => setProblem(null)}>
                <Icon name="x" size={12} />
              </button>
            </div>
          )}
          {connected && page.shortcutTaken && (
            <div className="notice">
              <Icon name="alert" size={14} />
              {t("Another app is using the shortcut. Start and stop with the button here or in Eksigo's menu-bar icon.")}
            </div>
          )}
          {connected && page.setUp && !page.modelsReady && (
            <div className="notice" role="status">
              {page.downloadError && !page.downloading ? (
                <>
                  <Icon name="alert" size={14} />
                  <span style={{ flexGrow: 1 }}>{t("The speech models couldn't be downloaded. Check your connection.")}</span>
                  <button type="button" className="btn btn-sm" onClick={() => run(backend.prepareRealTalk)}>
                    {t("Try again")}
                  </button>
                </>
              ) : (
                <>
                  <span className="spin spin-sm" aria-hidden="true" />
                  {t("Downloading the speech models. You can start listening once they're here.")}
                  {download && <span className="mono">{Math.round((download.received / download.total) * 100)}%</span>}
                </>
              )}
            </div>
          )}
          {page.listening && <ListeningBar now={page.listening} onPause={(p) => run(() => backend.pauseListening(p))} onStop={() => run(backend.stopListening)} busy={busy} />}

          {!connected && <NeedsChatGpt />}
          {firstTime && <FirstTime busy={busy} taken={page.shortcutTaken} onAllow={() => run(backend.allowMicrophone)} />}
          {page.conversations.length > 0 ? (
            <Conversations list={page.conversations} />
          ) : (
            connected && page.setUp && !page.listening && (
              <div className="empty">
                <p>{t("Your conversations appear here. Press the shortcut when you join a call, and again when you're done.")}</p>
              </div>
            )
          )}
        </section>
        <HowItWorks page={page} />
      </div>
    </Page>
  );
}

/** While it listens: what the menu-bar menu says, with its Pause and Stop. */
function ListeningBar({ now, busy, onPause, onStop }: { now: RealTalkNow; busy: boolean; onPause: (paused: boolean) => void; onStop: () => void }) {
  return (
    <div className="panel rt-live" role="status">
      <span className={now.paused ? "dot" : "sp-recdot"} aria-hidden="true" />
      <div style={{ display: "flex", flexDirection: "column", gap: 2, flexGrow: 1, minWidth: 0 }}>
        <b>{t(now.paused ? "Real Talk · paused" : "Real Talk · listening")}</b>
        <span className="muted" style={{ fontSize: 12 }}>
          {t("English so far: {n}", { n: length(now.englishMs) })} · {t("Stops by itself at 3 hours")}
        </span>
        {now.silent && !now.paused && <span style={{ fontSize: 12, color: "var(--semantic-error)" }}>{t("Check that the microphone is allowed for Eksigo and not muted.")}</span>}
      </div>
      <span className="mono rt-time">{clock(now.ms / 1000)}</span>
      <button type="button" className="btn btn-sm" disabled={busy} onClick={() => onPause(!now.paused)}>
        <Icon name={now.paused ? "play" : "pause"} size={11} />
        {t(now.paused ? "Resume" : "Pause")}
      </button>
      <button type="button" className="btn btn-sm btn-primary" disabled={busy} onClick={onStop}>
        {t("Stop")}
      </button>
    </div>
  );
}

function NeedsChatGpt() {
  const { waiting, error } = useAi();
  return (
    <div className="panel rt-intro">
      <Icon name="chat" size={16} stroke={1.8} />
      <h2 className="h2" style={{ fontSize: 17 }}>
        {t("Real Talk needs ChatGPT")}
      </h2>
      <p style={{ fontSize: 14, lineHeight: 1.6, color: "var(--ink-muted)" }}>
        {t(
          "Press one shortcut when you join a video call or a voice chat. Eksigo listens to your microphone, writes your English down on this computer, and ChatGPT points out mistakes, more natural ways to say things and your habits.",
        )}
      </p>
      <p style={{ fontSize: 13, lineHeight: 1.55, color: "var(--ink-subtle)" }}>{t("The audio is deleted once it's text. Only the text is sent.")}</p>
      <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
        {waiting ? (
          <>
            <span className="spin spin-sm" aria-hidden="true" />
            <span style={{ fontSize: 13 }}>{t("Finish connecting in your browser…")}</span>
            <button type="button" className="btn btn-sm btn-ghost" onClick={cancelConnect}>
              {t("Cancel")}
            </button>
          </>
        ) : (
          <button type="button" className="btn btn-primary" onClick={connectChatGpt}>
            {t("Connect ChatGPT")}
          </button>
        )}
      </div>
      {error && <p style={{ fontSize: 13, color: "var(--semantic-error)" }}>{t(error)}</p>}
    </div>
  );
}

/** Before the microphone is allowed: what happens, in three steps. */
function FirstTime({ busy, taken, onAllow }: { busy: boolean; taken: boolean; onAllow: () => void }) {
  const steps: [string, ReactNode][] = [
    [
      "Press the shortcut",
      <>
        {!taken && <Kbd keys={SHORTCUT} />} {t("starts and stops from any app. A red dot in the menu bar or tray shows it's listening.")}
      </>,
    ],
    ["Talk as you normally would", t("Only your microphone is heard, never the call's sound. Only your English is kept, and the audio is deleted.")],
    ["Read the feedback", t("The text goes to ChatGPT by itself when you stop. The feedback is here a few minutes later.")],
  ];
  return (
    <div className="panel rt-intro">
      <ol className="rt-steps">
        {steps.map(([title, text], i) => (
          <li key={title}>
            <span className="rt-n" aria-hidden="true">
              {i + 1}
            </span>
            <div>
              <b>{t(title)}</b>
              <p>{text}</p>
            </div>
          </li>
        ))}
      </ol>
      <div className="notice">
        <Icon name="headphones" size={14} />
        {t("Use headphones. On the speakers the microphone also hears the other person, and their words would be marked as yours.")}
      </div>
      <div>
        <button type="button" className="btn btn-primary" disabled={busy} onClick={onAllow}>
          {t("Allow the microphone")}
        </button>
      </div>
    </div>
  );
}

/** `hint`: in the list, say that its page explains what holds it up. */
function State({ c, hint = false }: { c: Conversation; hint?: boolean }) {
  if (c.state === "done") return <span className="tag">{t("Feedback ready")}</span>;
  if (c.state === "short") return <span className="tag sp-tag-dash">{t("Too little English")}</span>;
  if (c.state === "waiting")
    return (
      <span className="tag sp-tag-dash" title={c.error ? t(c.error) : undefined}>
        {t("Waiting for ChatGPT")}
      </span>
    );
  return (
    <span className="rt-busy" title={c.error ? t(c.error) : undefined}>
      <span>
        <span className="spin spin-xs" aria-hidden="true" />
        {t("Getting it ready")}
      </span>
      {hint && c.error && <span style={{ color: "var(--semantic-error)", fontSize: 12 }}>{t("Held up: open it to see why")}</span>}
      {c.state === "processing" && (
        <span>
          <span className="track" style={{ width: 72 }} aria-hidden="true">
            <span className="fill" style={{ display: "block", width: `${written(c)}%` }} />
          </span>
          <span className="mono">{written(c)}%</span>
        </span>
      )}
    </span>
  );
}

function Conversations({ list }: { list: Conversation[] }) {
  const navigate = useNavigate();
  return (
    <div className="panel rt-table" role="table" aria-label={t("Your conversations")}>
      <div className="th" role="row">
        <span role="columnheader">{t("Conversation")}</span>
        <span role="columnheader">{t("When")}</span>
        <span role="columnheader">{t("You spoke")}</span>
        <span role="columnheader">{t("State")}</span>
      </div>
      {list.map((c) => (
        <div
          key={c.id}
          className="tr"
          role="row"
          tabIndex={0}
          onClick={() => navigate(conversationPath(c.id))}
          onKeyDown={(e) => e.key === "Enter" && navigate(conversationPath(c.id))}
        >
          <b className="ell" role="cell">
            {named(c)}
          </b>
          <span role="cell">{when(c)}</span>
          <span role="cell" className="mono">
            {length(c.englishMs)}
          </span>
          <span role="cell">
            <State c={c} hint />
          </span>
        </div>
      ))}
    </div>
  );
}

function Prop({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div className="prop">
      {t(name)}
      <b>{children}</b>
    </div>
  );
}

function HowItWorks({ page }: { page: RealTalkPage }) {
  return (
    <aside className="insp" aria-label={t("How it works")}>
      <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
        <div className="eyebrow">{t("How it works")}</div>
        <Prop name="Shortcut">
          <Kbd keys={SHORTCUT} />
        </Prop>
        <Prop name="Listens to">{t("Your microphone")}</Prop>
        <Prop name="Audio">{t("Deleted after text")}</Prop>
        <Prop name="Kept">{t("Only your English")}</Prop>
        <Prop name="Sent to ChatGPT">{t("The text, by itself")}</Prop>
        <Prop name="Longest">{t("3 hours")}</Prop>
      </div>
      <p style={{ fontSize: 12, lineHeight: 1.55, color: "var(--ink-subtle)" }}>
        <Icon name="headphones" size={12} />{" "}
        {t("Use headphones. On the speakers the microphone also hears the other person, and their words would be marked as yours.")}
      </p>
      <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
        <div className="eyebrow">{t("This week")}</div>
        <Prop name="Conversations">
          <span className="mono">{page.weekConversations}</span>
        </Prop>
        <Prop name="English spoken">
          <span className="mono">{length(page.weekEnglishMs)}</span>
        </Prop>
      </div>
    </aside>
  );
}

// ---------------------------------------------------------------- one conversation (D28)

export function ConversationScreen() {
  return <ConversationPage key={useParams().id} />;
}

/** The feedback of the last reviewed conversation before this one, to set the numbers side by side. */
function useLastFeedback(c: ConversationDetail | null): RealTalkFeedback | null {
  const [last, setLast] = useState<RealTalkFeedback | null>(null);
  const [id, startedAt] = [c?.id, c?.startedAt];
  useEffect(() => {
    if (id === undefined || startedAt === undefined) return;
    backend
      .realTalk()
      .then(async (page) => {
        const before = page.conversations.find((x) => x.id !== id && x.state === "done" && x.startedAt < startedAt);
        setLast(before ? (await backend.conversation(before.id)).feedback : null);
      })
      .catch(() => setLast(null));
  }, [id, startedAt]);
  return last;
}

/** Where the audio is: only said to be deleted once none is left. */
function AudioLine({ c }: { c: ConversationDetail }) {
  const working = c.state === "listening" || c.state === "processing";
  const stuck = c.audioLeft && !working;
  return (
    <p role={stuck ? "alert" : undefined} style={{ fontSize: 12, lineHeight: 1.5, color: stuck ? "var(--semantic-error)" : "var(--ink-subtle)" }}>
      {!c.audioLeft
        ? t("The audio was deleted. The text stays on this computer.")
        : working
          ? t("The audio is still being processed, and is deleted as it's written down. The text stays on this computer.")
          : t("Some audio couldn't be deleted yet. Eksigo keeps trying.")}
    </p>
  );
}

function ConversationPage() {
  const id = Number(useParams().id);
  const navigate = useNavigate();
  const [lang] = useMeaningLanguage();
  const [c, setC] = useState<ConversationDetail | null>(null);
  const [confirm, setConfirm] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => {
    backend.conversation(id).then(setC, () => navigate("/real-talk", { replace: true }));
  }, [id, navigate]);
  useEffect(() => {
    load();
    return on("conversations", load);
  }, [load]);
  const last = useLastFeedback(c);
  const crumbs = [{ label: "Real Talk", to: "/real-talk" }, c ? named(c) : "…"];
  if (!c) return <Page crumbs={crumbs}>{null}</Page>;

  const f = c.feedback;
  const all = f ? [...f.grammar, ...f.natural] : [];
  const addAll = (list: RealTalkFix[]) => async () => {
    for (const g of list) await saveSaid(lang, c.id, g);
  };
  const remove = async () => {
    try {
      await backend.deleteConversation(c.id);
      navigate("/real-talk", { replace: true });
    } catch (e) {
      setError(String(e));
    }
  };
  const fixes = (list: RealTalkFix[]) => (
    <div className="panel">
      {list.map((g, i) => (
        <div key={i} className="sp-fbi">
          <div style={{ display: "flex", flexDirection: "column", gap: 4, minWidth: 0 }}>
            <div className="sp-said selectable">
              <Marked text={g.said} kind="said" />
            </div>
            <div className="sp-fix selectable">
              <span className="sp-arrow" aria-hidden="true">
                →
              </span>
              <Marked text={g.fix} kind="fix" />
            </div>
          </div>
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            {g.atMs !== null && (
              <span className="mono muted" style={{ fontSize: 12 }} title={t("When you said it")}>
                {clock(g.atMs / 1000)}
              </span>
            )}
            <AddWord label={g.phrase || unmarked(g.fix)} save={() => saveSaid(lang, c.id, g)} />
          </div>
          {g.why && <div className="sp-why selectable">{g.why}</div>}
        </div>
      ))}
    </div>
  );

  return (
    <Page crumbs={crumbs}>
      <div style={{ display: "flex", minHeight: "100%" }}>
        <section className="page" style={{ flexGrow: 1, minWidth: 0, gap: 22, paddingBottom: 32 }}>
          <div style={{ display: "flex", flexDirection: "column", gap: 6, minWidth: 0 }}>
            <div className="eyebrow">
              {when(c)} · {length(c.ms)} · {t("English: {n}", { n: length(c.englishMs) })}
              {f && ` · ${t("feedback from ChatGPT")}`}
            </div>
            <h1 className="h1">{named(c)}</h1>
          </div>

          {!f && c.state === "processing" && c.error && (
            <div className="notice notice-error" role="alert">
              <Icon name="alert" size={14} />
              <span style={{ flexGrow: 1 }}>{t(c.error)}</span>
              <button type="button" className="btn btn-sm" onClick={() => backend.retryRealTalk().catch((e) => setError(String(e)))}>
                {t("Try again")}
              </button>
            </div>
          )}

          {!f && (
            <div className="notice" role="status">
              <State c={c} />
              <span>
                {c.state === "short"
                  ? t("Under 30 seconds of English, so nothing was sent.")
                  : c.state === "waiting"
                    ? `${c.error ? `${t(c.error)} ` : ""}${t("The text is kept and sent when it can be.")}`
                    : t("The feedback appears here by itself.")}
              </span>
            </div>
          )}

          {f && (
            <>
              <div className="panel rt-summary">
                <p className="selectable" style={{ fontSize: 15, color: "var(--ink)" }}>
                  {f.summary}
                </p>
                {f.focus && (
                  <div>
                    <div className="eyebrow">{t("The one thing to work on")}</div>
                    <p className="selectable">{f.focus}</p>
                  </div>
                )}
                {f.sinceLast && (
                  <div>
                    <div className="eyebrow">{t("Since last time")}</div>
                    <p className="selectable">{f.sinceLast}</p>
                  </div>
                )}
              </div>

              <section className="sp-fb" aria-label={t("Grammar")}>
                <div className="sp-fbh">
                  <h2 className="h2">{t("Grammar")}</h2>
                  <span className="tag">{f.grammar.length}</span>
                </div>
                {f.grammar.length > 0 ? fixes(f.grammar) : <p style={{ fontSize: 13 }}>{t("No grammar mistakes found.")}</p>}
              </section>

              <section className="sp-fb" aria-label={t("More natural")}>
                <div className="sp-fbh">
                  <h2 className="h2">{t("More natural")}</h2>
                  <span className="tag">{f.natural.length}</span>
                  <span style={{ flexGrow: 1 }} />
                  {f.natural.length > 1 && <AddAll label={t("Add these {n} to My words", { n: f.natural.length })} save={addAll(f.natural)} />}
                </div>
                {f.natural.length > 0 ? fixes(f.natural) : <p style={{ fontSize: 13 }}>{t("Nothing sounded unnatural.")}</p>}
              </section>

              {f.habits.length > 0 && (
                <section className="sp-fb" aria-label={t("Your habits")}>
                  <div className="sp-fbh">
                    <h2 className="h2">{t("Your habits")}</h2>
                    <span className="tag">{f.habits.length}</span>
                  </div>
                  <div className="panel">
                    {f.habits.map((h) => (
                      <div key={h.word} className="rt-habit">
                        <b className="selectable">“{h.word}”</b>
                        <span className="muted">{t(h.opener ? "to start a sentence, {n} times" : "{n} times", { n: h.count })}</span>
                        <span className="rt-chips">
                          {h.alternatives.map((a) => (
                            <span key={a} className="tag selectable">
                              {a}
                            </span>
                          ))}
                        </span>
                        {h.note && <p className="selectable">{h.note}</p>}
                      </div>
                    ))}
                  </div>
                </section>
              )}

              {f.better.length > 0 && (
                <section className="sp-fb" aria-label={t("Said better")}>
                  <div className="sp-fbh">
                    <h2 className="h2">{t("Said better")}</h2>
                    <span className="tag">{f.better.length}</span>
                  </div>
                  <div className="panel">
                    {f.better.map((b, i) => (
                      <div key={i} className="sp-fbi">
                        <div style={{ display: "flex", flexDirection: "column", gap: 4, minWidth: 0 }}>
                          <div className="sp-said selectable">{b.said}</div>
                          <div className="sp-fix selectable">
                            <span className="sp-arrow" aria-hidden="true">
                              →
                            </span>
                            {b.better}
                          </div>
                        </div>
                      </div>
                    ))}
                  </div>
                </section>
              )}
            </>
          )}

          {c.utterances.length > 0 && (
            <details className="sp-said-all">
              <summary>{t("What you said: the whole text")}</summary>
              {c.utterances.map((u) => (
                <div key={u.startMs} className="rt-line">
                  <span className="mono muted">{clock(u.startMs / 1000)}</span>
                  <span className="selectable">{u.text}</span>
                </div>
              ))}
            </details>
          )}
        </section>
        <aside className="insp" aria-label={t("This conversation")}>
          {f && (
            <>
              <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                <Prop name="Grammar">
                  <span className="mono">{f.grammar.length}</span>
                </Prop>
                <Prop name="More natural">
                  <span className="mono">{f.natural.length}</span>
                </Prop>
                <Prop name="Your habits">
                  <span className="mono">{f.habits.length}</span>
                </Prop>
                <Prop name="Said better">
                  <span className="mono">{f.better.length}</span>
                </Prop>
              </div>
              {all.length > 0 && <AddAll label={t("Add all {n} to My words", { n: all.length })} save={addAll(all)} />}
              {last && (
                <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                  <div className="eyebrow">{t("Since your last conversation")}</div>
                  <Prop name="Grammar">
                    <span className="mono">
                      {last.grammar.length} → {f.grammar.length}
                    </span>
                  </Prop>
                  <Prop name="More natural">
                    <span className="mono">
                      {last.natural.length} → {f.natural.length}
                    </span>
                  </Prop>
                </div>
              )}
            </>
          )}
          <div style={{ flexGrow: 1 }} />
          <AudioLine c={c} />
          {confirm ? (
            <div role="alertdialog" aria-label={t("Delete this conversation")} style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              <p style={{ fontSize: 13 }}>{t("Its text and feedback are removed. Words you added stay in My words.")}</p>
              <div style={{ display: "flex", gap: 8 }}>
                <button type="button" className="btn btn-sm danger" onClick={remove} autoFocus>
                  {t("Delete")}
                </button>
                <button type="button" className="btn btn-sm btn-ghost" onClick={() => setConfirm(false)}>
                  {t("Cancel")}
                </button>
              </div>
            </div>
          ) : (
            <button type="button" className="btn btn-sm btn-ghost" onClick={() => setConfirm(true)}>
              {t("Delete this conversation")}
            </button>
          )}
          {error && <p style={{ fontSize: 12, color: "var(--semantic-error)" }}>{error}</p>}
        </aside>
      </div>
    </Page>
  );
}
