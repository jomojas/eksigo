"""The page a browser tab ends on (signed in, paid), where it sends the learner back to the app."""

import html


def page(ok: bool, title: str, text: str, foot: str = "") -> str:
    """Matches the app's look (design D15). Light or dark follows the computer."""
    mark = '<path d="M4 12l5 5L20 6"/>' if ok else '<path d="M6 6l12 12M18 6L6 18"/>'
    foot = f'<p class="foot">{html.escape(foot, quote=False)}</p>' if foot else ""
    return f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>{html.escape(title, quote=False)} · Eksigo</title>
<style>
:root{{--canvas:#fcfcfd;--surface-2:#efeff2;--hairline-strong:#d2d2d9;--ink:#121316;--ink-muted:#3a3d44;--ink-tertiary:#9a9da5;
--ok:#1f8a3a;--bad:#d33f45;color-scheme:light dark}}
@media (prefers-color-scheme:dark){{:root{{--canvas:#010102;--surface-2:#141516;--hairline-strong:#34343a;--ink:#f7f8f8;
--ink-muted:#d0d6e0;--ink-tertiary:#62666d;--ok:#27a644;--bad:#eb5757}}}}
body{{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:var(--canvas);
color:var(--ink-muted);font-family:Inter,-apple-system,system-ui,"Segoe UI",Roboto,sans-serif;-webkit-font-smoothing:antialiased}}
main{{max-width:440px;padding:24px 16px;display:flex;flex-direction:column;align-items:center;text-align:center;gap:14px}}
.ws{{font:600 18px/1 inherit;letter-spacing:-0.3px;color:var(--ink);padding-bottom:18px}}
.mark{{width:52px;height:52px;border-radius:9999px;display:flex;align-items:center;justify-content:center;
background:var(--surface-2);border:1px solid var(--hairline-strong);color:var(--{"ok" if ok else "bad"})}}
h1{{margin:0;font-size:28px;line-height:1.2;font-weight:600;letter-spacing:-0.7px;color:var(--ink)}}
p{{margin:0;font-size:15px;line-height:1.55}}
.foot{{font-size:12px;color:var(--ink-tertiary);margin-top:18px}}
</style></head>
<body><main>
<div class="ws">Eksigo</div>
<div class="mark"><svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{mark}</svg></div>
<h1>{html.escape(title, quote=False)}</h1>
<p>{html.escape(text, quote=False)}</p>
{foot}
</main></body></html>"""
