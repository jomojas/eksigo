import { useEffect, useRef, useState } from "react";
import type { Lang, Strings } from "./i18n";
import shots from "./shots.json";

// Screenshots of the desktop app on its sample data (public/shots/<lang>/<page>.webp, made by `npm run shots`), in a
// window whose sidebar can be clicked: each item shows that page, as it would in the app. A page taller than the
// window scrolls under its top bar, as in the app (<page>-full.webp). Nothing else on the screenshot does anything:
// a click there is only a click.

export const PAGES = ["today", "podcasts", "library", "dictation", "listen", "watch", "speak", "realtalk", "lookup", "words", "progress"] as const;
export type Page = (typeof PAGES)[number];

/** The sidebar items, by where the app draws them in its 1280 × 800 window (the middle of each row). */
const SIDEBAR: [Page, number][] = [
  ["today", 128],
  ["podcasts", 159],
  ["library", 190],
  ["lookup", 221],
  ["words", 252],
  ["progress", 283],
  ["realtalk", 314],
  ["dictation", 380], // "In progress": the episode being dictated
];

export function pageName(t: Strings, p: Page): string {
  const names: Record<Page, string> = {
    today: t.pgToday,
    podcasts: t.pgPodcasts,
    library: t.pgLibrary,
    dictation: t.dicT,
    listen: t.lisT,
    watch: t.watchT,
    speak: t.spT,
    realtalk: t.rtT,
    lookup: t.pgLookup,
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
  const tall: { w: number; h: number } | undefined = (shots.tall as Record<string, Record<string, { w: number; h: number }>>)[lang]?.[page];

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
              draggable={false}
              onLoad={p === page ? () => setRest(true) : undefined}
            />
          ) : null,
        )}
        {tall && <Scroll key={`${lang}-${page}`} src={`/shots/${lang}/${page}-full.webp`} size={tall} label={t.tourScroll.replace("{page}", pageName(t, page))} />}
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

const { content } = shots;
const pct = (n: number, of: number) => `${(n / of) * 100}%`;

/** The page under the top bar, all of it, scrolling in the place the app scrolls it (beside a side panel, which
 * stays put as in the app). It starts exactly as the screenshot under it, so it can arrive whenever it loads. It can
 * be focused, so the keyboard scrolls it too. */
function Scroll({ src, size, label }: { src: string; size: { w: number; h: number }; label: string }) {
  const [end, setEnd] = useState(false);
  const box = { left: pct(content.x, shots.width), top: pct(content.y, shots.height), width: pct(size.w, shots.width), height: pct(content.h, shots.height) };
  return (
    <>
      <div
        className="app-scroll"
        style={box}
        tabIndex={0}
        role="region"
        aria-label={label}
        onScroll={(e) => {
          const el = e.currentTarget;
          setEnd(el.scrollTop + el.clientHeight >= el.scrollHeight - 2);
        }}
      >
        <img src={src} alt="" width={Math.round(size.w)} height={size.h} decoding="async" draggable={false} />
      </div>
      {/* More below: a shade over the bottom of the page, until it's scrolled to the end. */}
      <div className={end ? "app-more end" : "app-more"} style={{ left: box.left, width: box.width, top: `calc(${box.top} + ${box.height} - 8%)`, height: "8%" }} aria-hidden="true" />
    </>
  );
}
