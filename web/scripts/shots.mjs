// The app screenshots on the home page (public/shots/<lang>/<page>.webp): the desktop interface on its sample data,
// in each of the six languages. Run after changing the desktop interface or its sample data:
//
//   (cd ../desktop && npm run build:demo) && npm run shots
//
// Needs Google Chrome (or CHROME=/path/to/chrome) and cwebp (brew install webp).

import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, existsSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, resolve } from "node:path";
import { chromium } from "playwright-core";

const ROOT = resolve(import.meta.dirname, "..");
const BUILD = resolve(ROOT, "../desktop/dist-demo");
const OUT = join(ROOT, "public/shots");
const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const LANGS = ["en", "zh", "ja", "ko", "fr", "es"];
// Kept in step with PAGES in src/AppWindow.tsx.
const PAGES = {
  today: "today",
  podcasts: "podcasts",
  library: "library",
  words: "words",
  progress: "progress",
  realtalk: "real-talk/2",
  dictation: "library/1/dictation",
  listen: "library/1/listen",
  speak: "library/1/speak",
};

if (!existsSync(BUILD)) throw new Error("No desktop/dist-demo: run `npm run build:demo` in desktop/ first.");

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".json": "application/json", ".wasm": "application/wasm" };
const server = createServer((req, res) => {
  const path = decodeURIComponent(new URL(req.url, "http://x").pathname);
  const file = join(BUILD, path === "/" ? "index.html" : path);
  try {
    const body = readFileSync(file);
    res.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" });
    res.end(body);
  } catch {
    res.writeHead(404).end();
  }
}).listen(0);
const port = server.address().port;

const browser = await chromium.launch({ executablePath: CHROME });
const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 2 });
const errors = [];
page.on("pageerror", (e) => errors.push(e.message));

for (const lang of LANGS) {
  const dir = join(OUT, lang);
  mkdirSync(dir, { recursive: true });
  for (const [name, route] of Object.entries(PAGES)) {
    // A fresh load for each page, so the sample data starts the same every time.
    await page.goto(`http://localhost:${port}/?lang=${lang}#/${route}`);
    await page.reload();
    await page.waitForTimeout(1500);
    const png = join(dir, `${name}.png`);
    await page.screenshot({ path: png });
    execFileSync("cwebp", ["-quiet", "-q", "80", png, "-o", join(dir, `${name}.webp`)]);
    rmSync(png);
  }
  console.log(lang, "done");
}

await browser.close();
server.close();
if (errors.length) {
  console.error(errors.join("\n"));
  process.exit(1);
}
