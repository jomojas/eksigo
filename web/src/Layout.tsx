import { LANGS, type Lang, type Strings } from "./i18n";

export const GITHUB = "https://github.com/jomojas/eksigo";

/** The Eksigo mark (brand/mark.svg): an open ring around a dot, like an ear turned towards one sound. */
export function Mark({ size = 22 }: { size?: number }) {
  return (
    <svg className="mark" viewBox="0 0 100 100" width={size} height={size} aria-hidden="true">
      <rect width="100" height="100" rx="22.5" fill="#fff" />
      <path d="M71.85 37.28A24 24 0 1 0 71.85 62.72" fill="none" stroke="#0b0b0d" strokeWidth="11" strokeLinecap="round" />
      <circle cx="51.5" cy="50" r="10" fill="#0b0b0d" />
    </svg>
  );
}

/** The header on every page: the name, the home page's sections, the language menu and Download. */
export function Header({ lang, t, setLang }: { lang: Lang; t: Strings; setLang: (l: Lang) => void }) {
  return (
    <header className="top">
      <div className="wrap top-in">
        <a className="logo" href="/"><Mark />Eksigo</a>
        <nav className="top-links">
          <a href="/#how">{t.howTitle}</a>
          <a href="/#features">{t.navFeatures}</a>
          <a href="/#faq">{t.faqTitle}</a>
          <a href={GITHUB}>GitHub</a>
        </nav>
        <span className="top-sep" aria-hidden="true" />
        <label className="lang">
          <span className="sr">{t.language}</span>
          <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="9" /><path d="M3 12h18M12 3c2.5 2.6 3.8 5.6 3.8 9s-1.3 6.4-3.8 9M12 3C9.5 5.6 8.2 8.6 8.2 12s1.3 6.4 3.8 9" /></svg>
          <select value={lang} onChange={(e) => setLang(e.target.value as Lang)}>
            {LANGS.map(([code, name]) => (
              <option key={code} value={code}>{name}</option>
            ))}
          </select>
        </label>
        <a className="btn btn-sm btn-inverse" href="/#download">{t.download}</a>
      </div>
    </header>
  );
}

export function Footer({ t }: { t: Strings }) {
  return (
    <footer className="foot">
      <div className="wrap foot-in">
        <a className="logo" href="/"><Mark />Eksigo</a>
        <div>
          <h4>{t.footProduct}</h4>
          <ul>
            <li><a href="/#how">{t.howTitle}</a></li>
            <li><a href="/#features">{t.dicT}</a></li>
            <li><a href="/#features">{t.rtT}</a></li>
            <li><a href="/#download">{t.download}</a></li>
          </ul>
        </div>
        <div>
          <h4>{t.footResources}</h4>
          <ul>
            <li><a href={GITHUB}>GitHub</a></li>
            <li><a href={`${GITHUB}/releases`}>{t.releases}</a></li>
            <li><a href="/support.html">{t.contact}</a></li>
          </ul>
        </div>
        <div>
          <h4>{t.footLegal}</h4>
          <ul>
            <li><a href="/privacy.html">{t.privacy}</a></li>
            <li><a href="/terms.html">{t.terms}</a></li>
          </ul>
        </div>
      </div>
    </footer>
  );
}
