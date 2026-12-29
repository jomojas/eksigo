import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { NavLink, Outlet, useNavigate } from "react-router";
import { AUDIO_EXTENSIONS, backend, on, type Added, type AppInfo } from "../lib/backend";
import { fraction, useDownloads } from "../lib/downloads";
import { isBusy, transcribed, useActivity } from "../lib/transcripts";
import { dictationPath, progressLabel, useInProgress } from "../lib/dictation";
import { isMac, keyLabel, modKey } from "../lib/platform";
import { Icon, type IconName } from "./Icon";
import { restartToUpdate, useUpdate } from "../lib/updates";
import { Welcome, WELCOMED } from "../pages/Welcome";
import { displayName, useAccount } from "../lib/account";
import { useSync } from "../lib/sync";
import { useAi } from "../lib/ai";
import { setProblem, trayLabels } from "../lib/realtalk";
import { t } from "../lib/i18n";
import { demo } from "../lib/demo";

const NAV: { to: string; label: string; icon: IconName; keys?: string }[] = [
  { to: "/today", label: "Today", icon: "today", keys: "Mod 1" },
  { to: "/podcasts", label: "Podcasts", icon: "podcasts", keys: "Mod 2" },
  { to: "/library", label: "Library", icon: "library", keys: "Mod 3" },
  { to: "/look-up", label: "Look up", icon: "look-up", keys: "Mod L" },
  { to: "/words", label: "My words", icon: "words", keys: "Mod 4" },
  { to: "/progress", label: "Progress", icon: "progress", keys: "Mod 5" },
  { to: "/real-talk", label: "Real Talk", icon: "chat" },
];

type Keys = [keys: string, label: string][];

const ShellContext = createContext<{
  info: AppInfo | null;
  setKeys: (k: Keys) => void;
  setStatus: (s: string) => void;
  /** Focus mode (Mod \ in Dictation): the sidebar and side panels are hidden. */
  focus: boolean;
  setFocus: (on: boolean) => void;
}>({
  info: null,
  setKeys: () => {},
  setStatus: () => {},
  focus: false,
  setFocus: () => {},
});

export const useFocusMode = (): [boolean, (on: boolean) => void] => {
  const { focus, setFocus } = useContext(ShellContext);
  return [focus, setFocus];
};

/** Opens the file picker and adds the chosen audio or video files to the Library. Null when cancelled. */
export async function addAudio(): Promise<Added | null> {
  const paths = await backend.pickFiles(t("Add audio or video"), AUDIO_EXTENSIONS, true);
  return paths.length ? backend.addFiles(paths) : null;
}

export const useAppInfo = () => useContext(ShellContext).info;

export function Kbd({ keys }: { keys: string }) {
  return <span className="kbd">{keyLabel(keys)}</span>;
}

/** The welcome on first launch, then the app. Nothing is drawn until the setting is read, so the app doesn't flash. */
export function Shell() {
  const [welcomed, setWelcomed] = useState<boolean | null>(demo ? true : null);
  useEffect(() => {
    if (demo) return;
    backend.getSetting(WELCOMED).then((v) => setWelcomed(v !== null));
  }, []);
  if (welcomed === null) return null;
  if (!welcomed) return <Welcome onDone={() => setWelcomed(true)} />;
  return <AppShell />;
}

/** The phrase translator (DESIGN.md, "Results") downloads by itself when the app opens, after the speech
 * model if that is still coming, so the two don't share the connection. Nothing to decide. */
function useTranslatorDownload() {
  useEffect(() => {
    let off = () => {};
    let live = true;
    (async () => {
      const t = await backend.translationModel();
      if (!live || t.installed || t.downloading) return;
      const start = () => backend.downloadTranslation().catch(() => {});
      const speech = (await backend.models()).find((m) => m.available);
      if (!live) return;
      if (speech && !speech.installed) {
        // Started by the welcome, or by the first transcription; if neither comes within a minute, go anyway.
        const timer = window.setTimeout(() => {
          off();
          start();
        }, 60_000);
        const stop = on("model-download", (p) => {
          if (p.id === speech.id && p.state !== "downloading") {
            off();
            start();
          }
        });
        off = () => {
          window.clearTimeout(timer);
          stop();
        };
      } else start();
    })();
    return () => {
      live = false;
      off();
    };
  }, []);
}

/** Real Talk lives outside the window (the shortcut and the tray, listening.rs): they get their words in the
 * language in use, and can ask for a page. */
function useRealTalk() {
  const navigate = useNavigate();
  useEffect(() => {
    // Drawn again with a new language, so the words are sent again.
    backend.realTalkLabels(trayLabels()).catch(() => {});
  }, []);
  useEffect(() => on("open-page", (page) => navigate(page)), [navigate]);
  useEffect(() => on("realtalk-error", (error) => setProblem(t(error))), []);
}

function AppShell() {
  useTranslatorDownload();
  useRealTalk();
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [keys, setKeys] = useState<Keys>([]);
  const [status, setStatus] = useState("");
  const [focus, setFocus] = useState(false);
  const navigate = useNavigate();
  const downloads = useDownloads();
  const inProgress = useInProgress();

  useEffect(() => {
    backend.appInfo().then(setInfo);
  }, []);

  // App-wide shortcuts: Mod , for Settings, Mod 1–5 for the sidebar, Mod L to look a word up, Mod K to search, Mod O to add audio.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!modKey(e) || e.altKey || e.shiftKey) return;
      const k = e.key.toLowerCase();
      if (k === ",") {
        e.preventDefault();
        navigate("/settings");
      } else if (k === "k") {
        e.preventDefault();
        navigate("/podcasts", { state: { focus: Date.now() } });
      } else if (k === "o") {
        e.preventDefault();
        addAudio().then((added) => added && navigate("/library", { state: { added } }));
      } else if (/^[1-5]$/.test(e.key)) {
        e.preventDefault();
        navigate(NAV.find((n) => n.keys === `Mod ${e.key}`)!.to);
      } else if (k === "l") {
        e.preventDefault();
        navigate("/look-up", { state: { focus: Date.now() } });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [navigate]);

  return (
    <ShellContext.Provider value={{ info, setKeys, setStatus, focus, setFocus }}>
      <div className={["app", isMac && "mac", focus && "focus"].filter(Boolean).join(" ")}>
        <div className="app-body">
          <nav className="side" aria-label={t("Main")} data-tauri-drag-region>
            <div className="ws" data-tauri-drag-region>
              {t("Eksigo")}
            </div>
            <button className="search" type="button" onClick={() => navigate("/podcasts", { state: { focus: Date.now() } })}>
              <Icon name="search" size={14} stroke={1.8} />
              {t("Search")}
              <span style={{ flexGrow: 1 }} />
              <Kbd keys="Mod K" />
            </button>
            {NAV.map((n) => (
              <NavLink key={n.to} to={n.to} className="nav" title={n.keys && keyLabel(n.keys)}>
                <Icon name={n.icon} />
                {t(n.label)}
              </NavLink>
            ))}
            <div className="sect">{t("In progress")}</div>
            {inProgress.length === 0 ? (
              <div className="side-empty">{t("Episodes you start appear here.")}</div>
            ) : (
              inProgress.slice(0, 6).map((p) => (
                <NavLink
                  key={p.attemptId}
                  to={dictationPath(p.itemId)}
                  className="nav"
                  title={p.missing ? `${p.title} · ${t("File not found")}` : `${p.title} · ${p.source}`}
                >
                  {p.missing ? (
                    <span style={{ display: "inline-flex", color: "var(--semantic-error)" }} aria-label={t("File not found")}>
                      <Icon name="alert" size={13} />
                    </span>
                  ) : (
                    <span className="dot dot-ring" aria-hidden="true" style={{ margin: "0 4px" }} />
                  )}
                  <span className="ell" style={{ flexGrow: 1 }}>
                    {p.title}
                  </span>
                  <span className="n">{progressLabel(p)}</span>
                </NavLink>
              ))
            )}
            <div style={{ flexGrow: 1 }} />
            <AccountChip />
            <NavLink to="/settings" className="nav">
              <Icon name="settings" />
              {t("Settings")}
              <span className="n">{keyLabel("Mod ,")}</span>
            </NavLink>
          </nav>
          <main className="main">
            <Outlet />
          </main>
        </div>
        <footer className="statusbar">
          <span>
            <span className={info?.whisperBackend === "—" ? "dot" : "dot dot-ok"} aria-hidden="true" />
            {demo
              ? t("Demo · sample data")
              : info?.whisperBackend === "—"
                ? t("Browser preview · no speech engine")
                : t("Whisper · {backend} on this computer", { backend: info?.whisperBackend ?? "…" })}
          </span>
          {downloads.size > 0 && <DownloadStatus />}
          <TranscriptActivity />
          <UpdateStatus />
          <AiStatusLine />
          {status && <span>{t(status)}</span>}
          {/* Key hints, most useful first; the ones that don't fit drop onto a hidden second line. */}
          <div className="statusbar-keys">
            {keys.map(([k, label]) => (
              <span key={k}>
                <Kbd keys={k} />
                {t(label)}
              </span>
            ))}
          </div>
          <span className="mono statusbar-version" style={{ fontSize: 11 }}>
            v{info?.version ?? ""}
          </span>
        </footer>
      </div>
    </ShellContext.Provider>
  );
}

/** Above Settings: "Sign in to sync", or who is signed in (design D14). Both open Settings › Account; Settings
 * itself shows as the open screen. */
function AccountChip() {
  const { account } = useAccount();
  const sync = useSync();
  if (account === undefined) return null;
  const to = "/settings?s=account";
  if (!account)
    return (
      <NavLink to={to} className={() => "nav"} style={{ color: "var(--ink-subtle)" }}>
        <Icon name="user" />
        {t("Sign in to sync")}
      </NavLink>
    );
  const name = displayName(account);
  return (
    <NavLink to={to} className={() => "nav"} title={account.email ?? name} style={{ fontWeight: 500 }}>
      <span className="avatar avatar-sm" aria-hidden="true">
        {name.slice(0, 1).toUpperCase()}
      </span>
      <span className="ell" style={{ flexGrow: 1 }}>
        {name}
      </span>
      {sync && sync.state !== "off" && (
        <span className="nav-sync" title={sync.state === "failed" ? (sync.error ?? undefined) : undefined}>
          {sync.state === "syncing" ? (
            <span className="spin spin-xs" aria-hidden="true" />
          ) : (
            <span className={sync.state === "failed" ? "dot dot-ring" : "dot dot-ok"} aria-hidden="true" />
          )}
          {t(sync.state === "syncing" ? "Syncing" : sync.state === "failed" ? "Not synced" : "Synced")}
        </span>
      )}
    </NavLink>
  );
}

/** A new version downloaded in the background, ready once the app restarts. */
/** What AI requests use now (design D16). */
function AiStatusLine() {
  const { status } = useAi();
  const e = status?.eksigo;
  if (!status || (!status.using && !e)) return null;
  const [dot, text] = !status.using
    ? ["dot", "AI is off"]
    : status.using === "chatgpt"
      ? status.chatgpt?.limited
        ? ["dot dot-bad", "ChatGPT limit reached"]
        : ["dot dot-ok", "Using ChatGPT plan"]
      : e?.plan && !e.plan.paid
        ? ["dot dot-bad", "Eksigo AI: payment failed"]
        : e?.state === "used_up"
          ? ["dot dot-bad", e.source === "trial" ? "Eksigo AI: free trial used up" : "Eksigo AI: used for this month"]
          : e?.state === "paused"
            ? ["dot dot-bad", "Eksigo AI is paused"]
            : ["dot dot-ok", e?.source === "trial" ? "Using Eksigo AI · free trial" : "Using Eksigo AI"];
  return (
    <span>
      <span className={dot} aria-hidden="true" />
      {t(text)}
    </span>
  );
}

function UpdateStatus() {
  const u = useUpdate();
  if (u.state !== "ready") return null;
  return (
    <span>
      {t("Version {v} is ready", { v: u.version ?? "" })}
      <button type="button" className="link-btn" style={{ fontSize: 12 }} onClick={() => restartToUpdate()}>
        {t("Restart to update")}
      </button>
    </span>
  );
}

function DownloadStatus() {
  const downloads = [...useDownloads().values()];
  const known = downloads.map(fraction).filter((f): f is number => f !== null);
  const pct = known.length ? Math.round((known.reduce((a, b) => a + b, 0) / known.length) * 100) : null;
  return (
    <span>
      <span className="track" style={{ width: 48 }} aria-hidden="true">
        <span className="fill" style={{ display: "block", width: `${pct ?? 0}%` }} />
      </span>
      Downloading {downloads.length > 1 ? `${downloads.length} episodes` : "an episode"}
      {pct !== null && ` · ${pct}%`}
    </span>
  );
}

function TranscriptActivity() {
  const { transcripts, model, translation, better } = useActivity();
  if (model) {
    return (
      <span>
        <Bar fraction={model.received / model.total} />
        {t("Downloading the speech model · {pct}%", { pct: Math.round((model.received / model.total) * 100) })}
      </span>
    );
  }
  const busy = [...transcripts.values()].filter((t) => isBusy(t.state));
  const running = busy.find((t) => t.state === "running");
  if (!running) {
    // Below a transcription: it's the thing the learner is waiting for.
    const coming = translation ?? better;
    if (!coming) return null;
    const pct = Math.round((coming.received / coming.total) * 100);
    return (
      <span>
        <Bar fraction={coming.received / coming.total} />
        {t(translation ? "Downloading the phrase translator · {pct}%" : "Downloading a more accurate speech model · {pct}%", { pct })}
      </span>
    );
  }
  const f = transcribed(running);
  return (
    <span title={running.title}>
      <Bar fraction={f} />
      <span className="ell" style={{ maxWidth: 260 }}>
        {t("Transcribing {title}", { title: running.title })}
      </span>
      · {Math.round(f * 100)}%{busy.length > 1 && " · " + t("{n} waiting", { n: busy.length - 1 })}
    </span>
  );
}

function Bar({ fraction }: { fraction: number }) {
  return (
    <span className="track" style={{ width: 48 }} aria-hidden="true">
      <span className="fill" style={{ display: "block", width: `${Math.round(fraction * 100)}%` }} />
    </span>
  );
}

/** A screen inside the shell: the top bar with its breadcrumb, then the scrolling content. */
export function Page({
  crumbs,
  keys = [],
  status = "",
  actions,
  children,
}: {
  /** The path in the top bar; a crumb with a link goes there when clicked. */
  crumbs: (string | { label: string; to: string })[];
  keys?: Keys;
  /** Shown in the status bar while the page is open. */
  status?: string;
  actions?: ReactNode;
  children: ReactNode;
}) {
  const { setKeys, setStatus } = useContext(ShellContext);
  const navigate = useNavigate();
  const keyString = JSON.stringify(keys);
  useEffect(() => {
    setKeys(JSON.parse(keyString));
  }, [keyString, setKeys]);
  useEffect(() => {
    setStatus(status);
    return () => setStatus("");
  }, [status, setStatus]);

  return (
    <>
      <div className="topbar" data-tauri-drag-region>
        {crumbs.map((c, i) => {
          const label = t(typeof c === "string" ? c : c.label);
          return (
            <span key={i} style={{ display: "contents" }}>
              {i > 0 && <span aria-hidden="true">/</span>}
              {i === crumbs.length - 1 ? (
                <b className="ell">{label}</b>
              ) : typeof c === "string" ? (
                <span className="ell">{label}</span>
              ) : (
                <button type="button" className="crumb ell" onClick={() => navigate(c.to)}>
                  {label}
                </button>
              )}
            </span>
          );
        })}
        <span style={{ flexGrow: 1 }} data-tauri-drag-region />
        {actions}
      </div>
      <div className="content">{children}</div>
    </>
  );
}
