import Foundation
import SwiftData
import Testing
@testable import Eksigo

@MainActor
struct PracticeTests {
    static let now = 1_800_000_000
    static let today = now - 3600

    static func word(_ text: String, level: String = "new", due: Int? = nil, added: Int = 0, meaning: String = "") -> Word {
        Word(text: text, meaning: meaning.isEmpty ? "meaning of \(text)" : meaning, dueAt: due, level: level, addedAt: added,
             contexts: [WordContext(audioUrl: "https://example.com/a.mp3", title: "Ep", idx: 1, sentence: "I want to \(text) now.",
                                    sentenceStartMs: 1000, sentenceEndMs: 4000)])
    }

    @Test func aPhraseAnswerLeavesOutTheEnglishWords() {
        #expect(Self.word("itchy jumper", meaning: "itchy: a. 渴望的, 痒的\njumper: n. 跳跃者, 工作服").answer == "a. 渴望的, 痒的 · n. 跳跃者, 工作服")
        #expect(Self.word("residents", meaning: "n. 居民, 居住者\na. 居留的").answer == "n. 居民, 居住者")
    }

    @Test func onlyAWordFromAnEpisodeShowsItsSentence() {
        var rng = SystemRandomNumberGenerator()
        let ai = WordContext(title: "Ask AI", sentence: "I came across an old photo.", addedAt: 20, fromAi: true)
        var looked = Self.word("come across")
        looked.contexts = [ai]
        #expect(looked.episodeContext == nil)
        var heard = Self.word("follow through", added: 10)
        heard.contexts.append(ai)
        #expect(heard.episodeContext?.title == "Ep")
        // The practice card uses the episode's sentence even when an AI answer's is newer.
        #expect(PracticeRules.item(heard, all: [heard], now: Self.now, random: &rng).context.fromEpisode == true)
        // A word only from an AI answer is still practised, without a sentence on its card.
        #expect(PracticeRules.item(looked, all: [looked], now: Self.now, random: &rng).context.fromEpisode == false)
    }

    @Test func reviewingAheadTakesTheSoonestWordsFirst() {
        var rng = SystemRandomNumberGenerator()
        let words = [Self.word("later", level: "familiar", due: Self.now + 9000), Self.word("soon", level: "learning", due: Self.now + 100),
                     Self.word("fresh"), Self.word("done", level: "known", due: Self.now + 50)]
        #expect(PracticeRules.ahead(words: words, now: Self.now, random: &rng).map(\.word.text) == ["soon", "later", "fresh"])
    }

    @Test func wordsAreFoundInTheirSentence() {
        #expect(PracticeRules.split("People were likely to follow through.", "follow through") == ["People were likely to ", "follow through", "."])
        #expect(PracticeRules.split("Well, honestly", "well honestly") == ["", "Well, honestly", ""])
        #expect(PracticeRules.split("Put it in the in-tray.", "in") == ["Put it ", "in", " the in-tray."])
        #expect(PracticeRules.split("It’s fine", "it's") == ["", "It’s", " fine"])
        #expect(PracticeRules.split("Nothing here", "gist") == nil)
        #expect(PracticeRules.wordsOf("Follow-through!") == ["follow-through"])
    }

    @Test func dueWordsComeFirstAndNewOnesAreLimited() {
        var words = (0..<15).map { Self.word("new\($0)", added: $0) }
        words.append(Self.word("due-later", level: "learning", due: Self.now - 10, added: 100))
        words.append(Self.word("due-first", level: "familiar", due: Self.now - 1000, added: 101))
        words.append(Self.word("not-due", level: "known", due: Self.now + 1000, added: 102))
        // Three new words started today already.
        let reviews = ["new0", "new1", "new2"].map { Review(word: $0, at: Self.today + 10, mode: "recall", grade: 3) }
        let counts = PracticeRules.counts(words: words, reviews: reviews, now: Self.now, today: Self.today)
        #expect(counts == .init(due: 2, new: PracticeRules.newPerDay - 3))
        var rng = SystemRandomNumberGenerator()
        let queue = PracticeRules.queue(words: words, reviews: reviews, now: Self.now, today: Self.today, random: &rng)
        #expect(queue.map(\.word.text).prefix(2) == ["due-first", "due-later"])
        #expect(queue.count == 2 + 7)
        #expect(queue[2].word.text == "new0")
    }

    @Test func newWordsPickFromFourMeanings() {
        let words = ["a", "b", "c", "d"].map { Self.word($0) }
        var rng = SystemRandomNumberGenerator()
        let item = PracticeRules.item(words[0], all: words, now: Self.now, random: &rng)
        #expect(item.mode == "pick")
        #expect(item.choices.count == 4)
        #expect(item.choices.contains(item.answer))
        // Too few other words: recall instead.
        let alone = PracticeRules.item(words[0], all: Array(words.prefix(2)), now: Self.now, random: &rng)
        #expect(alone.mode == "recall")
    }

    @Test func gradingChangesTheWordAndAddsAReview() throws {
        let container = try ModelContainer(for: Schema(Store.schema), configurations: ModelConfiguration(isStoredInMemoryOnly: true))
        let defaults = UserDefaults(suiteName: "practice-test-\(UUID())")!
        let store = RecordStore(context: container.mainContext, defaults: defaults)
        let w = Self.word("follow through")
        // As the computer sent it, with a field this version doesn't know.
        var json = try #require(try JSONSerialization.jsonObject(with: JSONEncoder().encode(w)) as? [String: Any])
        json["somethingNew"] = 7
        try store.apply([SyncChange(kind: "word", key: w.key, changedAt: 1, data: AnyJSON(json))])
        #expect(store.records(dirtyOnly: true).isEmpty)

        var rng = SystemRandomNumberGenerator()
        let item = PracticeRules.item(store.word(w.key)!, all: store.words, now: Self.now, random: &rng)
        let level = store.grade(item, grade: 3, mode: "recall", correct: nil, typed: "", seconds: 12,
                                now: Date(timeIntervalSince1970: TimeInterval(Self.now)))
        #expect(level == .familiar)
        let saved = store.word(w.key)!
        #expect(saved.level == "familiar")
        #expect(saved.dueAt == Self.now + 3 * 86400)
        #expect(saved.contexts[0].practisedAt == Self.now)
        #expect(store.json("word", w.key)?["somethingNew"] as? Int == 7)
        let review = try #require(store.json("review", "follow through|\(Self.now)|recall"))
        #expect(review["grade"] as? Int == 3)
        #expect(review["correct"] is NSNull)
        let dirty = Set(store.records(dirtyOnly: true).map(\.kind))
        #expect(dirty == ["word", "review"])
        store.flush()
        #expect(store.days.first { $0.kind == "words" }?.seconds == 12)
    }

    /// The computer's file size comes with each sentence: without it the phone played an ad-inserting podcast's own
    /// file, where the sentence is somewhere else.
    @Test func aSentenceKeepsTheComputersFileSize() {
        let c = WordContext.from(json: ["audioUrl": "https://example.com/a.mp3", "sentence": "I want to go.", "idx": 2,
                                        "sentenceStartMs": 1000, "sentenceEndMs": 2000, "bytes": 25_079_747])
        #expect(c.bytes == 25_079_747)
        #expect(WordContext.from(json: ["sentence": "No size."]).bytes == nil)
    }

    /// A sentence the phone can't play (another file, the learner's own audio) isn't asked as a gap: the meaning is.
    @Test func aWordWhoseSentenceCantPlayIsAskedByItsMeaning() throws {
        let all = ["one", "two", "three", "four"].map { Self.word($0, level: "familiar", due: Self.now - 10) }
        var rng = SystemRandomNumberGenerator()
        var item = PracticeRules.item(all[0], all: all, now: Self.now, random: &rng)
        #expect(item.mode == "recall")
        item.heard = false
        #expect(item.mode == "pick")
        // Too few other words for four meanings: still asked as a gap.
        var alone = PracticeRules.item(all[0], all: [all[0]], now: Self.now, random: &rng)
        alone.heard = false
        #expect(alone.mode == "recall")
    }

    /// The computer sends a word too large to sync with its sentences without them: it's practised as the word alone,
    /// and such words don't take the places of other due words.
    @Test func aWordWithoutSentencesIsPractisedAsTheWordAlone() {
        var rng = SystemRandomNumberGenerator()
        let bare = (0..<PracticeRules.perSession).map { i in
            var w = Self.word("bare\(i)", level: "learning", due: Self.now - 1000 + i, added: i)
            w.contexts = []
            return w
        }
        let heard = Self.word("heard", level: "familiar", due: Self.now - 10, added: 50)
        let words = bare + [heard]
        let counts = PracticeRules.counts(words: words, reviews: [], now: Self.now, today: Self.today)
        let queue = PracticeRules.queue(words: words, reviews: [], now: Self.now, today: Self.today, random: &rng)
        #expect(queue.count == min(counts.total, PracticeRules.perSession))
        #expect(queue.map(\.word.text) == bare.map(\.text))
        let alone = queue[0]
        #expect(!alone.context.fromEpisode)
        #expect(!alone.context.playable)
        #expect(alone.gap == nil)

        let fewer = PracticeRules.queue(words: [bare[0], heard], reviews: [], now: Self.now, today: Self.today, random: &rng)
        #expect(fewer.map(\.word.text) == ["bare0", "heard"])
        #expect(PracticeRules.ahead(words: [bare[0]], now: Self.now, random: &rng).count == 1)
    }
}
