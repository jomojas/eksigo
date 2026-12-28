// The app screenshots on the home page (public/shots/<lang>/<page>.webp): the desktop interface on its sample data,
// in each of the six languages. A page taller than the window also gets <page>-full.webp, the whole page under the
// top bar, so the website can scroll it; src/shots.json says where that area is and how big each one is. A side
// panel beside the page (.insp) stays put in the app while the page scrolls, so it's left out of the tall picture
// and the website keeps it from the normal one.
// Run after changing the desktop interface or its sample data:
//
//   (cd ../desktop && npm run build:demo) && npm run shots
//
// Needs Google Chrome (or CHROME=/path/to/chrome) and cwebp (brew install webp).

import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, existsSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, resolve } from "node:path";
import { chromium } from "playwright-core";

const ROOT = resolve(import.meta.dirname, "..");
const BUILD = resolve(ROOT, "../desktop/dist-demo");
const OUT = join(ROOT, "public/shots");
const MANIFEST = join(ROOT, "src/shots.json");
const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const LANGS = ["en", "zh", "ja", "ko", "fr", "es"];
// Kept in step with PAGES in src/AppWindow.tsx: the page's route, and what to do on it before the picture.
const PAGES = {
  today: ["today"],
  podcasts: ["podcasts"],
  library: ["library"],
  // The last word is the one shown; the others are in "Looked up lately".
  lookup: [
    "look-up",
    async (page) => {
      for (const words of ["call it a day", "on the fence", "I can't put my finger on it", "held up"]) {
        await page.locator(".input-lg input").fill(words);
        await page.keyboard.press("Enter");
        await page.waitForTimeout(400);
      }
      // The field to ask more comes when the answer is complete.
      await page.locator(".lookup-foot textarea").waitFor();
      await page.evaluate(() => document.activeElement?.blur());
    },
  ],
  words: ["words"],
  progress: ["progress"],
  realtalk: ["real-talk/2"],
  dictation: ["library/1/dictation"],
  listen: ["library/1/listen"],
  speak: ["library/1/speak"],
  // The sample video: its subtitle shown (S) and a word in it picked, so the word card is open.
  watch: [
    "library/5/listen",
    async (page) => {
      await page.keyboard.press("s");
      await page.waitForTimeout(300);
      await page.locator(".subtitle p span", { hasText: /^freezes$/ }).first().dblclick();
      await page.mouse.move(640, 790);
      await page.waitForTimeout(1200);
    },
  ],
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

const webp = (png, out) => {
  execFileSync("cwebp", ["-quiet", "-q", "80", png, "-o", out]);
  rmSync(png);
};
// The scrolling area under the top bar, its height with everything in it, and the width that scrolls: up to a
// side panel, if there is one.
const contentBox = () =>
  page.evaluate(() => {
    const c = document.querySelector(".content");
    const r = c.getBoundingClientRect();
    const panel = c.querySelector(".insp")?.getBoundingClientRect();
    return { x: r.x, y: r.y, w: r.width, h: c.clientHeight, full: c.scrollHeight, scrolls: panel ? panel.x - r.x : r.width };
  });

let content = null;
const tall = {};
for (const lang of LANGS) {
  const dir = join(OUT, lang);
  mkdirSync(dir, { recursive: true });
  tall[lang] = {};
  for (const [name, [route, prepare]] of Object.entries(PAGES)) {
    // A fresh load for each page, so the sample data starts the same every time.
    await page.goto(`http://localhost:${port}/?lang=${lang}#/${route}`);
    await page.reload();
    await page.waitForTimeout(1500);
    if (prepare) await prepare(page);
    let png = join(dir, `${name}.png`);
    await page.screenshot({ path: png });
    webp(png, join(dir, `${name}.webp`));
    rmSync(join(dir, `${name}-full.webp`), { force: true });

    const box = await contentBox();
    content ??= { x: box.x, y: box.y, w: box.w, h: box.h };
    if (box.x !== content.x || box.y !== content.y || box.h !== content.h) throw new Error(`${lang}/${name}: the page area moved`);
    if (box.full <= box.h + 1) continue;
    // Taller than the window: the window made tall enough to hold all of it, and only the part that scrolls kept.
    await page.setViewportSize({ width: 1280, height: 800 + (box.full - box.h) });
    await page.waitForTimeout(500);
    const all = await contentBox();
    if (Math.abs(all.scrolls - box.scrolls) > 0.5) throw new Error(`${lang}/${name}: the side panel moved in the tall window`);
    png = join(dir, `${name}-full.png`);
    await page.screenshot({ path: png, clip: { x: all.x, y: all.y, width: box.scrolls, height: all.full } });
    webp(png, join(dir, `${name}-full.webp`));
    tall[lang][name] = { w: box.scrolls, h: all.full };
    await page.setViewportSize({ width: 1280, height: 800 });
  }
  console.log(lang, "done");
}

writeFileSync(MANIFEST, JSON.stringify({ width: 1280, height: 800, content, tall }, null, 2) + "\n");

await browser.close();
server.close();
if (errors.length) {
  console.error(errors.join("\n"));
  process.exit(1);
}
