# Website

eksigo.com: the home page (a live demo of the desktop app, how it works, iPhone and computer, the two listening modes, speaking, questions, downloads) and the privacy policy, terms of use and support pages. React and Vite; English by default, the page text in six languages, the legal pages in English and Chinese.

- `npm run dev` previews it.
- `npm run build` writes the static pages to `../site`, which the deploy job (`.github/workflows/backend.yml`) builds and copies to the VPS. `site/` is build output and not committed.
- The demo is the real desktop interface on its sample data (`desktop/src/lib/sample.ts`, demo mode in `desktop/src/lib/demo.ts`). `npm run build:demo` in `desktop/` writes it to `../site/demo`, and the home page shows it in a window (`src/Demo.tsx`) on computers; phones see the animated film (`src/Film.tsx`). To preview both: build the demo, then `npm run build && npx vite preview` here.
- The sample data is made up (shows, covers, episode text), so the demo never shows a real show's name or words. Keep it that way.
- The download buttons point at `releases/latest/download/Eksigo-mac.dmg` and `Eksigo-windows.exe`; the release workflow uploads the installers under those names.
- The privacy policy follows docs/DESIGN.md, "Privacy policy facts": change both together.
