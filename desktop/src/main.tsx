import React from "react";
import ReactDOM from "react-dom/client";
import { createHashRouter, Navigate, RouterProvider } from "react-router";

import "@fontsource/inter/400.css";
import "@fontsource/inter/500.css";
import "@fontsource/inter/600.css";
import "@fontsource/jetbrains-mono/400.css";
import "./styles/tokens.css";
import "./styles/app.css";

import { Shell } from "./components/Shell";
import { DownloadsProvider } from "./lib/downloads";
import { ThemeProvider } from "./lib/theme";
import { TranscriptsProvider } from "./lib/transcripts";
import { useLanguageKey } from "./lib/i18n";
import { DictationScreen } from "./pages/Dictation";
import { ListenScreen } from "./pages/Listen";
import { MissedScreen } from "./pages/Missed";
import { ReviewScreen } from "./pages/Review";
import { EpisodeScreen } from "./pages/Episode";
import { Library } from "./pages/Library";
import { Progress } from "./pages/Progress";
import { Today } from "./pages/Today";
import { Words } from "./pages/Words";
import { LookUp } from "./pages/LookUp";
import { Podcasts } from "./pages/Podcasts";
import { Settings } from "./pages/Settings";
import { Practice } from "./pages/Practice";
import { ShowScreen } from "./pages/Show";
import { SpeakPartScreen, SpeakScreen } from "./pages/Speak";
import { ConversationScreen, RealTalk } from "./pages/RealTalk";

const router = createHashRouter([
  {
    element: <Shell />,
    children: [
      { index: true, element: <Navigate to="/today" replace /> },
      { path: "today", element: <Today /> },
      { path: "missed", element: <MissedScreen /> },
      { path: "podcasts", element: <Podcasts /> },
      { path: "podcasts/show/:showId", element: <ShowScreen /> },
      { path: "podcasts/episode/:episodeId", element: <EpisodeScreen from="podcasts" /> },
      { path: "library", element: <Library /> },
      { path: "library/:itemId", element: <EpisodeScreen from="library" /> },
      { path: "library/:itemId/dictation", element: <DictationScreen /> },
      { path: "library/:itemId/listen", element: <ListenScreen /> },
      { path: "library/:itemId/review/:attemptId", element: <ReviewScreen /> },
      { path: "library/:itemId/speak", element: <SpeakScreen /> },
      { path: "library/:itemId/speak/:part", element: <SpeakPartScreen /> },
      { path: "library/:itemId/speak/:part/try/:tryId", element: <SpeakPartScreen /> },
      { path: "look-up", element: <LookUp /> },
      { path: "words", element: <Words /> },
      { path: "words/practice", element: <Practice /> },
      { path: "progress", element: <Progress /> },
      { path: "real-talk", element: <RealTalk /> },
      { path: "real-talk/:id", element: <ConversationScreen /> },
      { path: "settings", element: <Settings /> },
    ],
  },
]);

// The Mac's web view goes back a page on Backspace outside a text field: easy to hit while editing a question
// whose field has just lost focus. Pages that use Backspace themselves (Library: remove) still get the key.
document.addEventListener("keydown", (e) => {
  if (e.key !== "Backspace") return;
  const t = e.target as HTMLElement | null;
  if (t?.closest?.("input, textarea, select, [contenteditable]")) return;
  e.preventDefault();
});

/** A new language (Settings › General) draws every page again; the page stays where it is. */
function App() {
  const lang = useLanguageKey();
  return <RouterProvider key={lang} router={router} />;
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <ThemeProvider>
      <DownloadsProvider>
        <TranscriptsProvider>
          <App />
        </TranscriptsProvider>
      </DownloadsProvider>
    </ThemeProvider>
  </React.StrictMode>,
);
