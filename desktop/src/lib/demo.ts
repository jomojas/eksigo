// The demo on eksigo.com (`npm run build:demo`): these screens on the sample data, inside the home page. It opens
// straight into a lived-in app (no welcome, a transcribed episode half done, ChatGPT connected, Real Talk in use),
// in the page's language and the page's dark look, and sentences are read aloud by the browser's own voice.

export const demo = import.meta.env.MODE === "demo";

/** The language the home page asks for (`?lang=zh`), when it's one of the six. */
export function demoLanguage(): string | null {
  if (!demo) return null;
  try {
    return new URLSearchParams(location.search).get("lang");
  } catch {
    return null;
  }
}
