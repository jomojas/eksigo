import { useEffect, useRef, useState, type ReactNode } from "react";
import type { Lang, Strings } from "./i18n";

// The real desktop interface on its sample data (desktop `npm run build:demo`, served at /demo/), in a window on the
// page. It loads only when it's about to come into view, and only where there's room for a desktop window and a
// pointer to use it with; phones and small windows see the animated film instead (`fallback`).

const WIDE = "(min-width: 960px) and (pointer: fine)";

function useWide() {
  const [wide, setWide] = useState(() => typeof window !== "undefined" && window.matchMedia(WIDE).matches);
  useEffect(() => {
    const m = window.matchMedia(WIDE);
    const on = () => setWide(m.matches);
    m.addEventListener("change", on);
    return () => m.removeEventListener("change", on);
  }, []);
  return wide;
}

export function Demo({ lang, t, fallback }: { lang: Lang; t: Strings; fallback: ReactNode }) {
  const wide = useWide();
  const frame = useRef<HTMLDivElement>(null);
  const [near, setNear] = useState(false);

  useEffect(() => {
    if (!wide || near || !frame.current) return;
    const io = new IntersectionObserver(([e]) => e.isIntersecting && setNear(true), { rootMargin: "600px 0px" });
    io.observe(frame.current);
    return () => io.disconnect();
  }, [wide, near]);

  const src = `/demo/?lang=${lang}`;

  return (
    <section id="try" className="try" aria-labelledby="try-h">
      <div className="wrap try-head">
        <h2 id="try-h">{t.tryTitle}</h2>
        <p>{wide ? t.trySub : t.trySubPhone}</p>
      </div>
      {wide ? (
        <div className="wrap">
          <div className="win" ref={frame}>
            <div className="win-bar">
              <span className="win-lights" aria-hidden="true">
                <i />
                <i />
                <i />
              </span>
              <span className="win-title">Eksigo</span>
              <a className="win-open" href={src} target="_blank" rel="noopener">
                {t.tryOpen}
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 01-1 1H5a1 1 0 01-1-1V7a1 1 0 011-1h5" />
                </svg>
              </a>
            </div>
            {near ? (
              <iframe key={lang} className="win-app" src={src} title={t.tryFrame} />
            ) : (
              <div className="win-app win-wait" aria-hidden="true" />
            )}
          </div>
          <p className="try-note">{t.tryNote}</p>
        </div>
      ) : (
        fallback
      )}
    </section>
  );
}
