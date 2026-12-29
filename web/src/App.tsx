import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useLang, type Lang, type Strings } from "./i18n";
import { Footer, Header } from "./Layout";
import { AppWindow, pageName, type Page } from "./AppWindow";

// Each release also carries the installers under fixed names (release.yml), so these always give the newest.
const LATEST = "https://github.com/jomojas/eksigo/releases/latest/download/";
const MAC = LATEST + "Eksigo-mac.dmg";
const WIN = LATEST + "Eksigo-windows.exe";

// Our Discord server, landing in #welcome. This invite never expires.
const DISCORD = "https://discord.gg/yyd9RaaFwR";

// No country in the link: the App Store opens the visitor's own.
const IPHONE = "https://apps.apple.com/app/id6831238806";

const isWindows = typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);
const isPhone = typeof navigator !== "undefined" && /iPhone/i.test(navigator.userAgent);

export function App() {
  const [lang, t, setLang] = useLang();

  const mac = <Download key="mac" href={MAC} os="mac" primary={!isWindows} label={t.mac} />;
  const win = <Download key="win" href={WIN} os="win" primary={isWindows} label={t.win} />;
  const discord = (
    <a key="discord" className="btn btn-discord" href={DISCORD}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d="M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z" /></svg>
      {t.discord}
    </a>
  );
  const iphone = <AppStore key="iphone" lang={lang} t={t} />;
  const buttons = isPhone ? [iphone, mac, win, discord] : isWindows ? [win, mac, iphone, discord] : [mac, win, iphone, discord];

  return (
    <>
      <Header lang={lang} t={t} setLang={setLang} />

      <main>
        <section className="hero wrap">
          <a className="pill" href="#features">
            <b>{t.newTag}</b>
            {t.newPill}
            <span aria-hidden="true">→</span>
          </a>
          <h1 className="d-xl">{t.title}</h1>
          <p className="lead">{t.sub}</p>
          <div className="buttons">{buttons}</div>
          <p className="meta">{t.meta}</p>
        </section>

        <Tour lang={lang} t={t} />
        <Walk lang={lang} t={t} />
        <Features lang={lang} t={t} />

        <section className="wrap">
          <div className="numbers">
            {[[t.n1v, t.n1], [t.n2v, t.n2], ["6", t.n3], ["3", t.n4]].map(([v, l]) => (
              <div key={l}>
                <b>{v}</b>
                <span>{l}</span>
              </div>
            ))}
          </div>
        </section>

        <section className="section wrap faq-grid" id="faq" aria-labelledby="faq-h">
          <div className="s-head">
            <span className="eyebrow">{t.faqTitle}</span>
            <h2 id="faq-h" className="d-md">{t.faqHead}</h2>
          </div>
          <div className="faq">
            {[[t.q1, t.a1], [t.q2, t.a2], [t.q3, t.a3], [t.q4, t.a4], [t.q5, t.a5], [t.q6, t.a6]].map(([q, a]) => (
              <details key={q}>
                <summary>{q}</summary>
                <p>{a}</p>
              </details>
            ))}
          </div>
        </section>

        <section className="wrap" id="download">
          <div className="banner">
            <h2 className="d-lg">{t.start}</h2>
            <p className="lead">{t.startSub}</p>
            <div className="buttons">{buttons}</div>
            <p className="meta">{t.winNote}</p>
          </div>
        </section>
      </main>

      <Footer t={t} />
    </>
  );
}

const TABS: Page[] = ["today", "dictation", "listen", "watch", "speak", "lookup", "realtalk", "words", "progress"];

/** The app's screens: tabs above a window whose sidebar also switches them, and a line about each. */
function Tour({ lang, t }: { lang: Lang; t: Strings }) {
  const [page, setPage] = useState<Page>("today");
  const tabs = useRef<(HTMLButtonElement | null)[]>([]);
  const captions: Record<Page, string> = {
    today: t.capToday,
    podcasts: t.capPodcasts,
    library: t.capLibrary,
    dictation: t.capDictation,
    listen: t.capListen,
    watch: t.capWatch,
    speak: t.capSpeak,
    realtalk: t.capRealtalk,
    lookup: t.capLookup,
    words: t.capWords,
    progress: t.capProgress,
  };

  // Left and right move between tabs, as in any tab list.
  const onKey = (e: KeyboardEvent) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    const i = Math.max(0, TABS.indexOf(page));
    const next = (i + (e.key === "ArrowRight" ? 1 : TABS.length - 1)) % TABS.length;
    setPage(TABS[next]);
    tabs.current[next]?.focus();
  };

  return (
    <section className="tour wrap" aria-label={t.tourLabel}>
      <div className="tabs">
        <div className="tabs-in" role="tablist" aria-label={t.tourLabel} onKeyDown={onKey}>
          {TABS.map((p, i) => (
            <button
              key={p}
              ref={(el) => {
                tabs.current[i] = el;
              }}
              type="button"
              role="tab"
              className="tab"
              aria-selected={p === page}
              aria-controls="tour-window"
              tabIndex={p === page || (!TABS.includes(page) && i === 0) ? 0 : -1}
              onClick={() => setPage(p)}
            >
              {pageName(t, p)}
            </button>
          ))}
        </div>
      </div>
      <AppWindow id="tour-window" lang={lang} t={t} page={page} onPage={setPage} />
      <div className="caption" aria-live="polite">
        <h3>{pageName(t, page)}</h3>
        <p>{captions[page]}</p>
        <span className="hint-text">{t.tourHint}</span>
      </div>
    </section>
  );
}

const STEPS: Page[] = ["podcasts", "dictation", "words", "progress"];

/** How it works: four steps, and a window beside them that shows the step being read. */
function Walk({ lang, t }: { lang: Lang; t: Strings }) {
  const [step, setStep] = useState(0);
  const refs = useRef<(HTMLLIElement | null)[]>([]);

  useEffect(() => {
    const io = new IntersectionObserver(
      (es) => es.forEach((e) => e.isIntersecting && setStep(refs.current.indexOf(e.target as HTMLLIElement))),
      { rootMargin: "-45% 0px -45% 0px" },
    );
    refs.current.forEach((el) => el && io.observe(el));
    return () => io.disconnect();
  }, []);

  const steps = [
    [t.s1t, t.s1p],
    [t.s2t, t.s2p],
    [t.s3t, t.s3p],
    [t.s4t, t.s4p],
  ];

  return (
    <section className="section wrap" id="how" aria-labelledby="how-h">
      <div className="s-head">
        <span className="eyebrow">{t.howTitle}</span>
        <h2 id="how-h" className="d-lg">{t.walkTitle}</h2>
        <p className="lead">{t.walkSub}</p>
      </div>
      <div className="walk">
        <ol className="steps">
          {steps.map(([title, text], i) => (
            <li
              key={i}
              ref={(el) => {
                refs.current[i] = el;
              }}
              className={i === step ? "step on" : "step"}
            >
              <button type="button" onClick={() => setStep(i)} aria-pressed={i === step}>
                <span className="mono">{i + 1}.0</span>
                <h3>{title}</h3>
                <p>{text}</p>
              </button>
            </li>
          ))}
        </ol>
        <div className="sticky">
          <AppWindow lang={lang} t={t} page={STEPS[step]} />
        </div>
      </div>
    </section>
  );
}

/** Listening and speaking, each with a piece of its screen. */
function Features({ lang, t }: { lang: Lang; t: Strings }) {
  return (
    <section className="section wrap" id="features" aria-labelledby="features-h">
      <div className="s-head">
        <span className="eyebrow">{t.featEyebrow}</span>
        <h2 id="features-h" className="d-lg">{t.featTitle}</h2>
        <p className="lead">{t.featSub}</p>
      </div>
      <div className="bento">
        <article className="card c4">
          <div className="txt"><h3>{t.dicT}</h3><p>{t.dicP}</p></div>
          <Crop lang={lang} page="dictation" x={238} y={225} w={720} h={300} />
        </article>
        <article className="card c2">
          <div className="txt"><h3>{t.lisT}</h3><p>{t.lisP}</p></div>
          <Crop lang={lang} page="listen" x={236} y={40} w={520} h={420} />
        </article>
        <article className="card c4">
          <div className="txt"><h3>{t.watchT}</h3><p>{t.watchP}</p></div>
          <Crop lang={lang} page="watch" x={228} y={48} w={1044} h={426} />
        </article>
        <article className="card c2">
          <div className="txt"><h3>{t.ownT}</h3><p>{t.ownP}</p></div>
          <div className="chips">
            {["MP3", "M4A", "WAV", "MP4", "MOV"].map((f) => (
              <span key={f} className="chip">{f}</span>
            ))}
          </div>
        </article>
        <article className="card c6">
          <div className="txt"><h3>{t.pgLookup}</h3><p>{t.lookP}</p></div>
          <Crop lang={lang} page="lookup" x={204} y={110} w={1076} h={392} />
        </article>
        <article className="card c3">
          <div className="txt"><h3>{t.rtT}</h3><p>{t.rtShort}</p></div>
          <div className="said">
            {/* As in Real Talk's feedback; English in every language. */}
            <div><span className="eyebrow">{t.youSaid}</span><span className="was">Yesterday I go to the interview and it was very very long.</span></div>
            <div><span className="eyebrow">{t.saidBetter}</span><span className="now">I had that interview yesterday, and it went on forever.</span></div>
          </div>
        </article>
        <article className="card c3">
          <div className="txt"><h3>{t.spT}</h3><p>{t.spShort}</p></div>
          <Crop lang={lang} page="speak" x={225} y={100} w={760} h={330} />
        </article>
        <article className="card c3">
          <div className="txt"><h3>{t.phoneT}</h3><p>{t.dayPhoneP}</p></div>
          <div className="chips"><AppStore lang={lang} t={t} /></div>
        </article>
        <article className="card c3">
          <div className="txt"><h3>{t.deskT}</h3><p>{t.daySync}</p></div>
          <div className="chips">
            <span className="chip"><i className="dot" />{t.chipWords}</span>
            <span className="chip"><i className="dot" />{t.chipMissed}</span>
          </div>
        </article>
      </div>
    </section>
  );
}

/** Part of a screenshot: the box `x, y, w, h` of the app's 1280 × 800 window. */
function Crop({ lang, page, x, y, w, h }: { lang: Lang; page: Page; x: number; y: number; w: number; h: number }) {
  return (
    <div className="crop" style={{ aspectRatio: `${w} / ${h}` }} aria-hidden="true">
      <img
        src={`/shots/${lang}/${page}.webp`}
        alt=""
        loading="lazy"
        decoding="async"
        style={{ width: `${(1280 / w) * 100}%`, left: `${(-x / w) * 100}%`, top: `${(-y / h) * 100}%` }}
      />
    </div>
  );
}

/** Apple's own badge, unchanged as its rules ask, in the page's language. */
function AppStore({ lang, t }: { lang: Lang; t: Strings }) {
  return (
    <a className="badge" href={IPHONE}>
      <img src={`/badges/${lang}.svg`} alt={t.appStore} height={40} />
    </a>
  );
}

function Download({ href, os, primary, label }: { href: string; os: "mac" | "win"; primary: boolean; label: string }) {
  return (
    <a className={primary ? "btn btn-primary" : "btn"} href={href}>
      {os === "mac" ? (
        <svg viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d="M16.4 12.6c0-2.5 2-3.7 2.1-3.8-1.2-1.7-3-1.9-3.6-2-1.5-.2-3 .9-3.8.9-.8 0-2-.9-3.3-.9-1.7 0-3.3 1-4.2 2.6-1.8 3.1-.5 7.7 1.3 10.2.9 1.2 1.9 2.6 3.2 2.6 1.3-.1 1.8-.8 3.3-.8s2 .8 3.3.8c1.4 0 2.3-1.3 3.1-2.5 1-1.4 1.4-2.8 1.4-2.9 0 0-2.8-1.1-2.8-4.2zM14 5.2c.7-.8 1.2-2 1-3.2-1 0-2.3.7-3 1.5-.7.8-1.2 2-1.1 3.1 1.2.1 2.3-.6 3.1-1.4z" /></svg>
      ) : (
        <svg viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d="M3 5.5l7.4-1v7.1H3zM11.3 4.4L21 3v8.6h-9.7zM3 12.4h7.4v7.1L3 18.5zM11.3 12.4H21V21l-9.7-1.4z" /></svg>
      )}
      {label}
    </a>
  );
}
