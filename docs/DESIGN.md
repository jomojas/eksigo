# Eksigo — Design

An open-source English listening practice system for learners (Chinese speakers first; the interface also in Japanese, Korean, Spanish and French):
- **Desktop app (Windows and Mac): dictation.** At night, the learner settles in and dictates an episode they listened to that day, sentence by sentence, then reviews their mistakes. Transcription runs on the computer, so the core is free.
- **iPhone app: listening companion.** By day, a free podcast player. It also shows last night's missed sentences and reviews saved words.
- **Server:** accounts, sync of small text between the two, and an optional paid service, Eksigo AI, for learners without a ChatGPT plan.

Status: redesigned 2026-11-10. The previous design (Breakdown on the iPhone, built until 2026-11-08) lives in the private repository `jomojas/english-audio-breakdown` (tag `v1-breakdown`, design in its `docs/archive/DESIGN-v1.md`). This repository starts fresh: v1 code is copied over only where it still fits (section 13, step 1). Decisions go here before any code is written.

---

## 1. Why the change

The owner used the iPhone app every day and found that Breakdown is not real practice:
- **Focus.** People listen while commuting or walking, when they can't concentrate. Explaining every hard sentence doesn't help if the listener isn't really listening.
- **Accuracy.** The LLM has to guess which sentences are hard for this listener, and that guess was often wrong.

Dictation fixes both. The learner sits down at night, plays each sentence and types what they heard. Their own mistakes show what they can't hear, so nothing has to be guessed. Typing needs a keyboard and a desk, so this belongs on a laptop. Dictation also works better on an episode the learner already knows: they have heard it during the day, know what it's about and roughly where they got lost.

So:
- **Day, on the phone:** listen to episodes you choose. Review last night's mistakes and saved words.
- **Night, on the laptop:** dictate today's episode, review the mistakes, practise speaking, save words.

Many desktop dictation apps exist, so making money is not the goal. The project becomes open source, and the optional, paid Eksigo AI covers the AI and server costs (section 6).

---

## 2. Desktop app: the workflow

**Platforms:** Windows and Mac, built with **Tauri 2** (TypeScript and React interface, Rust core). It is lighter than Electron, and the Rust side runs whisper.cpp and keeps sign-in tokens in the system's secure store. Code in `desktop/`.

**The desktop app works on its own.** It has its own podcast search, RSS and downloads, so the phone is a bonus, not a requirement. Android users with a Windows or Mac computer lose only the daytime sync.

**First launch (about one minute; v0.1 decided 2026-11-12):**
1. *Which language do you speak?* The language word meanings are shown in, your computer's language already chosen. The interface itself is English in v0.1; translating it comes later, and this step will then set both.
2. *The speech model:* Fast (150 MB), with Accurate shown as *Later* until it arrives. It downloads in the background, in the status bar, while the learner carries on; if it fails, the first transcription downloads it again.
3. Later: AI (*None for now* / *Sign in with ChatGPT* / *Eksigo AI*), added as a step once there's AI to set up. Everything except the AI features in section 5 works without it.
4. Later: sign-in, optional, only for syncing with the phone. Apple or Google, the same accounts as the iPhone app. Sign in with Apple on Windows uses Apple's web sign-in (needs a Services ID and a return URL on the server).

The welcome shows once; the app remembers it in its own database, so updates don't show it again.

**Navigation (decided 2026-11-10).** Sidebar: Today, Podcasts, Library, Look up (added 2026-12-28), My words, Progress, then an *In progress* list of unfinished episodes, and Settings at the bottom. Every piece of audio lives in the Library, so Dictation is not a sidebar item: it opens from Today, Podcasts, the Library or *In progress*, the sidebar keeps **Library** selected, and the top bar shows the path (`Library / show / episode`).
- **Today:** one large Continue card for the unfinished episode practised last (*Resume at sentence N*, `Enter`); the other unfinished ones are in the sidebar's *In progress*. Then *Heard on your phone today* (needs the phone app and an account, later) and *New from your shows*: from each subscribed show its newest episode not yet started, at most three, newest first, with **Practise** (downloads it and opens dictation). Subscribed feeds are read again once per run of the app when older than six hours. On the right, *This week*: the day streak, time practised, a bar for each of the last seven days (the day under the mouse, else today, is written out below), and My words (due, new to start today, started this week, *Practise N words*, `P`).
- **Podcasts:** search (Apple podcast directory) or paste an RSS link; *Your shows*; recommendations (*Good for learners*, a short list we choose, plus Apple's top charts by country and category). → **Show** page: description, Subscribe, the episode list with each episode's practice status. → **Episode** page.
- **Library:** everything that can be practised: downloaded episodes **and the learner's own audio or video files** (Add audio or drag and drop; MP3, M4A, WAV, MP4; they stay on the computer and are transcribed by local Whisper). Each row shows the source, length, progress (*Not started*, *31/100*, *Finished*), accuracy and when it was last practised. Filters replace a separate History page.
- **Episode page** (the same page from Podcasts or the Library): two ways in, **Dictate** (*Start dictation*, *Resume dictation at 32* or *Dictate again*) and **Listen** (`L`), each with a line saying what it is; the transcript's progress; and every past attempt with its results.
- **Practise** on an episode that isn't downloaded downloads it and opens Dictation; transcription starts in the background.
- **Settings** is a page in the main area, like VS Code (`Ctrl+,`), with its own section list and search; changes save as they are made. Sections (built 2026-11-12): General (theme), Dictation (the playback defaults), Speech model, Dictionaries (*Word meanings in*, and each language's dictionary downloaded, updated or removed), Storage (space taken by downloaded episodes, the speech model, dictionaries and the database, with the data folder; the learner's own files are never copied), Shortcuts (the full list, not yet changeable), About (version, credits and licences). AI and Account and sync are listed as *later*. The next sentence always waits for `Tab`; there is no setting to play it by itself.

**Starting an episode:** dictation starts after about 30 seconds while transcription continues in the background (section 3).

**Listen (decided 2026-11-13, design D07).** The everyday way in, for learners who aren't preparing for a test and won't type a whole episode. The episode plays straight through, starting as soon as the page opens; its sentences are listed with the one being heard highlighted and kept in view, but **hidden by default**: each shows as grey bars, one per word and as long as the word, which darken as the words are spoken. The learner tests their ears first, then shows what they want to read.
- `S` (or the row's *Show*) shows or hides the sentence being heard; **Hidden · All shown** above the list (`Shift+S`) shows or hides them all. A sentence once shown **stays shown** as playback moves on. Hidden is the default every time; the choice isn't remembered.
- `↑ ↓` go to the sentence before or after and play it from its start; `R` replays the sentence; `Space` plays or pauses; `← →` 5 seconds; the speed as in dictation.
- Selecting words in a shown sentence opens the same dictionary card as the results, docked in the right panel; playback pauses while it's open and carries on when it closes. Words saved here keep their sentence and audio like any other, and are listed under *Saved while listening*.
- **Carries on where it was left (decided 2026-11-21).** The position is saved as playback stops and every 15 seconds. Opening the page again picks up there, with a line *Picking up from 42:10, where you stopped last time* and **Start over**. Left in the first 5 seconds or the last 15, it starts from the beginning. Opened from My words, it starts at that sentence.
- The panel also shows *Shown so far* and *Listened today*. Time listening counts towards the streak and Progress (kind `listening`), like dictation; accuracy stays dictation only.
- Opening a word's sentence from My words opens Listen there, with that sentence shown. No transcript yet: Listen starts it, and the audio plays meanwhile.

**Watch (decided 2026-11-21).** The learner's own videos (MP4, MOV, M4V) are the same page, called *Watch*. The file stays where it is; only that one file is opened to the window, when its page opens. Whisper transcribes the sound as for audio, and dictation works on it the same way.

**Moved or deleted own files (decided 2026-12-01).** Own files (audio or video) stay where they are, so the learner can move or delete them. The progress stays in Eksigo either way. When a file is gone, Eksigo looks for it by itself, at start-up and when a page shows it missing: a file with the same name and size in the folder it was in (or the nearest one still there) and in Downloads, Desktop, Documents, Movies, Music and Videos, a few folders deep. Exactly one match reconnects it; two or more are left alone. Adding the same file again (same name and size) also reconnects it rather than starting over. Otherwise the episode, Dictation and Listen/Watch pages say *This file was moved or deleted. Your progress is saved.* with **Find the file…** (accepted only if it's the same length, within two seconds, so the sentences still line up) and **Remove from Library** (asks first; the progress goes with it, the file itself is never deleted). The sidebar's *In progress* marks such an item with a warning sign. Later: macOS bookmarks, which follow a file moved on the same disk.
- **Long videos stay smooth (2026-12-23).** Listen and Watch draw only the sentences near the visible part, in groups of 20; the others are empty space of the same height until they come near. With all 2,554 sentences of a 2 h 45 min video on the page, about 40% of the video's frames were dropped.
- Watch doesn't start by itself: it shows the video's **thumbnail** with a Play button. The thumbnail is the cover picture stored in the file, or else a frame a second in (further in if that one is dark). It is made once, kept in the database as a small JPEG, and shown in the Library too.
- The video takes about three fifths of the page's height and plays above the sentence list, with the sentence being said as a **subtitle** on the picture. Hidden sentences are bars there too, until `S`.
- The mouse staying on the subtitle for a second **pauses** the video, so the line stays still; moving away carries on. A mouse that only passes over it changes nothing (2026-12-24); pressing it there pauses at once. Clicking a word or dragging across a phrase, on the subtitle or in the list, opens the dictionary card; the picked words are marked in both places. A phrase stays inside one sentence.
- **Subtitles files:** an English `.srt` beside the video (`Talk.srt`, or `Talk.en.srt` and the like) is the transcript instead of Whisper's: quicker, and for films usually more accurate. Each cue's words are spread over its time by length, then split into sentences like Whisper's. Styling tags, sound descriptions (`[music]`), speaker dashes and names are dropped. A file in another language is passed over. The Episode page's Transcript row says *Subtitles file*.
- **Full screen** (`F`, or the button in the video's corner): the video fills the window and the window fills the screen, with a bigger subtitle that stays clickable; the word card floats over the right of the picture. `Esc` closes the card first, then leaves full screen.
- Other video formats (MKV, WebM, AVI…) are turned away when added, with a line saying to convert them to MP4: the window can't play them, and their sound is often in a format the decoder doesn't read.
- **Not planned:** playing YouTube and streaming services in Eksigo. Their terms forbid downloading, ads come and go in the middle, and browser tools such as Language Reactor already do subtitles there well. Words from there come in through **Look up** (below).

**Playback, saved as defaults and changeable during a session (decided 2026-11-11):**
- **Mode.** *Manual* (default): each sentence plays when the learner presses `Tab`, again up to the maximum. *Auto*: one `Tab` plays the sentence the maximum number of times in a row, with a pause between plays. In both modes the next sentence never starts by itself: it waits for `Tab`.
- **Speed:** 0.5× to 1.5× in steps of 0.05, with a slider and `Ctrl −` / `Ctrl =` (one step slower or faster), `Ctrl 0` back to 1.0×. A change applies at once, to the sentence playing. (The Episode page's Preview keeps its four listening speeds.)
- **Maximum plays per sentence:** 1 to 5. The learner can move on before using them all; a counter shows "1 / 3". Each sentence keeps its own count when moving back and forth. The maximum is a reminder, not a wall: `Ctrl+P` plays it anyway, the counter shows "4 / 3 · 1 over", and the results show the plays over the limit.
- **Pause between plays** (Auto only): either as long as the sentence times 1, 1.5 or 2 (long sentences get more typing time), or a fixed 1–10 seconds.
- **Slower** (`Ctrl R`): plays the sentence once at a slow speed, 0.75× by default, without changing the speed setting; at or below that speed already, 0.15 slower. It counts as one of the plays.

**The dictation loop, one sentence at a time.** Built for the keyboard:

| Key | Action |
|---|---|
| `Tab` | Play the sentence, or play it again (up to the maximum) |
| `Ctrl+P` | Play anyway, past the maximum |
| `Ctrl+D` | Flag this sentence for the review, or take the flag off |
| `Enter` | A new line in the typing box |
| `Shift+Enter` | Finish this sentence and go to the next |
| `Shift+Tab` | **I know this one**: move on without typing; counts as correct |
| `Ctrl+R` | Play once, slower (see Slower above) |
| `Ctrl+−` / `Ctrl+=` / `Ctrl+0` | Speed 0.05 slower, faster, back to 1.0× |
| `Ctrl+←` / `Ctrl+→` | Previous or next sentence |
| `Ctrl+↓` | Back to the first sentence not done |
| `Ctrl+K` | Skip section: the episode plays on from this sentence; `Ctrl+K` again when it is back marks the sentences in between as an ad, left out of the score (`Esc` cancels) |
| `_` or `...` | A gap in a partly understood sentence ("I _ to the store") |
| `Esc` | Stop (see below); also leaves the typing box |
| `Ctrl+\` | Focus mode: hide the sidebar and the side panel |

(On Mac, `Cmd` instead of `Ctrl`.) Inside the typing box `Tab` is used for playback, so `Esc` is the way out for keyboard navigation.

The screen shows *Sentence 25 of 90* and the sentences just before it, done or *not done yet*, so it is always clear where the learner is. The progress in the top bar counts **sentences done** ("20 / 90 done"), not the position.

**Flag for review instead of marking words (decided 2026-11-12).** Dictation stays quick: each sentence is either typed (`Shift+Enter`, compared with the original) or skipped as known (`Shift+Tab`, counted as correct); the original is never shown while dictating, since dictation is practice, not checking answers. A sentence the learner isn't sure about, typed or known, gets a **flag** (`Ctrl+D`, on or off at any time, also before answering). Flags don't change the score; they say "look at this one later". Going back to a known sentence shows *Known: not typed. Type here to answer it instead.* in the box.

The **review** (after stopping or finishing, and from each attempt on the Episode page) filters **All · Flagged · With mistakes**; flagged rows are highlighted and can be flagged or unflagged there. Words are saved to My words only by the learner, by selecting them in the original during the review (day 5). An earlier version with the original shown and words marked in the box (`<…>`, `[…]`) was tried and dropped as too much to remember while dictating.

**Comparison (decided 2026-11-11).** Lenient about what doesn't show whether the learner heard the words: case, punctuation, fillers (*um, uh*), contractions (*don't = do not*, *I'd = I would / I had*, *dont = don't*), numbers (*15 = fifteen*, *1990 = nineteen ninety*, *21st = twenty-first*, *50% = fifty percent*), British and American spellings (*colour, realise, centre, travelled*), hyphens. Each word of the original is then **correct**, **missing**, **wrong** or **spelling**:
- **Wrong:** a real English word that isn't the one said, however close (*their/there*, *live/leave*), or a non-word too far off to say the learner knew the word (*ubikwitus*).
- **Spelling:** not a real word, and only a letter or two from the right one: 1 letter for words of 4–8 letters, 2 for longer ones, none for words of 3 letters or fewer (*recieve*). It counts **half a word**, shown in its own colour.
- Accuracy = (correct + ½ spelling) ÷ words in the original. Extra typed words are marked but cost nothing; a gap (`_`) makes the words under it missing but keeps the rest lined up. "I know this one" counts as all correct; ad sections count for nothing.
- The real-word check uses an English word list (SCOWL, American and British, sizes 10–60) bundled in the app. The comparison runs in the app, not on the server.

**Stopping partway.** `Esc` or Stop asks: **Review so far** (default) or **Save and continue later**. Progress is saved either way, with whatever is typed but not finished, and seeing partial results doesn't end the episode: the learner can resume at the next sentence, and the results grow.

**Today's Continue card and rows:** clicking one opens the episode's page; **Resume** opens dictation. The streak counts days in a row with any practice, up to yesterday while today has none yet.

**Results: the original and the learner's text side by side**, sentence by sentence like a split diff, each row with a play button. Words the learner missed are marked in the original; wrong words are red in the learner's text. Above: accuracy, sentences done, known, flagged, time; filters All, Flagged, With mistakes; a filter for sentences with mistakes; **Resume** and **Practise these again**. The same results open later from the Episode page.
- **Selecting a word or phrase** in the original opens a card with its meaning (decided 2026-11-12, changed 2026-11-13). Any selection works:
  1. **One word: the dictionary**, made flexible: case ignored, the base form found (*followed* finds *follow*), with the IPA.
  2. **Several words: one translation** of the whole selection, read in its sentence, from a translation model on the computer (below). Just the translation: the card doesn't say where it came from and doesn't list each word (decided 2026-11-13). Meanings in English have nothing to translate into, so there, and if a translation fails, the dictionary is used: **the whole phrase**, made flexible (*give it up* finds *give up*), else the longest phrase inside and each word on its own.
     - **The model:** Tencent's **HY-MT 1.5** (1.8B, 1.1 GB), the best of five tested on 36 real episode phrases (Opus-MT, Qwen 2.5 0.5B and 1.5B, Qwen3 1.7B, HY-MT): it gets idioms right (*at the end of the day* → 最终, *deluding yourself* → 自欺欺人). Its licence excludes the EU, the UK and South Korea, so computers set to those regions get **Qwen 2.5 1.5B** (Apache 2.0) instead. Firefox's 44 MB model wasn't tested.
     - **Downloads by itself** when the app first opens, after the speech model; nothing to decide. It's asked about the phrase in its sentence, and again about the phrase alone if it translated the whole sentence. Slang and explanations are what *Explain in this sentence* (AI) is for.
     - It runs in a **helper program** bundled beside the app (llama.cpp and whisper.cpp can't share one program), started when needed and closed after 5 idle minutes.
  3. **Pronunciation for anything selected:** ▶ *As said in the episode* plays exactly those words, from the word timings transcription keeps; *Slow voice* reads them with the computer's own voice. The dictionary's IPA where it has it.
  4. **Add to My words** (`A`) for any selection, with the sentence, what was typed, the words' place in the audio, the meaning (or each word's), and the learner's own note.
  5. *Explain in this sentence* needs AI: ChatGPT or Eksigo AI.
- **The dictionary:** downloaded once from `GET /v1/dictionaries` for the language chosen in Settings › Dictionaries (*Word meanings in*, by default the computer's language). Chinese (`zh-1`, 5 MB) is built from ECDICT: about 50,000 common words, 58,000 phrases and their word forms, with English definitions.
- Later: mark **"the transcript is wrong here"** (doesn't count against the learner), adjust a sentence's start or end, merge or split sentences.
- Later: **mistakes grouped by rules, without AI**: dropped small words (weak forms: *to, of, have, can*), numbers, names, similar-sounding words (*can/can't, fifteen/fifty*, from a pronunciation dictionary), dropped endings (*-ed, -s*).
- *(AI, optional)* a written review in the learner's language (section 5).

**Look up (decided 2026-12-28).** For English met outside Eksigo: a film or series on a streaming service, a video, a book. The learner keeps watching where they are, with the subtitles on, and types a word, a phrase or a whole line into Eksigo. Nothing is downloaded or read from the other app. The owner asked for it.
- **Its own page** in the sidebar, `Mod L` from anywhere in the app, and a button on My words. The field is ready when the page opens and again on coming back to the window, with the last word selected, so the next one is typed over it.
- **The same card as everywhere,** with the dictionary or the translation first. The AI is asked at once, without pressing Explain: typing the words was asking. It says what they mean, when people say it (situation, how casual, what it goes with), and gives two or three examples with translations. For a whole line: what it means, how it sounds, and its hard words. Follow-up questions, typed or spoken, as in any card. Without AI, the dictionary and the translator still answer.
- **Said instead of typed (decided 2026-12-29).** The field has a microphone, because typing a whole subtitle is slow; the owner asked for it. Click it, say the words, then **Done** (or `Enter`): they land in the field, where the learner reads them, changes them if needed, and looks them up (`Enter` again), the same as with a spoken question. **Look up** while speaking does it at once. At first there was no *Done* here, only looking up at once; the owner rejected that on 2026-12-29: what was said must be seen before it is used, in every field with a microphone. `Esc` or × throws it away. It is the same microphone as for questions (section 5): the same speech models, and the sound is never saved or sent. But it always listens for English, however strong the accent, and a few words come without the capital and the full stop the speech model adds. Two words alone are easily misheard ("wear off" as "where off?"), so the model is shown a short list of other such phrases first: measured with 45 phrases in seven computer voices, 72% came out right instead of 62%, and 129 of 135 in the English voices. Thirty seconds is the longest; then, or when it's longer than the field takes, the words wait in the field.
- **Misspelled** (*recieve*): the AI explains the right word, and a button looks that up instead, so the wrong spelling isn't what gets saved.
- **A word clicked in the line or in the answer** opens its own card, read in that sentence.
- **Add to My words** keeps a sentence to practise with: the line the word was clicked in, else the AI's first example with the words in it, else the word itself. The computer's voice reads it. Added before the AI has finished, the word gets the explanation and the example when they come. On the phone it shows like a word from an AI answer.
- **Every conversation is kept (decided 2026-12-29).** The owner often asks more after the first explanation and wants all of it back later. The explanation, each question and its answer stay with the words they are about, the sentence they were read in and the language of the answers. This goes for Look up and for the word card everywhere else (an episode, a video, a review, an AI answer). Opening the same words again shows the whole conversation and costs nothing, and it can go on. An answer that comes after the card was closed is kept too. **My words** shows every conversation about a word under its explanation. A long one goes to the AI with its first answer and the last eight questions. Only on this computer, not synced.
- **Looked up before:** everything typed on Look up, the newest first (until 0.3.7 only the last 50). *Clear* empties the list after asking, and deletes the conversations with it, except those about words in My words and those that went on in an episode. An answer still being written then is kept only if it is wanted again.
- **Search in Looked up before (decided 2026-12-29).** A field above the list searches the words that were looked up, the questions and the AI's answers; the owner asked for it, to find a word again by what was asked about it. Every word of the search must be there, in any order, and some may be in the looked-up words ("bail grammar"). Capitals, the kind of apostrophe and a question mark at the end don't matter. Matches in the words come first, then in a question, then in an answer. Each result shows the matching part of the conversation, and a click opens the conversation there. Words clicked in a line or an answer on Look up are found too, although they aren't in the list. Conversations from episodes are not: they are read there and in My words. Only the conversations in the current meaning language are searched, since only those are shown.
- **Practice (2026-12-28):** a word with no meaning but the AI's explanation (slang no dictionary knows) shows the explanation's first line as its answer, on the computer. It isn't offered among the choices of *Pick the meaning*, since an explanation names the word.
- **Later, if wanted:** a shortcut that opens a small Look up window over another app, also over a film in full screen.

**My words.** Each saved word or phrase keeps its meaning, every sentence it was heard in (with the original audio and what the learner typed) and a level: *New → Learning → Familiar → Known*, moved by spaced repetition (FSRS, shared with the iPhone), or **I know this** to take it out of practice. **Practice, without AI:**
1. **Listen and type** (default): hear the original sentence with the word missing and type it; checked exactly.
2. **Listen and recall:** hear it, recall the meaning, reveal it, grade *Again / Hard / Good / Easy*.
3. **Pick the meaning:** four choices, the wrong ones taken from the learner's other words.
Checking a typed translation needs an LLM, so it can only come later, as an AI feature.

**How practice runs (built 2026-11-12).** The learner decides as little as possible; the app follows one set flow:
- **What comes up:** words due now, the longest overdue first, then up to **10 new words a day** in the order they were saved; at most **20 per session**. *Practise N* on My words (`P`) and on Today.
- **Each word** is practised in one of the sentences it was saved from, a different one each time, played as said in the episode (the computer's voice reads it when the episode is gone). Typing needs the word in the sentence and picking needs four saved meanings; otherwise that word falls back to another way.
- **Grades:** a wrong answer, or *Show the answer* (`Shift+Tab`), counts as **Again** by itself and the word comes back at the end of the session (at most twice) and the next day. A right answer is **Good** on `Enter`; `2` or `4` make it Hard or Easy. Recall is graded by the learner, `Enter` for Good.
- **Scheduling:** FSRS (the `rs-fsrs` crate, MIT) in days, without the minute-long learning steps. Levels follow the interval: *Learning* under 3 days, *Familiar* 3 to 21, *Known* longer. *I know this* makes a word Known and brings it back in a year.
- Each answer is kept (time, way, grade, what was typed) for Progress; practice time counts towards the day.

**Speak: retell what you heard (decided 2026-12-05).** Screens D21–D25 on the design canvas: parts, get ready, recording, listen back, feedback. The learner retells an episode out loud, part by part, using expressions the AI suggests, and the AI marks the recording. It needs AI (*Sign in with ChatGPT*); without it, Speak shows what it does and **Connect ChatGPT**. Desktop only.
- **Where:** a third way in on the Episode page beside Dictate and Listen, also offered at the end of the dictation results and when Listen reaches the end of the episode.
- **Parts by topic.** Episodes can be two hours long, so the AI splits the transcript **by topic**, not by a fixed length: parts of about 10 minutes or more, each with a short title, never cutting a sentence. It is sent the numbered sentences with their times (ad sections marked in dictation left out) and answers with where each part starts. The split runs once the whole transcript is ready (until then: *Getting the episode ready…*) and is kept, so a long episode spends the learner's ChatGPT limit on it only once.
- **No lock.** Any part can be opened. One not heard yet in dictation or Listen says *Not heard yet*, nothing more.
- **Before recording**, the part shows its title and **8–10 suggested expressions**, asked for when the part is first opened and kept. Some are *from the episode* (▶ as said, and the sentence they came from), some are *also natural*: the AI's own, with a short example. Each has its meaning in the learner's language. The title and the expressions are the only help: no summary, which would give the content away. **Listen to this part again** plays the part (in Listen, from its first sentence).
- **Recording** has no time limit. `Space` pauses and resumes the same recording. At 3 minutes a quiet line says *3 minutes so far: a good length. Carry on as long as you like.* once; it never stops or hurries the learner. The expressions stay in view while speaking. Leaving the page, closing the window or quitting keeps the recording as a try that isn't submitted yet: the part then says *You have a recording you haven't submitted*, at the top, with a button to open it, and the list of parts shows *Not submitted*; if the disk is full, recording stops and what was saved so far is kept. One cut short by a crash is added on the next start.
- **After recording:** the learner plays it back, then **Submit** for feedback or **Discard** and records again. Nothing is sent until Submit.
- **Submit:** the recording is turned into text on the computer, **word for word** (mistakes, fillers and false starts kept, since a tidied-up text would hide the mistakes to be marked), then the text, the part's transcript, the suggested expressions and the learner's earlier attempts at this part go to the AI. Never the audio.
- **Feedback**, in the learner's language with English kept in English:
  1. **Grammar mistakes**, each quoted, corrected and explained in a line.
  2. **Unnatural expressions** and what a native speaker would say instead.
  3. **The suggested expressions**: which were used, and whether correctly.
  4. **Points left out**: the main points of the part that the retelling missed, briefly.
  5. **A revised version**: the learner's own retelling rewritten as a native speaker would say it, following their order and ideas but completed from the original, so they see how to organise and express it.

  Each mistake and expression has ▶ to hear that moment of the learner's own recording (from the transcription's word timings). The native versions and the expressions can be added to My words one at a time or all at once (*Add these N to My words*).
- **Again:** the same part can be recorded again as often as the learner likes. Every submitted attempt is kept with its feedback, and the next feedback says what improved (*last time "he go", this time right*).
- **Kept:** each recording with its text and feedback, on the computer, removed when the episode's audio is cleaned up (section 4). A recording whose feedback couldn't be asked (the weekly limit, no connection) is kept with **Submit later**.
- Time speaking counts towards the streak and Progress (kind `speaking`).
- **Word for word (tested 2026-12-05):** the computer's voice read a retelling with mistakes to the *Fast* model. Left alone, Whisper corrected two verb endings (*talk → talked*, *decide → decided*) but kept *he go*, *he don't*, *two book*, *every days* and *to, to*. Given a short example of uncorrected speech as its prompt, it kept everything except one ending (and *buyed* as said). So Speak transcribes with that prompt, and the AI is told that verb and plural endings in the text may be wrong either way, so it doesn't mark or praise them with certainty. A learner's real accent still needs trying before building. Recording needs the microphone (a Rust audio library and the system's permission prompt).
- **Later:** shadowing, sentence by sentence with the same recorder.

**Real Talk: your own conversations (decided 2026-12-07).** Screens D26–D28 on the design canvas: Real Talk, listening, feedback. What a learner says to friends and colleagues on the computer (a video call, a voice chat) is the English they really use. With one shortcut Eksigo listens to the learner's microphone during the conversation, turns it into text on the computer and has the AI point out mistakes, more natural ways to say things and habits. It needs AI (*Sign in with ChatGPT*); without it, Real Talk shows what it does and **Connect ChatGPT**, and the shortcut opens that page. Real Talk on the iPhone is described below.
- **Where:** *Real Talk* in the sidebar, under Progress: the conversations, newest first, each with a short title the AI gives it from what was talked about, the date, how long the learner spoke and the state (*Getting it ready*, *Feedback ready*, *Waiting for ChatGPT*, *Too little English*).
- **Starting and stopping:** one fixed global shortcut, **`⌥⇧Space`** on Mac and **`Alt+Shift+Space`** on Windows, starts and stops listening from any app, with a short quiet sound each way. It is listed in Settings › Shortcuts, not changeable, like the others; if another app already holds it, Real Talk says so and its **Start listening** button and the menu-bar menu still work. No other settings.
- **While listening:** Eksigo's icon in the menu bar (Mac) or the system tray (Windows) turns into a red dot and the minutes; its menu has *Stop*, *Pause* and the time. Nothing else on screen, so it doesn't get in the way of the call. The system shows its own microphone indicator too. It stops by itself after **3 hours** with a notification; pressing the shortcut again starts a new conversation.
- **Eksigo stays running:** once Real Talk has been used, closing the window keeps Eksigo in the menu bar or tray (*Quit* in its menu), since the shortcut only works while the app runs.
- **Only the learner's microphone,** never the other app's sound. The first time, a short screen says so, asks for the microphone, and recommends **headphones**: on the laptop's speakers the microphone also hears the other person, and their words would be marked as the learner's.
- **Long sessions and two languages (2026-12-07).** A session can last hours (video chats with strangers, one after another) and switch between English and Chinese at any moment. The learner never pauses or restarts for that: it records everything, and only the English is kept.
- **While it records,** the computer works through it in pieces of about half a minute, so a three-hour session isn't waiting to be transcribed at the end and its audio never piles up:
  1. The silences (while the other person talks) are cut out, which also keeps Whisper from inventing text in them. What is left is split into utterances at the pauses.
  2. **Each utterance's language is detected by itself,** and only English ones are transcribed, **word for word** with the same prompt as Speak, so mistakes stay in. Chinese ones are dropped, never transcribed as English: Whisper told the language is English translates Chinese speech into English, which would then be marked as the learner's English. An utterance that mixes both is kept only when it is mostly English.
  3. **Each piece's audio is deleted as soon as it is transcribed.** At most a minute or two of audio exists at any time. If the app quits first, what is left is transcribed at the next start, then deleted. If its text can't be saved (a full disk), the audio waits until it can. On a slow computer the pieces queue and finish after Stop.
- **After Stop,** a notification says *Conversation saved: 2 h 40 min, you spoke English for 48 min*, and the last piece is finished.
- **Sent automatically, while the conversation goes on (decided 2027-01-01).** The text goes to the AI by itself, with no review step. Before, it was sent after *Stop*, one request after another, and a talk of two hours took very long. Now a sentence goes as soon as it is over: about 8 at a time, or once the first has waited a minute, since one request per sentence would use up the learner's plan on the instructions. After *Stop* only the last few and the look at the whole are left. Whatever waits (an old conversation, a lost connection) goes 3 requests at a time with ChatGPT; with Eksigo AI one, for all conversations together, since the server lets an account run two and the other is for the learner's own questions. Sentences that are only *yeah, okay, um* aren't sent. What goes wrong while listening is tried again after 5 minutes and only said after *Stop*; after three answers that broke off, which may have cost something, it waits for *Stop*. Under about 30 seconds of English, nothing is sent and the conversation says *Too little English to review*. When the limit is reached or there is no connection, the text is kept and sent when it can be (*Waiting for the AI*). Never the audio.
- **Feedback**, in the learner's language with English kept in English, and the AI told it is casual speech: fillers, half sentences and *yeah, no, totally* are normal, not mistakes; and, as in Speak, verb and plural endings in the text may be wrong either way.
  1. A short summary: how it went, the one thing to work on, and what improved since last time.
  2. **What to say better, most helpful first (decided 2027-01-01).** Every sentence is reviewed, and the ones with something to learn are listed with their review under them: the whole sentence as a native speaker would say it (what changed in colour), then each mistake with its correction and a line on why, then why the new expression sounds more natural. They are **not in the order they were said**: the owner found that many sentences are too short or too plain to help. The AI gives every correction 1 to 10 for how much it helps, which orders the list while it fills; the look at the whole then picks up to 15 to read first, ranked, and only the clearest of those that teach the same thing. The first 20 are shown, the rest with *Show all*.
  3. **Everything you said,** folded up under it: all sentences in the order they were said, each with its time, what was wrong marked and a tick at the ones said well.
     - The sentences are numbered and go 30 at a time (or 450 words); each answer is kept and shown as it comes, so the page fills by itself, and after a limit it carries on where it stopped. One the AI leaves out is asked once more. Then one request looks at the whole for the summary and the habits; of a talk of many hours it gets the sentences thinned out evenly, so they fit.
     - What the AI says is wrong is only marked when those words are really in the sentence.
     - For Eksigo AI, the sentences are marked without the model's "thinking". Tested 2027-01-01 with 50 made-up sentences in four languages: as good to within a sentence or two, at a quarter of the cost and time. So every sentence costs about what the lists did, a cent or two per conversation.
     - Conversations from before show what the AI picked then, under the sentences it belongs to, and offer **Review every sentence**.
  4. **Your habits:** patterns across the conversation (*"very" 14 times: try "really", "pretty", "super"*; *always "I think" to start*), with alternatives. Counted by the app.

  The expressions can be added to My words one at a time or the best 15 at once, with the better sentence as their example, so they sync to the phone and come back in review. The AI gives each expression's meaning with its review (2027-01-01); the computer's dictionary goes first when it has the expression. What was wrong in the sentence is kept as the word's explanation, never as its meaning. There is no ▶ to hear oneself, since the audio is gone.
- **Kept:** the text and the feedback, on the computer only (not synced), until the learner deletes the conversation. Each conversation's feedback is asked once; a later one says what improved since the last (*"at afternoon" is gone; "very" still 9 times*).
- The minutes the learner spoke count towards the streak and Progress (kind `speaking`).
- **Not in the first version:** telling the learner's voice from the other person's, and the other app's sound.
- **Settled while building (2026-12-07):** an utterance counts as English when the multilingual *tiny* model (about 75 MB, only for telling the language) gives English at least 40% and twice any other language. Pieces are half a minute, cut at the next pause, and a minute and a half at most. Paused time isn't part of the length or the 3 hours. A recording under 2 seconds is thrown away, and half a minute with nothing at all from the microphone stops it. Corrections have their own + for My words, as expressions do.

**Real Talk on the iPhone (decided 2027-01-01).** The owner wants it on the phone too, for talk away from the computer: record, turn into text, and have ChatGPT go through every sentence, with the same page.
- **Where:** its own tab, *Real Talk*: the record button, the conversations, and before the first one how it works. Recording fills the screen: the time, how loud it is, *Pause*, *Done* and *Discard* (asks first). It goes on with the phone locked, pauses by itself when a call comes and carries on afterwards, and stops at 3 hours.
- **Not phone calls.** iOS gives the microphone to a call (phone, FaceTime, WhatsApp) and to nothing else, so it is for talking face to face or alone. The app says so. The phone also hears the other person: what they say in English is in the article too, and the AI is told to leave what clearly isn't the learner's alone. The record page asks the learner to tell the other person.
- **Speech into text on the phone,** with Apple's recogniser (iOS 26 and later, as for transcripts), **while it is still being recorded:** a sentence is text about three seconds after it was said (tested 2027-01-01 on the Mac with a file that grows). The recorder and the recogniser don't depend on each other: the recogniser reads the recorder's file as it grows, so if it stops, the sound is safe and it carries on from there. Tested 2027-01-01 with computer voices: it leaves mistakes in (*he don't ask much question*), and other languages come out as words it isn't sure of (English phrases average 0.76 to 0.98, Chinese ones 0.04 to 0.28), so a phrase under 0.5 is dropped. The sound is a plain file that can still be read when the app was closed in the middle; it is deleted as soon as its text is saved.
- **Only ChatGPT, never Eksigo AI** (section 6: nothing in the iPhone app may depend on a plan sold outside it). The phone has a connection of its own, made once with *Continue with ChatGPT* in the system's sign-in sheet; the card above the button says that the text goes to OpenAI, which is the learner's consent. OpenAI sends its answer to `127.0.0.1`, where the app listens for that minute. The tokens stay in this phone's Keychain. *Disconnect* is in Settings.
- **Saving the learner's plan:** an answer that broke off is asked for only once more, and nothing of a deleted conversation is sent again. When OpenAI ends the connection, the page offers to connect again.
- **Without ChatGPT** recording and the text still work, and the review waits until it is connected.
- **The review** works as on the computer, with the same instructions: `ios/Eksigo/Resources/prompts.json` is a copy of `backend/app/prompts.json`, and a test fails when they differ. It runs while the conversation is recorded, also with the phone locked, with the same order and the same folded text; the recording screen counts the sentences and the reviewed ones. It is kept as it comes, and carries on after a limit, a lost connection or a closed app, when Eksigo is opened again.
- **Words:** the + under a sentence adds its expression to Words, with the better sentence and the AI's meaning. It syncs to the computer like any word. The conversations themselves stay on the phone.

**Progress (decided 2026-11-12):**
- Four numbers: the current streak and the best (days in a row with any practice, dictation or words); time practised in the last seven days; **dictation accuracy** this calendar month and the change in points from last month; words known out of all saved words.
- **Accuracy is dictation only**: the share of words heard right, half off for a spelling mistake, as on the results screen. Word practice grades are a different measure and stay out of it.
- A year grid like GitHub's: 53 weeks, Monday to Sunday, darker for more minutes (under 15, under 30, under 60, an hour or more). **Minutes only**, no switch to sentences; the day under the mouse (or clicked, else today) is written out above the grid as its date and minutes, nothing more.
- Accuracy over the last 12 weeks, one point per week starting Monday; weeks without dictation leave a gap. Hovering shows the week's accuracy and sentences.
- *What you mishear most*: the words missed in dictation over the last 90 days, sorted by kind from the saved comparisons (no AI): whole stretches lost, words that run together, small words, endings, numbers, names, other words; with a short tip for each and the words missed most often.

---

## 3. Transcription on the computer

- **Whisper on the laptop** (whisper.cpp): Metal on Mac, CPU, CUDA or Vulkan on Windows. Free, and the audio never leaves the computer. Word timestamps give the sentence splits.
- **Publisher's transcript first:** when the feed has one (`podcast:transcript`), it is usually more accurate than Whisper. It is aligned to the audio for timestamps.
- **Transcribe while dictating, not in advance.** Dictation is far slower than the audio, because each sentence plays 3–5 times and the learner types in between. Whisper on even a slow laptop runs at about real-time speed or faster. So the app transcribes the first minute, dictation starts, and Whisper stays ahead. The server does no work, and nothing has to run during the day.
- **Speed depends on the computer.** It's fast on Apple Silicon. On an old Windows laptop without a good graphics card it can be about as long as the episode. The learner chooses the model size: *Fast* or *Accurate*.
- **Not in the first version:**
  - **A shared transcript cache on the server.** It only helps when the audio file is identical (section 4), which mostly means podcasts without inserted ads.
  - **Transcribing on the iPhone.** iOS limits background work.

---

## 4. Ads and practice copies

**Ads.** Many large podcasts insert ads per download: the same episode URL returns a different file each time, with different ads of different lengths. Timestamps therefore fit only one file.
- **Rule: a transcript belongs to one exact audio file, not to an episode.** The app keeps a hash of the file with its transcript and with every synced missed sentence.
- **Whisper transcribes the ads too.** The `Tab` key makes them cheap to skip. `Ctrl+K` (*skip section*) marks a whole ad and leaves it out of the score and the review.
- **Later:** automatic ad detection. When two copies of the same episode exist, the parts that differ are inserted ads. Ads read by the host can't be detected this way.

**Practice copies.** A download is kept on purpose, not a temporary file:
- **The audio, the transcript and the attempts stay together.** The app never re-downloads silently, because a new download can have different ads.
- **States:** New / In progress / Done / Pinned. *Practise again* is a new attempt on the same copy, and progress over time is shown ("62% first time, 85% now").
- **Disk space:**
  - After download, the audio is converted to mono Opus at about 32 kbps: about 15 MB an hour instead of 50–60 MB, with no audible loss for speech.
  - Total disk use is shown, with an optional limit.
  - The storage folder can be changed, for example to an external drive.
- **Clean-up:** after N days, the audio of finished, unpinned episodes is deleted. The transcript, attempts and saved words are kept, because they are tiny.
  - Practising a cleaned-up episode again downloads and transcribes it again.
  - Old results are matched to it **by text, not by time**.

---

## 5. Free features and AI features

**Free, on the device or with tiny server use:**

| Feature | How |
|---|---|
| Podcast search, RSS, download, playback | Apple podcast directory and RSS feeds |
| Transcription and sentence splits | Whisper on the computer, or the publisher's transcript |
| The whole dictation loop | Local |
| Word-by-word comparison and accuracy | A word alignment (diff) in the app |
| Mistakes grouped by type | Rules plus a pronunciation dictionary |
| Basic word meanings | An offline dictionary in the app (ECDICT for Chinese is free; dictionaries for the other languages still to be found) |
| Phrase translation | A small translation model on the computer, for phrases the dictionary lacks |
| My words, history, progress, streaks | Local |
| Ad skipping, library management | Local |
| Sync with the phone | Our server, small amounts of text (section 7). Free, because the phone needs it |
| Phone: missed sentences, spaced-repetition word review | On the phone |

**AI features (the learner's ChatGPT plan, or Eksigo AI):**

| Feature | What the AI adds | Rough cost per use* |
|---|---|---|
| Episode review | Why sentences were misheard (linking, reductions), patterns, phrases to memorise | under $0.01 |
| Word or phrase in context | Its meaning in this sentence, usage, examples, in the learner's language | ~$0.0005 |
| Sentence explanation and translation | For a sentence still not understood after seeing the answer | ~$0.001 |
| Speak | Parts by topic, expressions to use, feedback on each retelling (grammar, native expressions, a revised version) | a few cents per long episode + per attempt |
| Real Talk | Every sentence of the learner's own conversations: mistakes, a better way to say it; habits | a cent or two per conversation |
| Weekly report | Across sessions: what's improving, what to focus on | ~$0.005 |

\*Rough figures at DeepSeek-class prices (2026-11-10). The server counts what each request really costs (section 6).

Only the aligned mistakes go to the AI, never the whole transcript. That keeps it cheap and its answers reliable. **The exceptions are Speak**, which sends the transcript once to split it by topic, then one part at a time, **and Real Talk**, which sends the learner's own side of a conversation.

---

## 6. AI access and Eksigo AI

- **One rule: every AI feature works with a ChatGPT plan the learner already pays for. Eksigo AI only means they need none.** Nothing is locked behind payment that their ChatGPT plan wouldn't unlock.
- **How a learner connects AI (decided 2026-11-13).** Learners shouldn't have to create API keys. In Settings › AI and the welcome, in this order:
  1. **Sign in with ChatGPT**, for ChatGPT Plus and Pro subscribers: OpenAI's official programme lets apps use the subscriber's plan, with a weekly limit per app the subscriber sets in ChatGPT. **No approval needed (checked 2026-11-13):** plan usage is open to open-source apps that run on the user's computer, which Eksigo is (AGPL, and AI calls go straight from the desktop). OpenAI's interest form is for paid or hosted apps; Eksigo sent it in on 2026-12-15 because of Eksigo AI. No answer had come by 2026-12-17, and the owner decided to open Eksigo AI without waiting: the app stays free and open source, ChatGPT costs nothing extra in it, and paying for Eksigo AI is a separate choice. If OpenAI objects, this is looked at again.
     - How it works: the app listens on `127.0.0.1` and opens `auth.openai.com` with PKCE, a nonce, the scopes `openid profile email offline_access resource.invoke chatgpt.tokens.use.direct`, the resource `https://api.openai.com/v1` and a stable, opaque install ID (`ext_agent_host_id`, a `urn:uuid`). The first time, OpenAI registers this install and returns its client ID with the code; it is kept and reused. No secret, no key, no Eksigo server.
     - Requests go to OpenAI's Responses API with the access token, `store: false`, streamed, and with little reasoning (`effort: low`; dropped for a model that refuses it), since the answers are short. The refresh token renews the access token; Disconnect revokes it.
     - **Model (decided 2026-11-13):** *Automatic* by default: a small model from the plan's list (a "mini" one first), which answers sooner and uses less of the weekly limit. Settings › AI has a *Model* list of what the plan offers, small ones marked, for anyone who wants a stronger one. If a model goes away, Eksigo goes back to Automatic.
     - When the limit is used up (the plan's own, for five hours or a week, or the weekly one set for Eksigo: OpenAI doesn't say which), Settings, the card and the review say so and offer **Manage usage** (`chatgpt.com/settings/usage`). Dictation and the dictionary carry on as usual. **It comes back by itself:** OpenAI doesn't say when a limit is over, so Eksigo asks a tiny question every 15 minutes for the first six hours, then every hour, and when the learner comes back to the window. A refused one costs nothing. The first answer clears the message, offers **Try again** where something had failed, and sends what was waiting.
     - OpenAI's DevKit is under a noncommercial licence, so Eksigo has its own Rust implementation of the same protocol rather than the kit's code.
  2. **Eksigo AI**, for everyone else (planned 2026-12-15, below): sign in to an Eksigo account and subscribe on the web, nothing to set up.
- **Not offered: Claude subscriptions.** Anthropic's terms allow Claude Free, Pro and Max logins only in Claude.ai and Claude Code, and it has blocked third-party apps that used them (2026). Using a subscriber's Claude login would break and could get their account suspended. Nor does Eksigo borrow the Codex CLI's ChatGPT login unofficially. Either is reconsidered only if the provider offers an official programme.
- **No "bring your own API key" (decided 2026-12-01).** The desktop used to take the learner's own key (OpenAI, DeepSeek, Anthropic, Groq, OpenRouter or an OpenAI-compatible URL) under *Advanced*. It was removed: ChatGPT and, later, Eksigo AI are the only ways in. A key kept from before is removed from the Keychain or the Credential Manager when the app starts.
- **What AI does (redesigned 2026-11-13, designs D16–D19), always in the learner's language with English words kept in English.** The AI is asked only when the learner asks, or when nothing else has an answer; the dictionary and the translator answer first, at once and for free.
  - **Lookup card** (Results and Listen, D19): **Explain in this sentence** (`E`) says what the selection means here. It is asked by itself only when neither the dictionary nor the translator found anything (a new coinage, slang). After it, *Ask about these words…* takes follow-up questions. The explanation is saved with the word.
  - **Look up** (2026-12-28, section 2): what a typed word, phrase or line means, when it's used, and examples. Asked at once.
  - **Ask about this sentence** (`?`, D17): a conversation under a sentence on Results, in the side panel on Listen. One-click questions (*Why did I miss this?*, *What does it mean?*, *Explain the grammar*) or the learner's own, in any language. Answers appear as they are written. The conversation is kept with the sentence: per attempt on Results, per episode on Listen.
  - **Asking by voice (decided 2026-12-26).** Every field for a question to the AI (under a sentence, and *Ask about these words…* in the card) has a microphone. Click it, speak, then **Done** (or `Enter`): the words are written down on this computer and land in the field, where the learner reads them, changes them or says more, and sends them like a typed question (`Enter` again). The owner asked for this after trying it: at first a question could only be sent or thrown away. The arrow sends at once. `Esc` or × throws it away. The field grows with its text, up to eight lines, with the buttons below a longer text; `Shift+Enter` starts a new line.
    - **English, the learner's own language, or both in one question** (*这里的 wear off 是什么意思？*). The English speech model can't do that, so a multilingual one (Whisper *small*, 190 MB) is fetched the first time the microphone is clicked. Then the learner clicks again: the microphone never turns itself on. Tested with computer voices in six languages (2026-12-26): *small* got nearly every question right, *base* misheard too many. Whisper is shown the sentence the question is about, which gets the English words in it right.
    - **A larger model on fast computers (decided 2026-12-29).** The owner found *small* not accurate enough, above all for Chinese, and doesn't mind the size. On Macs with Apple's own chips Whisper *large-v3* (1.1 GB) takes over. Nobody waits for it: *small* comes first and works at once, the large one downloads in the background after the microphone is used, the status bar shows it, and it is used from the first question after it has arrived. *Small* stays, for when the large one can't be loaded. Measured with 36 spoken questions in two Chinese computer voices: 33 right instead of 24. Writing a question down takes two to three seconds instead of half a second on an M5. Windows and older Macs keep *small*: without a graphics chip the large one takes eight seconds or more, even on a fast processor.
    - **Downloads of models carry on** where they stopped, when the app was closed or the connection was lost.
    - **The sound is never saved,** not even on this computer, and never sent. Audio and video stop when the microphone turns on. Two minutes is the longest: then what was said waits in the field, as after **Done**. Closing the window or the panel turns it off, and nothing is asked, also when it was still being written down. **Real Talk** may be listening in the background: it leaves the question out of its recording and carries on afterwards (decided 2026-12-26, from the review before 0.3.6).
  - **One chat style (decided 2026-12-28).** Every conversation with the AI (Look up, the word card, a sentence's questions on Results and in the side panel, the card over a full-screen video) works the same way. It grows with its answers and pushes the question field down, but only to the bottom of the window. From then on the field and the buttons under it stay there, and what was said scrolls above them. A new question shows the end, which is followed while the answer is written; scrolling up to read stops that. An open conversation takes the whole height of the side panel. On Look up it also takes the whole width of the page.
  - **Why did I miss this?** gives each mistake one of five reasons, as cards: **New word** (with *Add to My words*), **Sounds different** (weak forms, linking; with *Play at 0.7×*), **Didn't catch it** (too fast, a name or a number), **Spelling**, **Guessed** (other real words that fit). Hints sent with it: words already in My words, and words the app marked as spelling only.
  - **Episode review** (D18), written by itself when a finished episode's review opens: a line on how it went, the mistakes grouped by the same five reasons with a few of the words and their sentence numbers, *Add these N to My words* for new words, and one thing to do next time.
  - Sent: the sentence (mistakes marked), what was typed, the sentences before and after, the episode title, and the earlier questions and answers of the same conversation (whichever AI wrote them). Never the audio. The review is kept per attempt and language, so it is asked once.
  - **Later:** *Practise these sentences* from the review, which needs practising only some sentences of an episode.
- **Eksigo AI (decided 2026-12-15; open to everyone from 0.3.3).** An optional subscription, monthly or yearly, for learners without ChatGPT Plus or Pro. Everything that is free stays free.
  - **One allowance, measured by what the AI really costs.** No limits per feature: the server turns the tokens the AI company reports into money and adds them up over the plan's month. The learner sees a percentage and the day it starts again, and is never charged extra. A yearly plan has months too. Months start on the day of purchase; the 29th to 31st become the last day of a shorter month.
  - **A free trial**, a small amount once per account, without a card. All trials together have a monthly limit; after it, new trials wait for the next month.
  - **A daily limit for everyone together** protects against bugs and abuse. Trials stop first, so paying learners carry on. Deleting an account and signing in again gives a new trial: accepted, since the trials' monthly limit caps it and the alternative is keeping data about deleted accounts. The credit at the AI company is prepaid, with no automatic top-up. The owner gets a message in a private Discord channel when trials pause, half a day's limit is used, the day's limit is reached or the credit is low: numbers only.
  - **How a request is counted:** one transaction checks the limits and sets aside the most the request can cost; the real cost replaces it afterwards. What is set aside counts towards the limits for everyone together, but not towards the account's own allowance (2027-01-01): Real Talk asks in the background, and the learner was told *used up* too soon. An account can go over by its last two requests at most. If the app goes away, the server still reads the answer to its end. If no cost is reported, it is estimated from what arrived. When the server restarts for an update, running answers get up to a minute to finish, and one that is cut off counts only what came. At most two requests at once per account.
  - **The server writes the instructions.** The app sends only the feature and its text. The instructions live once, in `backend/app/prompts.json`; the desktop builds ChatGPT's from the same file. The server adds a rule to help only with English, so the service can't be used for coding or homework. Questions and answers have a maximum length.
  - **Model:** `deepseek-flash` with low effort, at DeepSeek. Tested on 2026-12-15 with every feature: good enough, and more effort or the larger model was no better. Model, price and company are settings in `config.yaml`. Eksigo AI stays with DeepSeek (decided 2026-12-16): the app and the privacy policy tell learners that the text goes to China.
  - **Privacy:** the text goes through our server to the AI company and is neither stored nor logged; the server keeps the date, the feature, the amount and the cost until the account is deleted. The AI company gets a random ID, never a name or e-mail. Recordings are never sent. Before the first use the app says who gets the text and in which country.
  - **In the app:** learners can have both; Settings › AI has one choice for every feature, kept on the computer. What was set up last is used: connecting ChatGPT picks it, and so does continuing with (later: buying) Eksigo AI, which keeps ChatGPT connected. One that isn't set up any more (signed out, disconnected) gives way to the other.
    - **Before the first use** a sentence says who gets the text (our server and DeepSeek, an AI company in China). *Continue* agrees to it, or the Apple and Google buttons when signed out. Remembered per account and computer; nothing is sent before.
    - **Used up or paused:** the app never switches by itself the first time. *Use ChatGPT instead* lets ChatGPT fill in until Eksigo AI starts again; the app then goes back by itself, and fills in without asking the next time.
    - **Not offered, not mentioned:** when the server doesn't offer Eksigo AI to this account, Settings › AI shows only ChatGPT. Signed-out learners see Eksigo AI once `access` is `everyone`.
    - Texts about a feature say "the AI"; ChatGPT is named only where it is really meant. *Manage plan* opens Stripe's page.
  - **Payment:** Stripe with Managed Payments, which is the seller and handles VAT and sales tax. Tax is included in the price (decided 2026-12-16): everyone pays what the app says. Not sold in mainland China, where Stripe doesn't offer it and AI services have their own rules. Cancelling keeps the AI until the paid time ends; a full refund within 14 days of the first payment, or of a yearly plan renewing (decided 2026-12-16); deleting the account cancels the plan first.
    - **It can be bought at any time (decided 2026-12-15),** also in the middle of the free trial: *Upgrade* in Settings › AI, then the plans page, then Stripe's page in the browser. The app switches to Eksigo AI by itself once it's paid.
    - **Stripe is the truth.** A webhook, the page after paying, or a paid period that is over only says that something may have changed: the server then reads the subscription from Stripe and stores it as it is. So events may come twice, late or in the wrong order. Every hour it asks Stripe for the events that never arrived. When Stripe can't be reached at all, a cancelled plan still ends on its day, and one that renews a week after it.
    - **Nobody pays twice:** one payment page is open per account, and opening another closes it. A second plan that turns up anyway is cancelled, and the owner gets a message.
    - **A renewal that isn't paid** stops the AI until it is; Stripe tries the card again, and the app offers *Manage plan* to change it.
    - **Money given back** for the current period (a refund in full, a lost dispute) ends the plan at once.
    - **Deleting the account** cancels at Stripe first. If Stripe can't be reached, the account stays and the learner is told.
    - **What Stripe gets from us:** the account's number, nothing else. What we keep: Stripe's IDs, the plan and until when it's paid. Never a card, an address or an e-mail.
    - **Test mode:** with a test key only testers can buy, so a pretend card never gives a real learner a plan. With the real key, plans bought with pretend money are forgotten.
  - **Who can use it** is a setting on the server (`access`: off, testers, everyone), without an app release.
- **Eksigo AI is sold only on the web**, not in the iPhone app:
  - All AI is on the desktop now, and one payment channel means one webhook and one refund flow.
  - A free iPhone app doesn't need the Paid Apps Agreement, which also removes the W-8BEN and bank-detail blocker.
  - Apple requires in-app purchase for digital features unlocked inside an app, so **nothing in the iPhone app may depend on Eksigo AI**. Word meanings on the phone show what was saved and never make a new AI call. Real Talk on the phone uses only the learner's own ChatGPT, and the app neither sells nor mentions a plan for it beyond saying that it needs ChatGPT Plus or Pro.
- **Dropped (2026-12-15):** allowances per feature, and server transcription with Groq.
- **Removed:** the iPhone subscription `com.eksigo.app.premium.monthly` and its server verification (v1 design, "Premium and payments") are not carried over from v1. The two TestFlight testers don't need moving (decided 2026-11-10).

---

## 7. Sync and the server

The VPS is small (2 vCPU, 4 GB RAM, 40 GB SSD), so **the server stores only small text, never audio**, and the heavy work runs on the learners' own devices.
- **What syncs** (only with an account):

  | Data | Size per item |
  |---|---|
  | Listening history: episode URL, position, date | ~100 bytes |
  | Saved word or phrase: word, meaning, example sentence, episode, timestamp | ~300–500 bytes |
  | Missed sentence: episode URL, file hash, start and end, transcript text, what was typed | ~300 bytes |
  | Practice summary: episode, date, accuracy | ~100 bytes |

  A heavy learner with 3,000 words and 5,000 missed sentences needs about 3 MB.
- **Only changes are sent.** Each device keeps a "last synced" marker and asks for what changed since then: one request when the app opens and one after a session. That's a few requests per user per day.
- **How it works (decided 2026-11-13, design D20, API.md "Sync"):** one call, `POST /v1/sync`, sends a device's changes and brings back the others'. It runs by itself when the app opens, a few seconds after words or practice change, and every ten minutes; Settings › Account shows when it last worked, with *Sync now*.
  - **The latest change wins**, record by record (a word, a review, a day). Reviews are separate records, so practising on both devices loses none; a word's sentences from both are kept.
  - **Deleting** a word deletes it on every device.
  - **First sign-in:** everything already on the computer is added to the account. Nothing is asked; nothing is lost. Signing out keeps everything on the computer. The same on the phone, where words can come from Real Talk (2027-01-01): of a word the account already has, its copy wins and gets the phone's sentence.
  - **Practice days** are kept per device and added up, so the streak counts the phone's listening too.
  - **The learner's own files** don't sync (the phone can't play them); a saved word's sentence from one still does, as text.
- **Audio, transcripts and attempts stay on each device.**
- **Accounts stay optional on both apps.** Listening on the phone and dictating on the desktop need no account. It is asked for only to turn on sync or Eksigo AI.
- **What the server does in total:**
  - accounts
  - sync
  - Eksigo AI: passes the learner's text on to the AI company and the answer back
  - later, maybe, the shared transcript cache
- **Not carried over from v1:** the breakdown pipeline, TTS, the lesson manifest and the scheduled ingestion (v1 design, sections 5–9). Their stored clips on the VPS are deleted. Backups of `app.db` must also be copied off the VPS.

---

## 8. Accounts (decided 2026-11-10)

Accounts stay **optional** on every app. Listening on the phone and dictating on the desktop need none. An account is asked for only to turn on sync (section 7) or Eksigo AI (section 6).
- **Sign in with Apple or Google**, the same accounts on the phone and the desktop.
  - **iPhone:** the native sheets, as built (v1 design, "Accounts").
  - **Desktop:** the system browser opens the provider's web sign-in and returns to the app (built 2026-11-13). Apple and Google only return to an https address they know, so the browser goes through the server:
    1. The app listens on `127.0.0.1` at a random port and opens `api.eksigo.com/v1/auth/desktop/{apple|google}` with that port, a state and a PKCE challenge.
    2. The server sends the browser to Apple or Google, which send it back to `/v1/auth/{provider}/callback`.
    3. The server checks the identity token, finds or creates the user, and sends the browser to the app's listener with a one-time code.
    4. The app trades the code and its PKCE verifier for a session token. It then shows the browser the server's "You're signed in" page (design D15).

    Setup: Apple needs a Services ID with the return URL `https://api.eksigo.com/v1/auth/apple/callback`. Google needs a *Web application* OAuth client with `https://api.eksigo.com/v1/auth/google/callback`.
- **Decided 2026-11-13:**
  - **No sign-in in the welcome.** It is offered in Settings › Account and sync and by "Sign in to sync" in the sidebar.
  - **Apple and Google stay separate accounts.** No merging, even when the e-mail is the same.
  - **Signing in keeps what is on the computer.** Its words and practice are added to the account silently, never with a question (with sync, section 7).
- **How it works:** the provider's identity token goes to the server (`POST /v1/auth/apple`, `POST /v1/auth/google`). The server checks it, finds or creates the user, and returns an opaque session token. Sessions unused for 180 days expire.
- **Where the session token lives:** the iPhone Keychain (this device only), and the macOS Keychain or Windows Credential Manager on the desktop. Never in a plain file.
- **What the server stores:** the provider's user ID, the e-mail it shares, the name, the plan and the AI allowance use, plus the synced data in section 7.
- **Sign out and delete:** in Settings on each app. Signing out or deleting leaves everything on the computer. Deleting removes the user, sessions, allowance use and synced data from the server (App Store guideline 5.1.1(v)).
  - Apple sign-ins are also revoked at Apple, once the server has a Sign in with Apple key (`EKSIGO_APPLE_PRIVATE_KEY`): the desktop's through its Services ID, the iPhone's through the app's bundle ID (the app sends its authorization code with the sign-in).

---

## 9. iPhone app: listening companion

Free, with no in-app purchase, and AI only in Real Talk, through the learner's own ChatGPT (section 2, "Real Talk on the iPhone"). Built 2026-11-13 from the canvas (P01–P22), tabs Listen, Discover, Review and Me (`ios/README.md`).
- **Podcast player**, as today. Listening history syncs and becomes *Today* on the desktop.
  - **v2.1 (2026-11-14, canvas P23–P31):** Discover became short rows you swipe sideways (your shows, for learners, top shows) plus topic tiles, with *See all* pages; the player gained the episode's missed sentences, what plays next, a labelled row (Speed, Sleep, Up Next, AirPlay, More) and the notes under it.
  - **v3 look (2026-11-14, canvas N01–N27):** the phone left the desktop's Linear style for the native iOS one. System colours and font (light and dark come out right by themselves), no outlines, rounder soft-grey groups, capsule buttons, large titles that shrink into the bar. Liquid Glass only where the system puts it: the tab bar, the bars, the mini player (in the tab bar's accessory spot, so pages end above it). Colour comes from content: the covers (bigger), the player and show pages tinted with the cover's colour, a purple card and player for missed sentences, an orange card when words are due, a colour per topic. One indigo accent for the main action.
  - **Style A (2026-11-29, design canvas "Eksigo iOS redesign", style A):** tabs Listen, Library, Words and Search (the system's search tab); Me moved to a round button at the top of Listen. Listen's *Continue* card takes the cover's colour. Library holds Up Next, downloads, missed sentences, history and the shows you follow as covers. Words shows today's practice and every word as a card: a word saved from an episode shows that sentence (with play), any other word (an AI answer's, say) only the word. Practice is a stack of cards, one word each: tap to see the meaning, swipe right if you knew it (Good), left to see it again (Again, and once more at the end of the session). Show pages: *Latest episode* and *Follow*, episodes all/unplayed/downloaded. The player marks the episode's missed sentences on its time bar when the file is the computer's. No learner levels.
  - **Transcripts (2026-11-29):** the player has a **Read along** card (like Spotify's lyrics): a window of fixed height and one type size where sentences, each under its time, come in at the bottom and leave at the top a line at a time, the words lighting up as they're said; *Replay sentence*, a tap on a sentence plays from it, and the corner button opens the whole transcript. Written on the iPhone by Apple's on-device speech recognition (iOS 26 and later; nothing leaves the phone), from the episode's own download, so the times match that copy whatever ads it has. A streamed episode downloads by itself on Wi-Fi (not on cellular or in Low Data Mode) and playback moves to the download; on cellular the player offers *Download*. Kept next to the download and removed with it. Before iOS 26, or where Apple has no English model, the player is as before.
  - **Player layout (2026-12-01):** the first screen is the cover as big as fits, the title, the time bar, the play buttons and the labelled row (Speed, Sleep, Up Next, AirPlay, More) right below them, with even gaps. The Read along card, what plays next and the notes follow directly underneath (no empty space pushing the row to the bottom of the screen).
  - **Pop-ups (2027-01-01):** every pop-up is the same box in the middle of the screen, never one that hangs on a button: a short question and a short note, a line each where they can be, with *Cancel* and the red button side by side (`confirm` in `Components.swift`). Deleting what can't be brought back always asks, a swipe in the list of conversations too.
  - **Removing a word (2027-01-01):** the bin at the top of a word's page, or a swipe to the left on its card in Words; both ask first. It goes from every device with the next sync. A word added with the + under a sentence in Real Talk shows its tick at once.
  - **The day a word was added (2027-01-01):** on every word, on the phone and the computer: under the word in the list and on its own page or panel, always with the year (*Added 1 Jan 2027*). It's the day it was first saved, on whichever device. Both lists go by it, the last added first.
  - **Up Next:** add from an episode page, by swiping an episode left, or by holding it. Episodes play in the order added; each leaves the list when it starts; with the list empty, playback stops after the current episode ("sleep at the end of the episode" also stops it). Shown in Listen (the next three) and as a sheet from the player (reorder, remove, clear). Kept on the phone only: the desktop has no queue.
- **Missed sentences to read:** last night's mistakes as a list, each with the missed words marked and what was typed. Playing them on the phone was built and taken out again (the timing is wrong when a podcast puts other ads in each download); listening to them again is for the computer. A saved word's sentence does play, but only from the same file the computer had, by its size.
- **Word review with spaced repetition:** cards from the desktop sessions, each with its original sentence and audio (FSRS scheduling, on the phone).
  - Built as recall (the sentence plays with the word as a gap, then the answer and Again/Hard/Good/Easy) and, for new words, pick the meaning from four. No typing on the phone. The rules are the desktop's: due words first, at most 10 new a day and 20 a session, a missed word once more at the end. FSRS is a port of the desktop's rs-fsrs, tested against it.
- **My words, history and progress**, view only.
- **Removed:** Breakdown, AI speaking practice, transcripts made by AI, the level test that tunes breakdowns, free breakdown lessons, and the Premium purchase and paywall.
- A read-only web page at eksigo.com for My words and history could cover Android users later.

---

## 10. Open source and distribution

- **License (decided 2026-11-12):** **AGPL-3.0** for the whole repository (`LICENSE` at the top). Anyone may use and change the code, but a changed copy that is shipped or run as a service must publish its changes under the same license.
- **The name and icon stay the owner's.** A trademark note says that forks must use another name and icon.
- **Contributions:** a `Signed-off-by` line on each commit (Developer Certificate of Origin). No CLA.
- **The README says it plainly:**
  - the apps are free
  - with a ChatGPT plan, everything works without an account
  - Eksigo AI is an optional hosted service that pays for the server and AI and funds the project
- **Before the repo goes public:**
  - This repository starts with a clean history (decided 2026-11-10). v1's history stays private.
  - Choose the licenses, then add `README.md`, the `LICENSE` files, `CONTRIBUTING.md` (DCO sign-off) and the trademark note.
  - Keep server addresses and operator details out of the repo: they live in GitHub secrets and on the VPS.
- **Distribution:**
  - **Builds:** GitHub Releases. A `tauri-action` workflow builds Mac and Windows on every tagged release. GitHub's build machines are free for public repos.
  - **Mac:** signed and notarised with the existing Apple Developer account, outside the Mac App Store, so no extra cost.
  - **Windows:** unsigned at first, with a note about SmartScreen's *More info → Run anyway*. Apply to the SignPath Foundation for free open-source code signing once there are users.
  - **Updates:** automatic, with Tauri's updater. The app checks the latest GitHub release once each time it starts, downloads a newer version without asking, and offers *Restart to update* in the status bar (and in Settings › About). Update files are signed with a key whose private half is a GitHub secret; the app refuses anything not signed with it.
  - **Later:** `winget` and Homebrew.
- **Audio rights:** downloads are for the learner's own practice. Audio is never re-hosted or shared.

---

## 11. Repository layout

```
eksigo/
├── docs/
│   ├── DESIGN.md       # this file
│   └── API.md
├── backend/            # FastAPI: accounts, sync, Eksigo AI
├── desktop/            # Tauri 2 app for Windows and Mac (TypeScript + React, Rust)
├── ios/                # iPhone listening companion (SwiftUI)
└── web/                # eksigo.com (builds to site/)
```

---

## 12. Deployment and release

### Repository
One Git repo with `backend/`, `desktop/`, `ios/` and `web/` side by side (section 11). An API change and the app change that uses it land in the same commit. GitHub Actions workflows use path filters, so backend CI only runs when `backend/` changes and iOS CI only when `ios/` changes.

### Development workflow (decided 2026-10-31)
Every change goes through a branch and a pull request; nothing is pushed to `main` directly.
1. Branch from an up-to-date `main`, named by kind: `feature/<short-name>` for something new, `fix/<short-name>` for a bug (also `docs/…`, `ci/…` when only those change).
2. Build it, write or update its tests, run them locally (backend: `uv run pytest -q`; app: `xcodebuild test` on the simulator), update DESIGN.md / API.md, commit and push the branch.
3. Open a pull request against `main`. CI (`.github/workflows/ci.yml`) runs on every pull request; each part runs only when its folder changed:
   - backend: `pytest` (`backend-test.yml`) when `backend/` changes.
   - desktop: type-checks and builds the interface, runs the Rust tests and builds the app on macOS and Windows (`desktop-test.yml`) when `desktop/` or the shared `backend/app/prompts.json` changes.
   - ios: builds the app and runs its tests on an iPhone simulator (`ios.yml`, macOS runner, unsigned) when `ios/` changes.
   - `passed` sums them up. It is the one check `main` requires (a required check that never ran would block the merge, so the path filters are inside the workflow).
   Rules on `main` (changed 2026-12-01): `passed` must succeed; the branch does **not** have to be up to date with `main`. Parallel branches usually change different parts (desktop, iOS, backend), so re-running a 30-minute CI after each merge proved nothing new and forced merges one at a time. Ready pull requests merge in any order; GitHub still blocks one that conflicts with `main`. Update a branch with `main` before merging only when an earlier merge changed the same part (the same files, or the shared translation tables). `main` itself is checked after every merge: `backend.yml`, `desktop-test.yml` and `ios.yml` run on it for the part that changed.
   Stacked branches (one based on another's branch): merge the lower one first; GitHub then points the next at `main`.
   Before the merge, the branch's build is installed on the owner's phone (`ios/scripts/run-on-phone.sh` from the branch) to try it as a learner.
4. When CI passes, the owner reviews and merges the pull request (Claude never merges).
5. After the merge: delete the remote branch, switch to `main`, pull, and delete the local branch.
6. If `main` breaks anyway: revert the pull request (GitHub's Revert button), then fix it on a `fix/…` branch with a test for the bug. After a merge, the checks for the part that changed run again on `main`, and the backend deploys only when its tests pass.
Merging into `main` deploys: the backend workflow builds the image and deploys to the VPS when `backend/` changed. The app is installed on the phone from `main` with `ios/scripts/run-on-phone.sh`.
Cost note: while the repository is private, GitHub counts macOS minutes ten times (public repositories get them free); the `ios` job runs only when the app changes and cancels an older run of the same branch.

### Backend (Docker + GitHub Actions)
```
push to main (backend/**)
  → GitHub Actions: run tests → build Docker image (linux/amd64) → push to GitHub Container Registry (ghcr.io)
  → SSH into the VPS → docker compose pull && docker compose up -d
```
- Registry: GitHub Container Registry (free private images, same login as GitHub). Docker Hub works too, but its free tier allows only one private repo.
- Build the image in Actions, not on the Mac: the Mac is ARM, the VPS is x86.
- `docker-compose.yml` on the VPS: `caddy` (HTTPS and the website) and `api` (FastAPI). Operator commands run inside `api`: `python -m app.admin users | plan | backup` (2026-11-10; v1's `pipeline` container is gone).
- **Volumes:** v2's database is in `eab_eksigo` (the compose project is still called `eab`, after the folder `/opt/eab`). v1's database stays in `eab_data` until it is deleted by hand. Switching steps: `backend/README.md`.
- Data lives in volumes, never in the image: the SQLite file (no audio is stored since section 7). Nightly SQLite backup to R2 or another off-site location.
- Secrets (OpenAI / DeepSeek keys): a `.env` file on the VPS only (mode 600), plus GitHub Actions secrets for the deploy SSH key. Never in the repo or the image.
- **VPS (decided 2026-10-17):** Ubuntu 26.04, 2 vCPU / 3.7 GB, `ubuntu` user with key-only SSH. Docker from Ubuntu's packages (`docker.io`, `docker-compose-v2`). `ufw` allows only SSH, 80 and 443. Stack lives in `/opt/eab`.
- **Domain (decided 2026-10-17):** `eksigo.com` from Cloudflare Registrar. The API is `https://api.eksigo.com`: an A record to the VPS, **DNS only** (not proxied), so Caddy gets the Let's Encrypt certificate itself. The apex and `www` are free for a later website.
- **Backups:** VPS crontab runs `python -m app.admin backup` at 03:00 UTC (keeps 14, logs to `/opt/eab/backup.log`). Copying them off the server is still open.
- **Image pull without a stored token:** the deploy job logs the VPS in to ghcr.io with the job's own short-lived `GITHUB_TOKEN` (`packages: read`), pulls, then logs out. No personal access token sits on the server. Containers that restart later reuse the image already pulled.
- The deploy job uses its own SSH key (not the developer's), so it can be revoked on its own.

### Website (decided 2026-10-25)
`https://eksigo.com` introduces the apps and offers the Mac and Windows downloads. It also holds the pages App Store Connect asks for: privacy policy, terms of use and support.
- **Rebuilt for v2 (2026-11-18) in `web/`**, React and Vite, built to static files in `site/` by the deploy job: `index.html` (a ~35-second film of the desktop app playing by itself: dictation, review, *Ask why*, a word look-up, an AI explanation, *What you mishear most*; then how it works, the two modes, questions and the downloads), `privacy.html`, `terms.html`, `support.html`. Still no web fonts or scripts from hosts blocked in China. English by default, with Chinese, Japanese, Korean, French and Spanish in the header (remembered in the browser); the legal and support pages are in English and Chinese.
- **Downloads:** the buttons link to `github.com/jomojas/eksigo/releases/latest/download/Eksigo-mac.dmg` and `Eksigo-windows.exe` (the visitor's own system first); the release workflow uploads each installer under that fixed name as well.
- **Served by the same Caddy** on the VPS: `eksigo.com` serves `site/`, `www.eksigo.com` redirects to it. The deploy job builds `web/` and copies `site/` to `/opt/eab/site` next to the Caddyfile, so a change to the site deploys like a backend change (the workflow also runs when `web/**` changes).
- **DNS (done by the owner in Cloudflare):** A records for `eksigo.com` and `www` to the VPS, **DNS only**, like `api`. Caddy gets the certificates itself.
- **App Store button (2026-12-29, the iPhone app is in the store since 2026-12-27):** Apple's official "Download on the App Store" badge in the page's language (`web/public/badges/`, unchanged, black, as tall as the buttons), linking to `https://apps.apple.com/app/id6831238806` without a country. It stands beside the downloads, first for a visitor on an iPhone, and on the iPhone card; Safari on the iPhone also shows the Smart App Banner from the `apple-itunes-app` meta tag. The Chinese page says that mainland China's App Store doesn't have it yet.
- **Support e-mail:** `support@eksigo.com`, forwarded to the owner by Cloudflare Email Routing (free, set up by the owner).
- **Privacy manifest** (`ios/Eksigo/PrivacyInfo.xcprivacy`, updated 2026-11-13 for v2): no tracking; required-reason APIs `UserDefaults` (CA92.1) and file metadata through `attributesOfItem` (C617.1). Data collected, for app functionality only, linked to the account: name, e-mail, user ID, product interaction (listening and practice time) and other content (saved words and reviews, through sync). No purchases and no audio. **App Store Connect's privacy labels must say the same.** Using another required-reason API means adding it here.
- **Privacy policy facts** (keep in step with the code; the website's privacy page is rewritten for v2, section 13 step 1):
  - Accounts are optional; with one, the server keeps the provider's user ID, e-mail and name (with Apple the user may withhold them), the plan and what AI requests cost.
  - Synced data (section 7): listening history, saved words, missed sentences as text and timestamps, practice summaries. No audio.
  - Audio, transcripts, attempts, what was looked up and the questions to the AI with their answers stay on the user's devices. Speech is turned into text on the device itself.
  - With ChatGPT, AI requests go straight from the desktop app, or from Real Talk on the iPhone, to OpenAI; our server never sees them or the sign-in.
  - With Eksigo AI, the text of a request passes through our server to the AI company (DeepSeek, or another that runs the same model) and is not kept by us. DeepSeek's terms (read 2026-12-16) don't say how long it keeps API requests or rule out training on them, and the policy says so. A change of company changes the policy.
  - Payment details go to Onelink (Stripe), the seller. Our server keeps Stripe's IDs, the plan and until when it's paid; the owner can see a buyer's name, e-mail and country in Stripe.
  - Nightly backups are kept for 14 days. The server's request logs hold IP addresses and are overwritten as they fill up.
  - No ads, no tracking, no data sold. Deleting the account removes everything above from our server, and from the backups 14 days later.

### iOS app
- Release flow: Xcode → Product → Archive → upload to App Store Connect → TestFlight (testers) → submit for review → release. Users get updates automatically from the App Store.
- Manual uploads from Xcode at first. Later, automate with Xcode Cloud (free monthly hours included in the Developer Program). GitHub-hosted macOS runners are expensive.
- Requires the Apple Developer Program ($99/yr). An individual account shows the developer's legal name as the seller.
- HTTPS only uses standard encryption, so set `ITSAppUsesNonExemptEncryption = NO` (no export paperwork).
- **Old app versions keep running for months.** The API must stay backward compatible: add fields, never remove or rename them. The manifest `version` field lets the app detect formats it doesn't understand. New episodes never need an app update.

### Countries
- A US developer account can publish to almost every App Store country. Availability is a checklist in App Store Connect (Pricing and Availability). Users install from their own country's store.
- **EU:** Apple requires a Digital Services Act "trader" declaration. A trader's address, phone and email are shown publicly in the EU store.
- **Mainland China:** not in the first release. The China App Store requires an ICP app filing, which needs a mainland Chinese company or ID holder and a mainland hosting provider. Apps using generative AI face extra rules. Podcast hosts and a London server are also slow or blocked there. Chinese speakers in Hong Kong, Taiwan, Singapore and abroad (and mainland users with non-mainland Apple IDs) can still install it. Revisit with a Chinese partner if mainland users become the main market.

### Desktop app
Releases go to GitHub Releases, built by `.github/workflows/release.yml` on every version tag (`git tag v0.1.0 && git push origin v0.1.0`):
- The tag is the version: the workflow writes it into `tauri.conf.json` before building.
- **Mac:** one universal `.dmg` (Apple Silicon and Intel, macOS 11 or later), signed with the Developer ID and notarised. Secrets: `APPLE_CERTIFICATE` (the .p12 as base64), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` (app-specific), `APPLE_TEAM_ID`.
- **Windows:** an unsigned NSIS installer for the current user, no admin rights needed (section 10).
- **Updates:** both builds also upload signed update files and `latest.json`. Secrets: `TAURI_SIGNING_PRIVATE_KEY` and its password; the public key is in `tauri.conf.json`.
- whisper.cpp is compiled for a common baseline (AVX2 and FMA), not for the build machine's processor, so it runs on the learner's.
- The release is a **draft** until the owner publishes it. It's never marked pre-release, because the updater reads GitHub's *latest* release, which skips pre-releases and drafts. Test tags (`v0.1.0-test.1`) are published only to test the updater, then deleted.

---

## 13. Desktop MVP and build order

The detailed milestones are in [ROADMAP.md](ROADMAP.md).


1. **New repository** (decided 2026-11-10). `jomojas/eksigo`, private until this step is done. Copy from v1 only what still fits, reviewing each part:
   - **server:** sign-in (Apple, Google), accounts, the database setup, Docker, deploy and CI
   - **iPhone:** the playback engine, RSS and podcast search, downloads, local storage, the sign-in client
   - **website:** `web/`, rewritten for v2 (privacy policy included; done 2026-11-18)

   Point the VPS at the new server image and delete v1's clips and lesson data there. Choose the licenses, add the README and contribution files, then make the repo public.
2. **Visual design** (changed 2026-11-10): the Linear-style design system instead of the Claude brand: a dark, IDE-like look with a near-black canvas, grey surfaces and hairlines, one sparing accent, plus a derived light theme. Mockups of the desktop, iPhone and website screens are on the design canvas (https://claude.ai/artifact/9ZrDQTW2L9JBaDHDnwDC6f) and are agreed before code.
3. **Desktop MVP:**
   - podcast search and RSS
   - download as a practice copy
   - Whisper transcription while dictating
   - the dictation loop with all shortcuts
   - the end-of-episode review without AI
   - My words with the offline dictionary
   - the library
   - signed Mac and unsigned Windows builds on GitHub Releases
4. **AI:** episode review, words in context, sentence explanation; connected with *Sign in with ChatGPT* (once OpenAI approves Eksigo), or Eksigo AI (section 6).
5. **Accounts and sync:** desktop sign-in, sync endpoints, *Today* from the phone's listening history.
6. **iPhone v2:** new screens on the reused engine (tabs: Listen, Discover, Review, Me); missed-sentence playlist (hash match first), spaced-repetition review, My words and history.
7. **Eksigo AI:** the server part, then the desktop, payment with Stripe, the privacy policy and terms, a real test purchase, and opening it (section 6).
8. **Speaking:** Speak, retelling by topic with AI feedback (section 2, designed 2026-12-05); Real Talk, feedback on the learner's own conversations (section 2, designed 2026-12-07); shadowing later.
9. **Later:**
   - audio fingerprint matching on the phone
   - automatic ad detection
   - the shared transcript cache
   - the web page for Android users
   - `winget` and Homebrew

---

## 14. Open questions

- **Accent colour:** Linear's lavender as in the design canvas, or Eksigo's own colour so the app doesn't look like Linear. Fonts: Inter and JetBrains Mono (free to bundle) stand in for Linear's own faces.
- **Licenses:** MIT plus AGPL as proposed in section 10, or one license for everything?
- **Offline dictionaries** for Japanese, Korean, Spanish and French speakers, with licenses that allow bundling.
- **Whisper models:** which sizes to offer. Test speed on an older Windows laptop.
- **Reading the publisher's transcript and aligning it to the audio:** how well it works across the formats feeds use (SRT, VTT, JSON, HTML).
- **iPhone release:** the next App Store submission is iPhone v2 (section 13, step 6), as an update to the same app record (`com.eksigo.app`). The free companion no longer needs the Paid Apps Agreement.
