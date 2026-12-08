import { useEffect, useRef, useState } from "react";
import type { Lang, Strings } from "./i18n";

// Screenshots of the desktop app on its sample data (public/shots/<lang>/<page>.webp, made by `npm run shots`), in a
// window whose sidebar can be clicked: each item shows that page, as it would in the app. Nothing else on the
// screenshot does anything.

export const PAGES = ["today", "podcasts", "library", "dictation", "listen", "speak", "realtalk", "words", "progress"] as const;
export type Page = (typeof PAGES)[number];

/** The sidebar items, by where the app draws them in its 1280 × 800 window (the middle of each row). */
const SIDEBAR: [Page, number][] = [
  ["today", 128],
  ["podcasts", 159],
  ["library", 190],
  ["words", 221],
  ["progress", 252],
  ["realtalk", 283],
  ["dictation", 349], // "In progress": the episode being dictated
];

export function pageName(t: Strings, p: Page): string {
  const names: Record<Page, string> = {
    today: t.pgToday,
    podcasts: t.pgPodcasts,
    library: t.pgLibrary,
    dictation: t.dicT,
    listen: t.lisT,
    speak: t.spT,
    realtalk: t.rtT,
    words: t.pgWords,
    progress: t.pgProgress,
  };
  return names[p];
}

export function AppWindow({
  lang,
  t,
  page,
  onPage,
  id,
}: {
  lang: Lang;
  t: Strings;
  page: Page;
  /** Leave out for a window whose sidebar can't be clicked. */
  onPage?: (p: Page) => void;
  id?: string;
}) {
  const screen = useRef<HTMLDivElement>(null);
  // The page being shown first loads alone; the rest follow once it has, so switching is instant.
  const [rest, setRest] = useState(false);
  const [hint, setHint] = useState(false);

  // The first time the window is on screen, the clickable rows light up once.
  useEffect(() => {
    if (!onPage || !screen.current || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const io = new IntersectionObserver(
      ([e]) => {
        if (!e.isIntersecting) return;
        io.disconnect();
        setHint(true);
      },
      { threshold: 0.5 },
    );
    io.observe(screen.current);
    return () => io.disconnect();
  }, [onPage]);

  return (
    <div className="app" id={id}>
      <div className="app-screen" ref={screen}>
        {PAGES.map((p) =>
          p === page || rest ? (
            <img
              key={`${lang}-${p}`}
              src={`/shots/${lang}/${p}.webp`}
              alt={p === page ? t.tourAlt.replace("{page}", pageName(t, p)) : ""}
              aria-hidden={p === page ? undefined : true}
              className={p === page ? "on" : undefined}
              width={1280}
              height={800}
              decoding="async"
              onLoad={p === page ? () => setRest(true) : undefined}
            />
          ) : null,
        )}
        {onPage &&
          SIDEBAR.map(([p, y], i) => (
            <button
              key={p}
              type="button"
              className={hint ? "hot hint" : "hot"}
              style={{ top: `${((y - 15) / 800) * 100}%`, animationDelay: `${i * 120}ms` }}
              aria-label={pageName(t, p)}
              aria-pressed={p === page}
              onClick={() => onPage(p)}
            />
          ))}
      </div>
    </div>
  );
}
