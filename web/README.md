# Website

eksigo.com: the home page (the app's screens, how it works, listening and speaking, questions, downloads) and the privacy policy, terms of use and support pages. React and Vite; English by default, the page text in six languages, the legal pages in English and Chinese.

- `npm run dev` previews it.
- `npm run build` writes the static pages to `../site`, which the deploy job (`.github/workflows/backend.yml`) builds and copies to the VPS. `site/` is build output and not committed.
- The home page shows the app as screenshots in a window (`src/AppWindow.tsx`): the tabs above it and the rows of its sidebar switch between them, a page taller than the window scrolls under the app's top bar (`<page>-full.webp`, sized by `src/shots.json`), and nothing else on them does anything when clicked. They are the real desktop interface on its sample data (`desktop/src/lib/sample.ts`, demo mode in `desktop/src/lib/demo.ts`), one set per language, in `public/shots/<lang>/`. After changing the desktop interface or its sample data, make them again: `npm run build:demo` in `desktop/`, then `npm run shots` here (needs Google Chrome and `cwebp`, from `brew install webp`). The sidebar's clickable rows are placed by where the app draws them (`SIDEBAR` in `src/AppWindow.tsx`): move them if the sidebar changes.
- The sample data is made up (shows, covers, episode text, and the video, which is only a drawn picture: `desktop/src/assets/sample-video.svg`), so the screenshots never show a real show's name or words. Keep it that way.
- The download buttons point at `releases/latest/download/Eksigo-mac.dmg` and `Eksigo-windows.exe`; the release workflow uploads the installers under those names.
- The Discord button beside them uses a permanent invite to our server (`DISCORD` in `src/App.tsx`). If that invite is ever deleted in Discord, make a new one that never expires and change it there.
- The privacy policy follows docs/DESIGN.md, "Privacy policy facts": change both together.
