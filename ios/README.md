# Eksigo for iPhone

The listening companion ([DESIGN.md](../docs/DESIGN.md) section 9): podcasts, the sentences missed in dictation on the
computer, word review, and Real Talk (section 2), which reviews the learner's own conversations. SwiftUI, iOS 18+, no third-party packages. The screens are P01–P22 on the design canvas, in
the native iOS look (design canvas N01–N27): system colours and font, plain content, Liquid Glass on the tab bar, bars and mini player, colour from the covers, light and dark.

## Run

Open `ios/Eksigo.xcodeproj` in Xcode, pick an iPhone simulator, press Run.

- **Try the screens without an account:** scheme → Run → Arguments → `-sample YES` fills the phone with made-up words
  and missed sentences, as if synced. `-tab library|talk|words|search` opens a tab; `-openReview YES` starts the word practice; `-openTalk 1|2|3` opens a made-up conversation, `-noTalks YES` shows Real Talk before the first one, `-recording YES` while it listens (without a microphone). The simulator can't recognise speech: `-transcriptsOnDisk YES` shows transcripts put by hand in the app's `Library/Application Support/transcripts/` (named like the download, see `Transcripts.swift`).
- **Sign in and sync without Apple or Google:** `ios/scripts/local-server.sh` runs the backend on this Mac with
  developer sign-in and points the simulator's debug build at it; then Listen › the round button at the top › Sign in to sync › *Developer sign-in
  (local server)*. `ios/scripts/local-server.sh off` points the app back at api.eksigo.com.
- **On your own iPhone:** `ios/scripts/run-on-phone.sh` builds and installs a 7-day build signed with a free Apple ID
  (no Sign in with Apple in that build).

## Test

```
xcodebuild test -project ios/Eksigo.xcodeproj -scheme Eksigo -destination 'platform=iOS Simulator,name=iPhone 17' -parallel-testing-enabled NO
```

The tests check that word review schedules exactly as the desktop's rs-fsrs (values from running the crate), the
review queue's rules, the sync bookkeeping (what is sent, what wins, another account), streaks, the marking of
missed words, Up Next (order, no repeats, kept between launches), how a transcript is cut into sentences, and Real Talk: the article, the checks on ChatGPT's answers and sign-in, and that the
work carries on after a limit, a lost connection or a closed app. `Resources/prompts.json` must be the same as `backend/app/prompts.json`: copy it after a change. CI runs them on pull requests that change `ios/` (`.github/workflows/ios.yml`).

## Layout

| Folder | What |
|---|---|
| `App/` | The tabs (Listen, Library, Real Talk, Words, Search; Me is the round button on Listen), the theme (iOS system colours, one indigo accent) and the shared pieces: rows, cards, buttons, swipe actions, the message at the bottom; cover art (`Cover.swift`: loaded once, cached in memory and on disk, the show's cover when an episode's own can't be had) |
| `Sync/` | Sync records as Swift values, the record store (SwiftData), `Syncer` (`POST /v1/sync`), figures for streaks and history |
| `Review/` | FSRS (a port of rs-fsrs), the review rules, the swipe-card practice |
| `RealTalk/` | The Real Talk tab: the microphone (`TalkRecorder`), speech into text (`TalkWriter`, Apple's `SpeechAnalyzer`), the work on each conversation and its files (`TalkStore`), what ChatGPT is asked and its answers checked (`Talk.swift`), the connection to the learner's ChatGPT (`ChatGPT.swift`) |
| `Listen/` | The Listen tab, the missed-sentence list |
| `Library/` | The Library tab: Up Next, downloads, missed sentences, history, the shows you follow |
| `Playback/` | `PlaybackCenter` (episodes on one `AVPlayer`, Up Next, downloads, lock screen), the players, the Up Next list, transcripts made on the phone (`Transcripts.swift`, Apple's `SpeechAnalyzer`) |
| `Discover/`, `Directory/` | The Search tab, show and episode pages; Apple's directory and charts, RSS, the learners list |
| `Me/` | Me, the Words tab, a word, History, Progress, Settings, Downloads, Account |
| `Account/` | Sign in with Apple and Google, the session token (and ChatGPT's) in the Keychain |

## How it fits with the desktop

- Everything from the computer arrives as sync records (docs/API.md, "Sync"): words, reviews, missed sentences,
  practice and practice days. The phone keeps each record as it came, so fields it doesn't know survive its changes.
- The phone makes `listen` records (the latest listen to each episode), `review` records and `day` records for its own
  listening and review time. In a `word` it changes only the card, due date and level, and the sentence's `practisedAt`.
- Missed sentences are a list to read. A saved word's sentence plays from the phone's download when it is the
  computer's file (the size in its `bytes`), else from the stream when that is the same file; otherwise it isn't played.
- Up Next stays on the phone (UserDefaults): the computer has no queue to share it with.
- Sync runs when the app opens or goes to the background, a few seconds after a review or a pause, and every ten
  minutes while it is open.
