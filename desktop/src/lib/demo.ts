// The build behind the screenshots on eksigo.com (`npm run build:demo`, then `npm run shots` in web/): these screens
// on the sample data. It opens straight into a lived-in app (no welcome, a transcribed episode half done, ChatGPT
// connected, Real Talk in use), in the language asked for and the dark look.

export const demo = import.meta.env.MODE === "demo";

/** The language asked for (`?lang=zh`), when it's one of the six. */
export function demoLanguage(): string | null {
  if (!demo) return null;
  try {
    return new URLSearchParams(location.search).get("lang");
  } catch {
    return null;
  }
}
