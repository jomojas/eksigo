// Speak (DESIGN.md section 2, "Speak: retell what you heard"; designs D21–D25). The learner retells an episode out
// loud, part by part: the parts list (D21), one part with its suggested expressions (D22), recording (D23),
// listening back before submitting (D24) and the feedback (D25). It needs AI; without it, the page says what
// Speak does and how to set it up. The recording stays on this computer: only its text is sent.

import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useLocation, useNavigate, useParams } from "react-router";
import { AiProblemLine, AiWayOut } from "../components/Ask";
import { Icon } from "../components/Icon";
import { MissingFile } from "../components/MissingFile";
import { Kbd, Page } from "../components/Shell";
import { SetUpAi } from "../components/SetUpAi";
import { limitOver, problemText, useAi } from "../lib/ai";
import {
  aiProblem,
  backend,
  on,
  type AiProblem,
  type Item,
  type RecordingStatus,
  type Show,
  type SpeakExpression,
  type SpeakFix,
  type SpeakPart,
  type SpeakParts,
  type SpeakTry,
  type TranscriptStatus,
} from "../lib/backend";
import { dictationPath } from "../lib/dictation";
import { useLibraryChanged } from "../lib/downloads";
import { clock, practised, whenDay } from "../lib/format";
import { t, tn } from "../lib/i18n";
import { isMac } from "../lib/platform";
import { usePlayer } from "../lib/playback";
import { GOOD_LENGTH_MS, marks, saveExpression, saveNative, speakPartPath, speakPath, speakTryPath, unmarked } from "../lib/speak";
import { isBusy, transcribed, useTranscript } from "../lib/transcripts";
import { useMeaningLanguage } from "../lib/words";
import { listenPath } from "./Listen";

/** Typing in a field, or a key with a modifier: not a page shortcut. */
const notForPage = (e: KeyboardEvent) => !!(e.target as HTMLElement | null)?.closest?.("input, textarea") || e.metaKey || e.ctrlKey || e.altKey;

/** Runs `handler` for keys on the page, always the latest one. */
function usePageKeys(handler: (e: KeyboardEvent) => boolean | void) {
  const ref = useRef(handler);
  ref.current = handler;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (notForPage(e)) return;
      // A button or link reached with the keyboard does its own thing: Enter on Discard must never submit.
      if ((e.key === "Enter" || e.key === " ") && (e.target as HTMLElement | null)?.closest?.("button:focus-visible, a:focus-visible")) return;
      if (ref.current(e)) e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

/** The Library item and its show, for the breadcrumb; back to the Library when it's gone. */
function useItem(itemId: number) {
  const navigate = useNavigate();
  const [item, setItem] = useState<Item | null>(null);
  const [show, setShow] = useState<Show | null>(null);
  const load = useCallback(async () => {
    try {
      const it = await backend.item(itemId);
      setItem(it);
      if (it.episodeId) setShow((await backend.getEpisode(it.episodeId)).show);
    } catch {
      navigate("/library", { replace: true });
    }
  }, [itemId, navigate]);
  useEffect(() => {
    load();
  }, [load]);
  useLibraryChanged(load);
  return { item, show };
}

function crumbsFor(itemId: number, item: Item | null, show: Show | null, rest: (string | { label: string; to: string })[]) {
  return [
    { label: "Library", to: "/library" },
    ...(show ? [{ label: show.title, to: `/podcasts/show/${show.id}` }] : []),
    { label: item?.title ?? "…", to: `/library/${itemId}` },
    ...rest,
  ];
}

const span = (p: SpeakPart) => `${clock(p.startMs / 1000)} – ${clock(p.endMs / 1000)}`;
const minutes = (p: SpeakPart) => t("{n} min", { n: Math.max(1, Math.round((p.endMs - p.startMs) / 60_000)) });

function listened(p: SpeakPart): string {
  if (p.heard === "dictation") return t("In dictation, {when}", { when: whenDay(p.heardAt).toLowerCase() });
  if (p.heard === "listen") return t("In Listen");
  return t("Not heard yet");
}

function triesLabel(p: SpeakPart): ReactNode {
  if (p.unsent) return t("Not submitted");
  if (p.tries === 0) return <span className="muted">{t("Not tried")}</span>;
  return `${tn(p.tries, "1 try", "{n} tries")} · ${whenDay(p.lastTryAt).toLowerCase()}`;
}

/** Speak needs AI: what it does, and the way to set it up. */
function NeedsAi() {
  return (
    <div className="panel" style={{ padding: 28, display: "flex", flexDirection: "column", gap: 14, maxWidth: 640 }}>
      <div style={{ color: "var(--ink)" }}>
        <Icon name="podcasts" size={16} stroke={1.8} />
      </div>
      <h2 className="h2" style={{ fontSize: 17 }}>
        {t("Speak needs AI")}
      </h2>
      <p style={{ fontSize: 14, lineHeight: 1.6, color: "var(--ink-muted)" }}>
        {t(
          "You retell the episode out loud, part by part. AI splits the episode by topic, suggests expressions to use, and marks each recording: grammar, more natural ways to say things, and a revised version of what you said.",
        )}
      </p>
      <p style={{ fontSize: 13, lineHeight: 1.55, color: "var(--ink-subtle)" }}>{t("Your recording stays on this computer. Only its text is sent.")}</p>
      <SetUpAi />
    </div>
  );
}

// ---------------------------------------------------------------- the parts (D21)

export function SpeakScreen() {
  return <SpeakParts key={useParams().itemId} />;
}

function SpeakParts() {
  const itemId = Number(useParams().itemId);
  const navigate = useNavigate();
  const { item, show } = useItem(itemId);
  const { status: ai } = useAi();
  const using = !!ai?.using;

  const [initial, setInitial] = useState<TranscriptStatus | null>(null);
  useEffect(() => {
    backend.transcriptStatus(itemId).then(setInitial, () => {});
  }, [itemId]);
  const transcript = useTranscript(itemId, initial);
  // No transcript yet: start it, as Listen and dictation do.
  const asked = useRef(false);
  useEffect(() => {
    if (item?.state === "ready" && transcript?.state === "none" && !asked.current) {
      asked.current = true;
      backend.transcribe(itemId);
    }
  }, [item?.state, transcript?.state, itemId]);

  const [page, setPage] = useState<SpeakParts | null>(null);
  const [problem, setProblem] = useState<AiProblem | null>(null);
  const [again, setAgain] = useState(0);
  useEffect(() => {
    backend.speakParts(itemId).then(setPage, () => {});
  }, [itemId]);
  // Split once the whole transcript is ready (and kept: this asks the AI only the first time).
  const done = transcript?.state === "done";
  const needSplit = !!page && page.parts.length === 0 && done && using;
  useEffect(() => {
    if (!needSplit) return;
    let live = true;
    setProblem(null);
    backend.speakSplit(itemId).then(
      (p) => live && setPage(p),
      (e) => live && setProblem(aiProblem(e)),
    );
    return () => {
      live = false;
    };
  }, [needSplit, itemId, again]);

  const parts = page?.parts ?? [];
  // The part to carry on with: the first heard and not tried, else the first not tried.
  const next = useMemo(() => {
    const i = parts.findIndex((p) => p.tries === 0 && p.heard);
    if (i >= 0) return i;
    const j = parts.findIndex((p) => p.tries === 0);
    return j >= 0 ? j : 0;
  }, [parts]);
  const [sel, setSel] = useState<number | null>(null);
  const on = sel ?? next;
  const cur = parts[on];
  const open = (i: number) => parts[i] && navigate(speakPartPath(itemId, parts[i].part));
  const listenAgain = (p: SpeakPart | undefined) => p && navigate(listenPath(itemId), { state: { at: p.startMs } });

  usePageKeys((e) => {
    if (parts.length === 0) return;
    if (e.key === "ArrowDown") setSel(Math.min(parts.length - 1, on + 1));
    else if (e.key === "ArrowUp") setSel(Math.max(0, on - 1));
    else if (e.key === "Enter") open(on);
    else if (e.key.toLowerCase() === "l") listenAgain(cur);
    else return false;
    return true;
  });

  const actions = (
    <>
      <button type="button" className="btn btn-sm" onClick={() => navigate(listenPath(itemId))}>
        {t("Listen")}
      </button>
      <button type="button" className="btn btn-sm" onClick={() => navigate(dictationPath(itemId))}>
        {t("Dictate")}
      </button>
    </>
  );
  const keys: [string, string][] = parts.length > 0 ? [["↑ ↓", "Part"], ["Enter", "Open"], ["L", "Listen again"]] : [];

  return (
    <Page crumbs={crumbsFor(itemId, item, show, ["Speak"])} keys={keys} actions={actions}>
      <div style={{ display: "flex", minHeight: "100%" }}>
        <section className="page" style={{ flexGrow: 1, minWidth: 0, gap: 18 }}>
          <div style={{ display: "flex", alignItems: "flex-end", gap: 16 }}>
            <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
              <h1 className="h1">{t("Speak")}</h1>
              <p style={{ fontSize: 13, lineHeight: 1.5, color: "var(--ink-subtle)", maxWidth: 560 }}>
                {t("Retell each part in your own words, using the expressions suggested for it. AI marks your recording and shows how a native speaker would say it.")}
              </p>
            </div>
            <span style={{ flexGrow: 1 }} />
            {using && parts.length > 0 && (
              <button type="button" className="btn btn-primary" onClick={() => open(next)}>
                {t("Continue with part {n}", { n: next + 1 })} <Kbd keys="Enter" />
              </button>
            )}
          </div>

          {item?.state === "missing" && <MissingFile item={item} onRemoved={() => navigate("/library")} />}
          {item && item.state !== "ready" && item.state !== "missing" && <div className="notice">{t("This episode isn’t downloaded. Download it on its page first.")}</div>}

          {ai !== undefined && !using && <NeedsAi />}

          {using && page && parts.length === 0 && (
            <div className="panel" style={{ overflow: "hidden" }}>
              <div style={{ display: "flex", alignItems: "center", gap: 12, padding: 16, borderBottom: "1px solid var(--hairline)" }}>
                {!problem && <span className="spin" aria-hidden="true" />}
                <div style={{ display: "flex", flexDirection: "column", gap: 4, flexGrow: 1 }} role="status">
                  <b style={{ fontWeight: 500, color: "var(--ink)", fontSize: 14 }}>{t("Getting the episode ready…")}</b>
                  <span style={{ fontSize: 12, color: "var(--ink-subtle)" }}>
                    {done
                      ? t("AI is splitting it into parts by topic. This happens once.")
                      : transcript?.state === "failed"
                        ? t(transcript.error ?? "Transcription failed.")
                        : isBusy(transcript?.state) && transcript?.durationMs
                          ? t("Transcribing: {a} of {b}. AI splits it into parts by topic once the whole transcript is ready.", {
                              a: clock(transcript.doneMs / 1000),
                              b: clock(transcript.durationMs / 1000),
                            })
                          : t("AI splits it into parts by topic once the whole transcript is ready.")}
                  </span>
                  {problem && (
                    <div style={{ marginTop: 6 }}>
                      <AiProblemLine problem={problem} onRetry={() => setAgain((n) => n + 1)} />
                    </div>
                  )}
                </div>
                {transcript?.state === "failed" && (
                  <button type="button" className="btn btn-sm" onClick={() => backend.transcribe(itemId)}>
                    {t("Try again")}
                  </button>
                )}
              </div>
              {isBusy(transcript?.state) && (
                <div style={{ padding: "10px 16px", borderBottom: "1px solid var(--hairline)" }}>
                  <span className="track" style={{ display: "block", width: 240 }}>
                    <span className="fill" style={{ display: "block", width: `${Math.round(transcribed(transcript) * 100)}%` }} />
                  </span>
                </div>
              )}
              <div className="sp-ptable" aria-hidden="true">
                {[62, 48, 70, 40].map((w, i) => (
                  <div key={i} className="tr">
                    <span className="mono" style={{ fontSize: 12, color: "var(--ink-tertiary)" }}>
                      {i + 1}
                    </span>
                    <span style={{ display: "block", height: 10, width: `${w}%`, borderRadius: 9999, background: "var(--surface-3)" }} />
                  </div>
                ))}
              </div>
            </div>
          )}

          {using && parts.length > 0 && (
            <>
              <div className="panel" style={{ overflow: "hidden" }}>
                <div className="sp-ptable" role="list" aria-label={t("Parts")}>
                  <div className="th">
                    <span>#</span>
                    <span>{t("Part, by topic")}</span>
                    <span>{t("Time")}</span>
                    <span>{t("Length")}</span>
                    <span>{t("Listened")}</span>
                    <span>{t("Your tries")}</span>
                  </div>
                  {parts.map((p, i) => (
                    <div
                      key={p.part}
                      role="listitem"
                      className={i === on ? "tr tr-on" : "tr"}
                      tabIndex={0}
                      onClick={() => (i === on ? open(i) : setSel(i))}
                      onDoubleClick={() => open(i)}
                      onKeyDown={(e) => e.key === "Enter" && open(i)}
                      style={{ cursor: "pointer" }}
                    >
                      <span className="mono" style={{ fontSize: 12, color: "var(--ink-tertiary)" }}>
                        {i + 1}
                      </span>
                      <span className="t ell">{p.title}</span>
                      <span className="mono" style={{ fontSize: 12 }}>
                        {span(p)}
                      </span>
                      <span className="mono" style={{ fontSize: 12 }}>
                        {minutes(p)}
                      </span>
                      <span>
                        {p.heard ? (
                          <span className="tag">
                            <span className="dot dot-ok" aria-hidden="true" />
                            {t("Heard")}
                          </span>
                        ) : (
                          <span className="tag sp-tag-dash">{t("Not heard yet")}</span>
                        )}
                      </span>
                      <span style={{ fontSize: 12 }}>{triesLabel(p)}</span>
                    </div>
                  ))}
                </div>
              </div>
              <p style={{ fontSize: 12, color: "var(--ink-subtle)" }}>
                {t("Split by AI when you first opened Speak, and kept.")}
                {page && page.adsMs.length > 0 && ` ${tn(page.adsMs.length, "The ad at {time} that you marked in dictation is left out.", "The {n} ads you marked in dictation are left out.", { time: clock(page.adsMs[0] / 1000) })}`}
              </p>
            </>
          )}
        </section>

        <aside className="insp" aria-label={cur ? t("Part {n}", { n: on + 1 }) : t("Speak")}>
          {using && cur ? (
            <>
              <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                <div className="eyebrow">
                  {t("Part {n}", { n: on + 1 })} · {span(cur)}
                </div>
                <div className="h2" style={{ fontSize: 17 }}>
                  {cur.title}
                </div>
              </div>
              <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                <div className="prop">
                  {t("Listened")}
                  <b>{listened(cur)}</b>
                </div>
                <div className="prop">
                  {t("Expressions")}
                  <b className="mono">{cur.expressions || "—"}</b>
                </div>
                <div className="prop">
                  {t("Your tries")}
                  <b>{cur.unsent ? t("Not submitted") : cur.tries === 0 ? t("None yet") : tn(cur.tries, "1 try", "{n} tries")}</b>
                </div>
              </div>
              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <button type="button" className="btn btn-primary" onClick={() => open(on)}>
                  {t("Open part {n}", { n: on + 1 })}
                </button>
                <button type="button" className="btn" onClick={() => listenAgain(cur)}>
                  <Icon name="headphones" size={14} />
                  {t("Listen to this part again")}
                </button>
              </div>
            </>
          ) : (
            <p style={{ fontSize: 13, lineHeight: 1.5 }}>
              {t("Each part is about one topic, ten minutes or more. Listen to it, then retell it out loud; AI marks what you said.")}
            </p>
          )}
          <div style={{ flexGrow: 1 }} />
          <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <div className="prop">
              {t("Spoken this episode")}
              <b className="mono">{practised(page?.spokenSeconds ?? 0)}</b>
            </div>
            <div className="prop">
              {t("Spoken today")}
              <b className="mono">{practised(page?.spokenToday ?? 0)}</b>
            </div>
          </div>
        </aside>
      </div>
    </Page>
  );
}

// ---------------------------------------------------------------- one part: prepare, record, check, feedback

export function SpeakPartScreen() {
  const p = useParams();
  return <SpeakPart key={`${p.itemId}-${p.part}-${p.tryId ?? ""}`} />;
}

function SpeakPart() {
  const params = useParams();
  const itemId = Number(params.itemId);
  const partNo = Number(params.part);
  const tryId = params.tryId ? Number(params.tryId) : null;
  const navigate = useNavigate();
  const location = useLocation();
  const recordNow = !!(location.state as { record?: boolean } | null)?.record;
  const { item, show } = useItem(itemId);
  const { status: ai } = useAi();
  const using = !!ai?.using;
  const [lang] = useMeaningLanguage();

  const [page, setPage] = useState<SpeakParts | null>(null);
  useEffect(() => {
    backend.speakParts(itemId).then(setPage, () => {});
  }, [itemId]);
  const part = page?.parts.find((x) => x.part === partNo) ?? null;
  const total = page?.parts.length ?? 0;

  const [tries, setTries] = useState<SpeakTry[]>([]);
  const loadTries = useCallback(() => backend.speakTries(itemId, partNo).then(setTries, () => {}), [itemId, partNo]);
  useEffect(() => {
    loadTries();
  }, [loadTries]);

  // The suggested expressions: asked for when the part is first opened, then kept.
  const [expressions, setExpressions] = useState<SpeakExpression[] | null>(null);
  const [exProblem, setExProblem] = useState<AiProblem | null>(null);
  const [exAgain, setExAgain] = useState(0);
  useEffect(() => {
    if (!using) return;
    let live = true;
    setExpressions(null);
    setExProblem(null);
    backend.speakExpressions(lang, itemId, partNo).then(
      (list) => live && setExpressions(list),
      (e) => live && setExProblem(aiProblem(e)),
    );
    return () => {
      live = false;
    };
  }, [using, lang, itemId, partNo, exAgain]);
  const loadingExpressions = expressions === null && exProblem === null;

  // The try shown (listen back or feedback), from the address.
  const [shown, setShown] = useState<SpeakTry | null>(null);
  const [tryError, setTryError] = useState<string | null>(null);
  useEffect(() => {
    if (tryId === null) return;
    backend.speakTry(tryId).then(setShown, (e) => setTryError(String(e)));
  }, [tryId]);

  // Recording.
  const [recording, setRecording] = useState(false);
  const [starting, setStarting] = useState(false);
  const [recError, setRecError] = useState<string | null>(null);
  const mountedRef = useRef(true);
  const startingRef = useRef(false);
  const recordingRef = useRef(false);
  recordingRef.current = recording;
  const start = useCallback(async () => {
    if (loadingExpressions || startingRef.current || recordingRef.current) return;
    startingRef.current = true;
    setStarting(true);
    setRecError(null);
    try {
      await backend.recordStart(itemId, partNo, expressions);
      if (!mountedRef.current) {
        backend.recordCancel();
        return;
      }
      recordingRef.current = true;
      setRecording(true);
    } catch (e) {
      if (mountedRef.current) setRecError(String(e));
    } finally {
      startingRef.current = false;
      if (mountedRef.current) setStarting(false);
    }
  }, [itemId, partNo, expressions, loadingExpressions]);
  const startedOnOpen = useRef(false);
  useEffect(() => {
    if (recordNow && !loadingExpressions && !startedOnOpen.current && tryId === null) {
      startedOnOpen.current = true;
      navigate(location.pathname, { replace: true, state: null });
      start();
    }
  }, [recordNow, loadingExpressions, tryId, start, navigate, location.pathname]);
  // Leaving the page while recording keeps it as a try that isn't submitted yet.
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (recordingRef.current) backend.recordStop().catch(() => {}); // too short: nothing to keep
    };
  }, []);
  const finished = (tr: SpeakTry) => {
    recordingRef.current = false;
    if (!mountedRef.current) return;
    setRecording(false);
    navigate(speakTryPath(itemId, partNo, tr.id), { replace: true });
  };
  const recordFailed = (message: string) => {
    recordingRef.current = false;
    if (!mountedRef.current) return;
    setRecording(false);
    setRecError(message);
  };
  // The window was closed while recording: the page is there again when the window is opened.
  const closed = useRef((_: { kept: SpeakTry | null; error: string | null }) => {});
  closed.current = ({ kept, error }) => (kept ? finished(kept) : recordFailed(error ?? ""));
  useEffect(() => on("recording-finished", (r) => closed.current(r)), []);

  const title = part?.title ?? "…";
  const partCrumb = t("Part {n}", { n: partNo + 1 });
  const view: "prepare" | "recording" | "check" | "feedback" = recording ? "recording" : tryId === null ? "prepare" : shown?.state === "done" ? "feedback" : "check";
  const crumbs = crumbsFor(itemId, item, show, [{ label: "Speak", to: speakPath(itemId) }, view === "feedback" ? `${partCrumb} · ${t("feedback")}` : partCrumb]);
  const recordAgain = () => navigate(speakPartPath(itemId, partNo), { state: { record: true } });

  if (ai !== undefined && !using && view !== "recording") {
    return (
      <Page crumbs={crumbs}>
        <div className="page">
          <NeedsAi />
        </div>
      </Page>
    );
  }

  if (view === "recording")
    return <Recording crumbs={crumbs} partNo={partNo} total={total} title={title} expressions={expressions} onFinished={finished} onFailed={recordFailed} />;

  if (tryId !== null) {
    if (tryError)
      return (
        <Page crumbs={crumbs}>
          <div className="page">
            <div className="notice notice-error" role="alert">
              <span style={{ flexGrow: 1 }}>{t(tryError)}</span>
              <button type="button" className="btn btn-sm" onClick={() => navigate(speakPartPath(itemId, partNo))}>
                {t("Back to the part")}
              </button>
            </div>
          </div>
        </Page>
      );
    if (!shown || !part) return <Page crumbs={crumbs}>{null}</Page>;
    const tryExpressions = shown.expressions ?? expressions ?? [];
    if (view === "check")
      return (
        <Check
          crumbs={crumbs}
          part={part}
          total={total}
          tr={shown}
          lang={lang}
          expressions={tryExpressions}
          onChanged={(tr) => {
            setShown(tr);
            loadTries();
          }}
          onDiscarded={recordAgain}
          onLater={() => navigate(speakPartPath(itemId, partNo))}
        />
      );
    return (
      <Feedback
        crumbs={crumbs}
        itemId={itemId}
        part={part}
        total={total}
        tr={shown}
        tries={tries}
        lang={lang}
        expressions={tryExpressions}
        onRecordAgain={recordAgain}
        onNext={partNo + 1 < total ? () => navigate(speakPartPath(itemId, partNo + 1)) : null}
        onOpenTry={(id) => navigate(speakTryPath(itemId, partNo, id))}
      />
    );
  }

  return (
    <Prepare
      crumbs={crumbs}
      itemId={itemId}
      path={item?.state === "ready" ? item.path : null}
      part={part}
      total={total}
      lang={lang}
      expressions={expressions}
      problem={exProblem}
      onRetry={() => setExAgain((n) => n + 1)}
      tries={tries}
      waiting={loadingExpressions || starting}
      recError={recError}
      onRecord={start}
      onListen={() => part && navigate(listenPath(itemId), { state: { at: part.startMs } })}
      onBack={() => navigate(speakPath(itemId))}
      onOpenTry={(id) => navigate(speakTryPath(itemId, partNo, id))}
    />
  );
}

type Crumbs = (string | { label: string; to: string })[];

/** + to add one expression to My words, ✓ once it's there. */
export function AddWord({ label, save }: { label: string; save: () => Promise<unknown> }) {
  const [st, setSt] = useState<"idle" | "busy" | "done" | "failed">("idle");
  return (
    <button
      type="button"
      className="btn btn-sm btn-ghost"
      style={{ width: 28, padding: 0 }}
      disabled={st === "busy" || st === "done"}
      aria-label={st === "done" ? t("In My words") : t("Add “{text}” to My words", { text: label })}
      title={st === "done" ? t("In My words") : st === "failed" ? t("Couldn't add it. Try again.") : t("Add to My words")}
      onClick={async () => {
        setSt("busy");
        try {
          await save();
          setSt("done");
        } catch {
          setSt("failed");
        }
      }}
    >
      <Icon name={st === "done" ? "check" : "plus"} size={13} stroke={1.8} />
    </button>
  );
}

// ---------- D22: before recording

function Prepare({
  crumbs,
  itemId,
  path,
  part,
  total,
  lang,
  expressions,
  problem,
  onRetry,
  tries,
  waiting,
  recError,
  onRecord,
  onListen,
  onBack,
  onOpenTry,
}: {
  crumbs: Crumbs;
  itemId: number;
  path: string | null;
  part: SpeakPart | null;
  total: number;
  lang: string;
  expressions: SpeakExpression[] | null;
  problem: AiProblem | null;
  onRetry: () => void;
  tries: SpeakTry[];
  waiting: boolean;
  recError: string | null;
  onRecord: () => void;
  onListen: () => void;
  onBack: () => void;
  onOpenTry: (id: number) => void;
}) {
  const player = usePlayer(path);
  const [playing, setPlaying] = useState<string | null>(null);
  usePageKeys((e) => {
    const k = e.key.toLowerCase();
    if (k === "r") {
      if (!waiting) onRecord();
    } else if (k === "l") onListen();
    else if (e.key === "Escape") onBack();
    else return false;
    return true;
  });
  // After closing the window or quitting while recording, the learner comes back here and looks for the recording.
  const unsent = tries[0] && tries[0].state !== "done" ? tries[0] : null;
  const fromEpisode = expressions?.filter((e) => e.fromEpisode).length ?? 0;
  const natural = (expressions?.length ?? 0) - fromEpisode;
  const half = Math.ceil((expressions?.length ?? 0) / 2);
  const columns = expressions ? [expressions.slice(0, half), expressions.slice(half)] : [];
  const actions = (
    <button type="button" className="btn btn-sm btn-ghost" onClick={onBack}>
      {t("All parts")}
    </button>
  );
  return (
    <Page crumbs={crumbs} keys={[["R", "Record"], ["L", "Listen again"], ["Esc", "Back to parts"]]} actions={actions}>
      <div style={{ display: "flex", minHeight: "100%" }}>
        <section className="page" style={{ flexGrow: 1, minWidth: 0, gap: 16 }}>
          <div style={{ display: "flex", alignItems: "flex-end", gap: 16 }}>
            <div style={{ display: "flex", flexDirection: "column", gap: 6, minWidth: 0 }}>
              {part && (
                <div className="eyebrow">
                  {t("Part {n} of {total}", { n: part.part + 1, total })} · {span(part)} · {minutes(part)}
                </div>
              )}
              <h1 className="h1">{part?.title ?? "…"}</h1>
            </div>
            <span style={{ flexGrow: 1 }} />
            <button type="button" className="btn" onClick={onListen} style={{ flexShrink: 0 }}>
              <Icon name="headphones" size={14} />
              {t("Listen to this part again")} <Kbd keys="L" />
            </button>
          </div>
          {unsent && (
            <div className="notice" role="status">
              <span style={{ flexGrow: 1, color: "var(--ink)" }}>{t("You have a recording you haven't submitted.")}</span>
              <span className="mono" style={{ fontSize: 12, whiteSpace: "nowrap" }}>
                {whenDay(unsent.recordedAt).toLowerCase()} · {clock(unsent.ms / 1000)}
              </span>
              <button type="button" className="btn btn-sm" onClick={() => onOpenTry(unsent.id)}>
                {t("Open the recording")}
              </button>
            </div>
          )}
          <div style={{ display: "flex", alignItems: "center", gap: 12, flexWrap: "wrap" }}>
            <h2 className="eyebrow">{t("Try to use these when you retell it")}</h2>
            {expressions && (
              <span style={{ fontSize: 12, color: "var(--ink-subtle)" }}>
                {natural > 0
                  ? t("{a} from the episode, {b} more a native speaker would use.", { a: fromEpisode, b: natural })
                  : t("{a} from the episode.", { a: fromEpisode })}
              </span>
            )}
          </div>
          <div className="panel" style={{ overflow: "hidden" }}>
            {problem ? (
              <div style={{ padding: 16 }}>
                <AiProblemLine problem={problem} onRetry={onRetry} />
              </div>
            ) : !expressions ? (
              <div role="status" style={{ padding: 16, display: "flex", flexDirection: "column", gap: 12 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 10, fontSize: 13, color: "var(--ink-muted)" }}>
                  <span className="spin" aria-hidden="true" />
                  {t("AI is picking expressions for this part…")}
                </div>
                <div className="skel" style={{ width: "70%" }} />
                <div className="skel" style={{ width: "55%" }} />
                <div className="skel" style={{ width: "62%" }} />
              </div>
            ) : (
              <div className="sp-exps">
                {columns.map((col, c) => (
                  <div key={c}>
                    {col.map((e) => (
                      <div key={e.text} className="sp-exp">
                        <div style={{ display: "flex", alignItems: "baseline", gap: 10, flexWrap: "wrap", minWidth: 0 }}>
                          <span className="sp-exp-w selectable">{e.text}</span>
                          <span className="sp-exp-m">{e.meaning}</span>
                        </div>
                        <div style={{ display: "flex", gap: 2 }}>
                          {e.fromEpisode && path && (
                            <button
                              type="button"
                              className="btn btn-sm btn-ghost"
                              aria-label={t("Play “{text}” as said", { text: e.text })}
                              onClick={() => {
                                if (player.playing && playing === e.text) return player.stop();
                                setPlaying(e.text);
                                player.play(e.startMs, e.endMs, 1);
                              }}
                            >
                              <Icon name={player.playing && playing === e.text ? "pause" : "play"} size={11} />
                              {t("As said")}
                            </button>
                          )}
                          {part && <AddWord label={e.text} save={() => saveExpression(lang, itemId, part, e)} />}
                        </div>
                        {e.sentence && <div className="sp-exp-s selectable">{highlight(e.sentence, e.text)}</div>}
                        <div style={{ gridColumn: "1 / -1" }}>
                          <span className="sp-src">
                            <Icon name={e.fromEpisode ? "headphones" : "chat"} size={11} />
                            {t(e.fromEpisode ? "From the episode" : "Also natural")}
                          </span>
                        </div>
                      </div>
                    ))}
                  </div>
                ))}
              </div>
            )}
          </div>
        </section>
        <aside className="insp" aria-label={t("Record")}>
          <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
            <div className="eyebrow">{t("Your turn")}</div>
            <p style={{ fontSize: 14, lineHeight: 1.6, color: "var(--ink-muted)" }}>
              {t("Tell what this part was about, in your own words. There’s no time limit: take as long as you need.")}
            </p>
          </div>
          <button type="button" className="btn btn-primary" style={{ height: 44, fontSize: 14 }} disabled={waiting} onClick={onRecord}>
            {waiting ? <span className="spin spin-sm" aria-hidden="true" /> : <span className="sp-recdot" aria-hidden="true" />}
            {t("Start recording")} {!waiting && <Kbd keys="R" />}
          </button>
          {recError && (
            <p role="alert" style={{ fontSize: 13, lineHeight: 1.5, color: "var(--semantic-error)" }}>
              {t(recError)}
            </p>
          )}
          <p style={{ fontSize: 12, lineHeight: 1.5, color: "var(--ink-subtle)" }}>
            {t("The expressions stay on screen while you speak. You listen to your recording before anything is sent.")}
          </p>
          <div style={{ flexGrow: 1 }} />
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            <div className="eyebrow">{t("Earlier tries")}</div>
            {tries.length === 0 ? (
              <p style={{ fontSize: 13, color: "var(--ink-subtle)" }}>{t("None yet for this part.")}</p>
            ) : (
              <TryList tries={tries} onOpen={onOpenTry} />
            )}
          </div>
          {part && (
            <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
              <div className="prop">
                {t("Listened")}
                <b>{listened(part)}</b>
              </div>
            </div>
          )}
        </aside>
      </div>
    </Page>
  );
}

/** The expression's words in bold in its sentence, when they're found there. */
function highlight(sentence: string, text: string): ReactNode {
  const words = text.replace(/[()…]/g, " ").trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return sentence;
  const esc = (w: string) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const pattern = new RegExp(`(${words.map((w, i) => (i === words.length - 1 ? `${esc(w)}\\w*` : `${esc(w.length > 3 ? w.slice(0, -1) : w)}\\w*`)).join("\\W+")})`, "i");
  const m = pattern.exec(sentence);
  if (!m) return sentence;
  return (
    <>
      {sentence.slice(0, m.index)}
      <b>{m[0]}</b>
      {sentence.slice(m.index + m[0].length)}
    </>
  );
}

function tryState(tr: SpeakTry): string {
  if (tr.state === "recorded") return t("Not submitted");
  if (tr.state === "written") return t("Submit later");
  return clock(tr.ms / 1000);
}

function TryList({ tries, current, onOpen }: { tries: SpeakTry[]; current?: number; onOpen: (id: number) => void }) {
  return (
    <div className="sp-mini" style={{ margin: "0 -10px" }}>
      {tries.map((tr) => (
        <button key={tr.id} type="button" className={tr.id === current ? "sp-mini-on" : undefined} onClick={() => onOpen(tr.id)}>
          <span>{t("Try {n}", { n: tr.n })}</span>
          <span className="m">
            {whenDay(tr.recordedAt).toLowerCase()} · {tryState(tr)}
          </span>
        </button>
      ))}
    </div>
  );
}

// ---------- D23: recording

/** How many bars the live picture of the voice has. */
const LIVE_BARS = 72;

function Recording({
  crumbs,
  partNo,
  total,
  title,
  expressions,
  onFinished,
  onFailed,
}: {
  crumbs: Crumbs;
  partNo: number;
  total: number;
  title: string;
  expressions: SpeakExpression[] | null;
  onFinished: (tr: SpeakTry) => void;
  onFailed: (message: string) => void;
}) {
  const [status, setStatus] = useState<RecordingStatus>({ ms: 0, level: 0, paused: false, silent: false, failed: false });
  const [levels, setLevels] = useState<number[]>([]);
  const [stopping, setStopping] = useState(false);
  useEffect(
    () =>
      on("recording", (s) => {
        setStatus(s);
        if (!s.paused) setLevels((l) => [...l.slice(-(LIVE_BARS - 1)), s.level]);
      }),
    [],
  );
  const pause = (p: boolean) => {
    setStatus((s) => ({ ...s, paused: p }));
    backend.recordPause(p);
  };
  const finish = async () => {
    if (stopping) return;
    setStopping(true);
    try {
      onFinished(await backend.recordStop());
    } catch (e) {
      onFailed(String(e));
    }
  };
  usePageKeys((e) => {
    if (e.key === " ") !status.failed && pause(!status.paused);
    else if (e.key === "Enter") finish();
    else return false;
    return true;
  });
  const bars = [...Array(Math.max(0, LIVE_BARS - levels.length)).fill(0), ...levels];
  return (
    <Page crumbs={crumbs} keys={[["Space", "Pause or carry on"], ["Enter", "Finish"]]}>
      <div style={{ display: "flex", minHeight: "100%" }}>
        <section className="page" style={{ flexGrow: 1, minWidth: 0, gap: 16 }}>
          <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
            <div className="eyebrow">
              {t("Part {n} of {total}", { n: partNo + 1, total })} · {t("retelling")}
            </div>
            <h1 className="h1">{title}</h1>
          </div>
          <div className="panel" style={{ flexGrow: 1, minHeight: 360, display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "center", gap: 28, padding: 32 }}>
            {status.failed ? null : status.paused ? (
              <div style={{ display: "flex", alignItems: "center", gap: 10, font: "500 13px/1 var(--font-text)", color: "var(--ink-subtle)" }}>
                <Icon name="pause" size={13} stroke={2.2} />
                {t("Paused")}
              </div>
            ) : (
              <div style={{ display: "flex", alignItems: "center", gap: 10, font: "500 13px/1 var(--font-text)", color: "var(--ink)" }}>
                <span className="sp-recdot" aria-hidden="true" />
                {t("Recording")}
              </div>
            )}
            <div className="mono" style={{ fontSize: 56, fontWeight: 500, letterSpacing: -1, color: "var(--ink)" }} role="timer" aria-live="off">
              {clock(status.ms / 1000)}
            </div>
            <div className="sp-wave" aria-hidden="true">
              {bars.map((l, i) => (
                <i key={i} className="p" style={{ height: Math.max(4, Math.round(Math.sqrt(l) * 56)) }} />
              ))}
            </div>
            <div style={{ display: "flex", gap: 10 }}>
              {status.failed ? null : status.paused ? (
                <button type="button" className="btn" style={{ height: 40, padding: "0 16px" }} onClick={() => pause(false)}>
                  <Icon name="play" size={13} />
                  {t("Carry on")} <Kbd keys="Space" />
                </button>
              ) : (
                <button type="button" className="btn" style={{ height: 40, padding: "0 16px" }} onClick={() => pause(true)}>
                  <Icon name="pause" size={13} stroke={2.2} />
                  {t("Pause")} <Kbd keys="Space" />
                </button>
              )}
              <button type="button" className="btn btn-primary" style={{ height: 40, padding: "0 16px" }} onClick={finish} disabled={stopping}>
                <Icon name="check" size={14} stroke={2} />
                {t("Finish")} <Kbd keys="Enter" />
              </button>
            </div>
            {status.failed && (
              <div className="notice notice-error" role="alert" style={{ maxWidth: 560 }}>
                <Icon name="alert" size={14} />
                {t("Recording stopped because it couldn't be saved. The disk may be full. Finish to keep what was saved so far.")}
              </div>
            )}
            {status.silent && (
              <div className="notice notice-error" role="alert" style={{ maxWidth: 560 }}>
                <Icon name="alert" size={14} />
                {t(isMac ? "Eksigo can't hear the microphone. Check that it's allowed in System Settings › Privacy & Security › Microphone and not muted, then record again." : "Eksigo can't hear the microphone. Check that it's allowed in Settings › Privacy & security › Microphone and not muted, then record again.")}
              </div>
            )}
            {status.ms >= GOOD_LENGTH_MS && (
              <div className="sp-soft" role="status">
                <Icon name="check" size={14} />
                {t("3 minutes so far: a good length. Carry on as long as you like.")}
              </div>
            )}
          </div>
        </section>
        <aside className="insp" aria-label={t("Expressions")} style={{ gap: 14 }}>
          <div className="eyebrow">{t("Try to use")}</div>
          <div className="sp-mini" style={{ margin: "0 -10px" }}>
            {(expressions ?? []).map((e) => (
              <div key={e.text}>
                <span>{e.text}</span>
                <span className="m">{e.meaning}</span>
              </div>
            ))}
          </div>
          <div style={{ flexGrow: 1 }} />
          <p style={{ fontSize: 12, lineHeight: 1.5, color: "var(--ink-subtle)" }}>{t("Pausing keeps it one recording. Nothing is sent until you listen back and submit.")}</p>
        </aside>
      </div>
    </Page>
  );
}

// ---------- D24: listen back, then submit or discard

const CHECK_SPEEDS = [1, 1.25, 1.5] as const;
const BARS = 100;

/** A recording's picture, darker as far as it has played; a click plays from there. */
function Waveform({ id, ms, positionMs, onSeek, height = 56 }: { id: number; ms: number; positionMs: number; onSeek: (ms: number) => void; height?: number }) {
  const [peaks, setPeaks] = useState<number[]>([]);
  useEffect(() => {
    backend.speakWaveform(id, BARS).then(setPeaks, () => {});
  }, [id]);
  const played = ms > 0 ? positionMs / ms : 0;
  return (
    <div
      className="sp-wave"
      style={{ height, gap: 2, cursor: "pointer" }}
      onClick={(e) => {
        const r = e.currentTarget.getBoundingClientRect();
        onSeek(Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)) * ms);
      }}
      role="presentation"
    >
      {peaks.map((p, i) => (
        <i key={i} className={i / peaks.length < played ? "p" : undefined} style={{ flexGrow: 1, height: Math.max(3, Math.round(p * height)) }} />
      ))}
    </div>
  );
}

function Check({
  crumbs,
  part,
  total,
  tr,
  lang,
  expressions,
  onChanged,
  onDiscarded,
  onLater,
}: {
  crumbs: Crumbs;
  part: SpeakPart;
  total: number;
  tr: SpeakTry;
  lang: string;
  expressions: SpeakExpression[];
  onChanged: (tr: SpeakTry) => void;
  onDiscarded: () => void;
  onLater: () => void;
}) {
  const player = usePlayer(tr.path);
  const [speed, setSpeed] = useState<number>(1);
  const [at, setAt] = useState(0);
  const pos = player.playing ? player.positionMs : at;
  useEffect(() => {
    if (player.playing) setAt(player.positionMs);
  }, [player.playing, player.positionMs]);
  const playFrom = (ms: number, s = speed) => {
    const from = ms >= tr.ms - 200 ? 0 : ms;
    setAt(from);
    player.play(from, null, s);
  };
  const toggle = () => (player.playing ? player.stop() : playFrom(at));

  // Submitting: written down on this computer, then marked by the AI.
  const [step, setStep] = useState<"idle" | "writing" | "marking">("idle");
  const [discarding, setDiscarding] = useState(false);
  const [problem, setProblem] = useState<AiProblem | null>(null);
  const [problemAction, setProblemAction] = useState<"submit" | "discard">("submit");
  const [words, setWords] = useState<number | null>(tr.text ? tr.text.split(/\s+/).filter(Boolean).length : null);
  const submit = async () => {
    if (step !== "idle" || discarding) return;
    player.stop();
    setProblem(null);
    try {
      let cur = tr;
      if (cur.state === "recorded") {
        setStep("writing");
        cur = await backend.speakWriteDown(cur.id);
        setWords(cur.text ? cur.text.split(/\s+/).filter(Boolean).length : 0);
        onChanged(cur);
      }
      setStep("marking");
      onChanged(await backend.speakFeedback(lang, cur.id));
    } catch (e) {
      setProblemAction("submit");
      setProblem(aiProblem(e));
      setStep("idle");
    }
  };
  const discard = async () => {
    if (step !== "idle" || discarding) return;
    player.stop();
    setProblem(null);
    setDiscarding(true);
    try {
      await backend.speakDiscard(tr.id);
      onDiscarded();
    } catch (e) {
      setProblemAction("discard");
      setProblem(aiProblem(e));
      setDiscarding(false);
    }
  };
  usePageKeys((e) => {
    if (e.key === "Enter") submit();
    else if (e.key === "Delete" || e.key === "Backspace") discard();
    else if (e.key === " ") toggle();
    else return false;
    return true;
  });
  // Nothing can be marked for now: the recording waits.
  const limit = !!problem && ["limit", "monthUsedUp", "trialUsedUp", "paused"].includes(problem.kind);
  const { status: ai } = useAi();
  const over = !!problem && limitOver(problem, ai);
  return (
    <Page crumbs={crumbs} keys={[["Space", "Play"], ["Enter", "Submit"], ["Del", "Discard"]]}>
      <div style={{ display: "flex", minHeight: "100%" }}>
        <section className="page" style={{ flexGrow: 1, minWidth: 0, gap: 16 }}>
          <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
            <div className="eyebrow">
              {t("Part {n} of {total}", { n: part.part + 1, total })} · {t("your recording")}
            </div>
            <h1 className="h1">{t("Listen back before you submit")}</h1>
          </div>
          <div className="panel" style={{ padding: 20, display: "flex", flexDirection: "column", gap: 16 }}>
            <div style={{ display: "flex", alignItems: "center", gap: 14 }}>
              <button
                type="button"
                className="btn btn-primary"
                style={{ width: 40, height: 40, padding: 0, borderRadius: 9999, flexShrink: 0 }}
                onClick={toggle}
                disabled={!tr.path}
                aria-label={t(player.playing ? "Pause your recording" : "Play your recording")}
              >
                <Icon name={player.playing ? "pause" : "play"} size={14} stroke={player.playing ? 2.4 : 1.6} />
              </button>
              <div style={{ flexGrow: 1, minWidth: 0, display: "flex", flexDirection: "column", gap: 6 }}>
                <Waveform id={tr.id} ms={tr.ms} positionMs={pos} onSeek={(ms) => (player.playing ? playFrom(ms) : setAt(ms))} />
                <div style={{ display: "flex", fontSize: 12 }} className="mono muted">
                  <span>{clock(pos / 1000)}</span>
                  <span style={{ flexGrow: 1 }} />
                  <span>{clock(tr.ms / 1000)}</span>
                </div>
              </div>
              <div className="seg" role="group" aria-label={t("Speed")} style={{ flexShrink: 0 }}>
                {CHECK_SPEEDS.map((s) => (
                  <button
                    key={s}
                    type="button"
                    aria-pressed={speed === s}
                    onClick={() => {
                      setSpeed(s);
                      if (player.playing) playFrom(player.positionMs, s);
                    }}
                  >
                    {s === 1 ? "1×" : s}
                  </button>
                ))}
              </div>
            </div>
            {player.error && <p style={{ color: "var(--semantic-error)", fontSize: 13 }}>{t(player.error)}</p>}
          </div>

          {step === "idle" && !limit && (
            <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
              <button type="button" className="btn btn-primary" style={{ height: 40, padding: "0 16px" }} onClick={submit} disabled={discarding}>
                {t("Submit for feedback")} <Kbd keys="Enter" />
              </button>
              <button type="button" className="btn" style={{ height: 40, padding: "0 16px" }} onClick={discard} disabled={discarding}>
                <Icon name="replay" size={13} />
                {t("Discard and record again")} <Kbd keys="Del" />
              </button>
            </div>
          )}
          {problem && !limit && <AiProblemLine problem={problem} onRetry={problemAction === "submit" ? submit : undefined} />}

          {step !== "idle" && (
            <div className="panel" style={{ padding: 16, display: "flex", flexDirection: "column", gap: 12 }} role="status">
              <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                {step === "writing" ? <span className="spin spin-sm" aria-hidden="true" /> : <span className="dot dot-ok" aria-hidden="true" />}
                <span style={{ fontSize: 13, color: "var(--ink)" }}>{t(step === "writing" ? "Writing it down on this computer…" : "Written down on this computer")}</span>
                {words !== null && step !== "writing" && (
                  <span className="mono muted" style={{ marginLeft: "auto", fontSize: 12 }}>
                    {tn(words, "1 word", "{n} words")}
                  </span>
                )}
              </div>
              {step === "marking" && (
                <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                  <span className="spin spin-sm" aria-hidden="true" />
                  <span style={{ fontSize: 13, color: "var(--ink)" }}>{t("AI is marking it…")}</span>
                  <span className="muted" style={{ marginLeft: "auto", fontSize: 12 }}>
                    {t("usually under a minute")}
                  </span>
                </div>
              )}
            </div>
          )}

          {limit && (
            <div className="panel" style={{ padding: 16, display: "flex", flexDirection: "column", gap: 12 }} role="alert">
              <b style={{ fontWeight: 500, fontSize: 14, color: "var(--ink)" }}>{over ? t("ChatGPT can be used again.") : problem.kind === "limit" ? t("ChatGPT's limit is used up for now") : problemText(problem)}</b>
              <p style={{ fontSize: 13, lineHeight: 1.55, color: "var(--ink-muted)" }}>
                {over
                  ? t("Your recording is kept. You can submit it now.")
                  : problem.kind === "limit"
                    ? t("Your recording is kept. Submit it when the limit resets, or raise the limit in ChatGPT.")
                    : t("Your recording is kept, so you can submit it later.")}
              </p>
              <div style={{ display: "flex", gap: 8 }}>
                <button type="button" className="btn btn-sm" onClick={onLater}>
                  {t("Submit later")}
                </button>
                <AiWayOut problem={problem} onRetry={submit} />
              </div>
            </div>
          )}

          <div style={{ flexGrow: 1 }} />
          <p style={{ fontSize: 12, lineHeight: 1.5, color: "var(--ink-subtle)" }}>
            {t("On Submit, your recording is written down word for word on this computer, and only that text goes to the AI. The audio never leaves this computer.")}
          </p>
        </section>
        <aside className="insp" aria-label={t("This recording")}>
          <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <div className="prop">
              {t("Length")}
              <b className="mono">{clock(tr.ms / 1000)}</b>
            </div>
            <div className="prop">
              {t("Part")}
              <b className="ell" style={{ maxWidth: 170 }}>
                {part.part + 1} · {part.title}
              </b>
            </div>
            <div className="prop">
              {t("Try")}
              <b className="mono">{tr.n}</b>
            </div>
          </div>
          {expressions.length > 0 && (
            <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
              <div className="eyebrow">{t("Expressions for this part")}</div>
              <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
                {expressions.map((e) => (
                  <span key={e.text} className="badge">
                    {e.text}
                  </span>
                ))}
              </div>
              <p style={{ fontSize: 12, color: "var(--ink-subtle)" }}>{t("AI checks which you used.")}</p>
            </div>
          )}
        </aside>
      </div>
    </Page>
  );
}

// ---------- D25: the feedback

/** Words with the ones in ⟦ ⟧ drawn as `kind`: struck out (what was said), underlined (the fix) or highlighted. */
export function Marked({ text, kind }: { text: string; kind: "said" | "fix" | "hl" | "wrong" }) {
  return (
    <>
      {marks(text).map((m, i) => (m.marked ? kind === "said" ? <s key={i}>{m.text}</s> : kind === "fix" ? <u key={i}>{m.text}</u> : <span key={i} className={kind === "hl" ? "sp-hl" : "rt-wrong"}>{m.text}</span> : <span key={i}>{m.text}</span>))}
    </>
  );
}

function Feedback({
  crumbs,
  itemId,
  part,
  total,
  tr,
  tries,
  lang,
  expressions,
  onRecordAgain,
  onNext,
  onOpenTry,
}: {
  crumbs: Crumbs;
  itemId: number;
  part: SpeakPart;
  total: number;
  tr: SpeakTry;
  tries: SpeakTry[];
  lang: string;
  expressions: SpeakExpression[];
  onRecordAgain: () => void;
  onNext: (() => void) | null;
  onOpenTry: (id: number) => void;
}) {
  const f = tr.feedback!;
  const player = usePlayer(tr.path);
  const [at, setAt] = useState<number | null>(null);
  const hear = (from: number | null, to: number | null) => {
    if (from === null || !tr.path) return;
    setAt(from);
    player.play(Math.max(0, from - 300), to === null ? null : to + 400, 1);
  };
  const whole = () => {
    if (player.playing && at === null) return player.stop();
    setAt(null);
    player.play(0, null, 1);
  };
  usePageKeys((e) => {
    if (e.key.toLowerCase() === "r") onRecordAgain();
    else if (e.key === "ArrowRight" && onNext) onNext();
    else return false;
    return true;
  });
  const used = f.expressions.filter((u) => u.use !== "notUsed").length;
  const notUsed = f.expressions.filter((u) => u.use === "notUsed");
  const notUsedExpressions = notUsed.map((u) => expressions.find((e) => e.text.toLowerCase() === u.text.toLowerCase())).filter((e): e is SpeakExpression => !!e);
  const Hear = ({ from, to }: { from: number | null; to: number | null }) =>
    from === null || !tr.path ? null : (
      <button type="button" className="btn btn-sm btn-ghost" aria-label={t("Hear yourself at {time}", { time: clock(from / 1000) })} onClick={() => hear(from, to)}>
        <Icon name={player.playing && at === from ? "speaker" : "play"} size={11} />
        <span className="mono">{clock(from / 1000)}</span>
      </button>
    );
  const fixRows = (list: SpeakFix[], natural: boolean) => (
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
          <div style={{ display: "flex", gap: 4 }}>
            <Hear from={g.atMs} to={g.endMs} />
            {natural && <AddWord label={unmarked(g.fix)} save={() => saveNative(lang, itemId, part, g)} />}
          </div>
          {g.why && <div className="sp-why selectable">{g.why}</div>}
        </div>
      ))}
    </div>
  );
  return (
    <Page crumbs={crumbs} keys={[["R", "Record again"], ...(onNext ? ([["→", "Next part"]] as [string, string][]) : [])]}>
      <div style={{ display: "flex", minHeight: "100%" }}>
        <section className="page" style={{ flexGrow: 1, minWidth: 0, gap: 22, paddingBottom: 32 }}>
          <div style={{ display: "flex", flexDirection: "column", gap: 6, minWidth: 0 }}>
            <div className="eyebrow">
              {t("Part {n} of {total}", { n: part.part + 1, total })} · {t("try {n}", { n: tr.n })} · {t("feedback from AI")}
            </div>
            <h1 className="h1">{part.title}</h1>
          </div>
          {(f.summary || f.improved) && (
            <div className="panel" style={{ padding: "16px 18px", display: "flex", flexDirection: "column", gap: 8 }}>
              {f.summary && <p className="selectable" style={{ fontSize: 15, lineHeight: 1.6, color: "var(--ink)" }}>{f.summary}</p>}
              {f.improved && <p className="selectable" style={{ fontSize: 13, lineHeight: 1.55, color: "var(--ink-subtle)" }}>{f.improved}</p>}
            </div>
          )}

          <section className="sp-fb" aria-label={t("Grammar")}>
            <div className="sp-fbh">
              <h2 className="h2">{t("Grammar")}</h2>
              <span className="tag">{f.grammar.length}</span>
            </div>
            {f.grammar.length > 0 ? fixRows(f.grammar, false) : <p style={{ fontSize: 13 }}>{t("No grammar mistakes found.")}</p>}
          </section>

          <section className="sp-fb" aria-label={t("More natural")}>
            <div className="sp-fbh">
              <h2 className="h2">{t("More natural")}</h2>
              <span className="tag">{f.natural.length}</span>
              <span style={{ flexGrow: 1 }} />
              {f.natural.length > 1 && (
                <AddAll
                  label={t("Add these {n} to My words", { n: f.natural.length })}
                  save={async () => {
                    for (const g of f.natural) await saveNative(lang, itemId, part, g);
                  }}
                />
              )}
            </div>
            {f.natural.length > 0 ? fixRows(f.natural, true) : <p style={{ fontSize: 13 }}>{t("Nothing sounded unnatural.")}</p>}
          </section>

          {f.expressions.length > 0 && (
            <section className="sp-fb" aria-label={t("The expressions")}>
              <div className="sp-fbh">
                <h2 className="h2">{t("The expressions")}</h2>
                <span className="tag">{t("{a} of {b} used", { a: used, b: f.expressions.length })}</span>
                <span style={{ flexGrow: 1 }} />
                {notUsedExpressions.length > 0 && (
                  <AddAll
                    label={t("Add the {n} not used to My words", { n: notUsedExpressions.length })}
                    save={async () => {
                      for (const e of notUsedExpressions) await saveExpression(lang, itemId, part, e);
                    }}
                  />
                )}
              </div>
              <div className="panel" style={{ overflow: "hidden" }}>
                {f.expressions.map((u, i) => (
                  <div key={i} className="sp-used">
                    <span
                      className={u.use === "well" ? "sp-ok" : u.use === "notQuite" ? "sp-half" : "sp-no"}
                      role="img"
                      aria-label={t(u.use === "well" ? "Used well" : u.use === "notQuite" ? "Used, not quite" : "Not used")}
                    >
                      <Icon name={u.use === "well" ? "check" : u.use === "notQuite" ? "alert" : "x"} size={13} stroke={2} />
                    </span>
                    <span style={{ font: "500 13px/1.3 var(--font-text)", color: u.use === "notUsed" ? "var(--ink-subtle)" : "var(--ink)" }}>{u.text}</span>
                    <span style={{ fontSize: 13, color: "var(--ink-subtle)", minWidth: 0 }} className="selectable">
                      {u.use === "notUsed" ? "" : u.quote ? `“${u.quote}”` : t("Used, not quite: see above.")}
                    </span>
                    <span>{u.use !== "notUsed" && <Hear from={u.atMs} to={u.endMs} />}</span>
                  </div>
                ))}
              </div>
            </section>
          )}

          <section className="sp-fb" aria-label={t("Left out")}>
            <div className="sp-fbh">
              <h2 className="h2">{t("Left out")}</h2>
              <span className="tag">{f.leftOut.length}</span>
            </div>
            <div className="panel" style={{ padding: "14px 16px", display: "flex", flexDirection: "column", gap: 10, fontSize: 14, lineHeight: 1.55, color: "var(--ink-muted)" }}>
              {f.leftOut.length === 0 ? (
                <p>{t("You covered the main points.")}</p>
              ) : (
                f.leftOut.map((p, i) => (
                  <p key={i} className="selectable">
                    · {p.point}{" "}
                    {p.ms !== null && (
                      <span className="muted" style={{ fontSize: 12 }}>
                        ({clock(p.ms / 1000)})
                      </span>
                    )}
                  </p>
                ))
              )}
            </div>
          </section>

          {f.revised && (
            <section className="sp-fb" aria-label={t("Your retelling, revised")}>
              <div className="sp-fbh" style={{ flexWrap: "wrap" }}>
                <h2 className="h2">{t("Your retelling, revised")}</h2>
                <span className="muted" style={{ fontSize: 12 }}>
                  {t("your order and ideas, said as a native speaker would, with what you left out filled in")}
                </span>
              </div>
              <div className="panel" style={{ padding: "18px 20px", display: "flex", flexDirection: "column", gap: 14 }}>
                <p className="sp-revised selectable">
                  <Marked text={f.revised} kind="hl" />
                </p>
                <div style={{ display: "flex", alignItems: "center", gap: 12, fontSize: 12, color: "var(--ink-subtle)" }}>
                  <span className="sp-hl" style={{ fontSize: 12 }}>
                    {t("underlined")}
                  </span>
                  <span>{t("the suggested expressions")}</span>
                </div>
              </div>
            </section>
          )}

          {tr.text && (
            <details className="sp-said-all">
              <summary>{t("What you said, word for word")}</summary>
              <p className="selectable">{tr.text}</p>
            </details>
          )}
        </section>
        <aside className="insp" aria-label={t("This try")}>
          <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
            <div className="eyebrow">{t("Your recording")}</div>
            {tr.path ? (
              <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ width: 32, height: 32, padding: 0, borderRadius: 9999, flexShrink: 0 }}
                  aria-label={t(player.playing && at === null ? "Pause your recording" : "Play your recording")}
                  onClick={whole}
                >
                  <Icon name={player.playing && at === null ? "pause" : "play"} size={12} stroke={player.playing && at === null ? 2.4 : 1.6} />
                </button>
                <div className="track" style={{ flexGrow: 1 }}>
                  <div className="fill" style={{ width: `${player.playing && tr.ms ? Math.min(100, (player.positionMs / tr.ms) * 100) : 0}%` }} />
                </div>
                <span className="mono muted" style={{ fontSize: 12 }}>
                  {clock(tr.ms / 1000)}
                </span>
              </div>
            ) : (
              <p style={{ fontSize: 12 }}>{t("The recording was removed with the episode's audio; the text and feedback are kept.")}</p>
            )}
          </div>
          <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <div className="prop">
              {t("Grammar")}
              <b className="mono">{f.grammar.length}</b>
            </div>
            <div className="prop">
              {t("More natural")}
              <b className="mono">{f.natural.length}</b>
            </div>
            <div className="prop">
              {t("Expressions")}
              <b className="mono">{t("{a} of {b}", { a: used, b: f.expressions.length })}</b>
            </div>
            <div className="prop">
              {t("Left out")}
              <b className="mono">{f.leftOut.length}</b>
            </div>
          </div>
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            <button type="button" className="btn btn-primary" onClick={onRecordAgain}>
              <span className="sp-recdot" aria-hidden="true" />
              {t("Record this part again")} <Kbd keys="R" />
            </button>
            {onNext && (
              <button type="button" className="btn" onClick={onNext}>
                {t("Next: part {n}", { n: part.part + 2 })}
                <Icon name="chevron-right" size={13} />
              </button>
            )}
          </div>
          {tries.length > 0 && (
            <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              <div className="eyebrow">{t("Tries at this part")}</div>
              <TryList tries={tries} current={tr.id} onOpen={onOpenTry} />
            </div>
          )}
          <div style={{ flexGrow: 1 }} />
          <p style={{ fontSize: 12, lineHeight: 1.5, color: "var(--ink-subtle)" }}>{t("▶ next to a mistake plays that moment of your own recording.")}</p>
        </aside>
      </div>
    </Page>
  );
}

export function AddAll({ label, save }: { label: string; save: () => Promise<void> }) {
  const [st, setSt] = useState<"idle" | "busy" | "done" | "failed">("idle");
  return (
    <button
      type="button"
      className="btn btn-sm"
      disabled={st === "busy" || st === "done"}
      onClick={async () => {
        setSt("busy");
        try {
          await save();
          setSt("done");
        } catch {
          setSt("failed");
        }
      }}
    >
      <Icon name={st === "done" ? "check" : "plus"} size={12} stroke={1.8} />
      {st === "done" ? t("Added to My words") : st === "failed" ? t("Couldn't add them. Try again.") : label}
    </button>
  );
}

/** Speak offered where a way through the episode ends: dictation results and the end of Listen. */
export function SpeakOffer({ itemId, compact = false }: { itemId: number; compact?: boolean }) {
  const navigate = useNavigate();
  return (
    <div className="panel" style={{ padding: compact ? "10px 14px" : "14px 16px", display: "flex", alignItems: "center", gap: 12 }}>
      <span style={{ color: "var(--ink)", display: "inline-flex" }}>
        <Icon name="podcasts" size={16} />
      </span>
      <span style={{ flexGrow: 1, fontSize: 13, lineHeight: 1.5 }}>
        <b style={{ fontWeight: 500, color: "var(--ink)" }}>{t("Now retell it.")}</b> {t("Speak: tell each part in your own words, and AI marks what you said.")}
      </span>
      <button type="button" className="btn btn-sm" onClick={() => navigate(speakPath(itemId))}>
        {t("Speak")}
      </button>
    </div>
  );
}
