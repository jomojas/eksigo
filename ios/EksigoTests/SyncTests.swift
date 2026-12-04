import Foundation
import SwiftData
import Testing
@testable import Eksigo

@MainActor
struct SyncTests {
    /// Kept for the whole test: the store's context lives in it.
    let container = try! ModelContainer(for: Schema(Store.schema), configurations: ModelConfiguration(isStoredInMemoryOnly: true))

    func store() throws -> RecordStore {
        RecordStore(context: container.mainContext, defaults: UserDefaults(suiteName: "sync-test-\(UUID())")!)
    }

    @Test func incomingChangesReplaceUnlessChangedHereLater() throws {
        let s = try store()
        s.put("listen", "a", ["audioUrl": "a", "positionS": 10])
        let mine = s.records(dirtyOnly: true)[0].changedAt
        // An older change from elsewhere doesn't overwrite what this phone changed since.
        s.apply([SyncChange(kind: "listen", key: "a", changedAt: mine - 1, data: AnyJSON(["audioUrl": "a", "positionS": 99]))])
        #expect(s.listens[0].positionS == 10)
        // A newer one does.
        s.apply([SyncChange(kind: "listen", key: "a", changedAt: mine + 1, data: AnyJSON(["audioUrl": "a", "positionS": 50]))])
        #expect(s.listens[0].positionS == 50)
        #expect(s.records(dirtyOnly: true).isEmpty)
        // A deletion removes it.
        s.apply([SyncChange(kind: "listen", key: "a", changedAt: mine + 2, deleted: true)])
        #expect(s.listens.isEmpty)
    }

    @Test func whatTheServerTookIsNoLongerDirty() throws {
        let s = try store()
        s.put("listen", "a", ["audioUrl": "a"])
        let sent = s.records(dirtyOnly: true).map { SyncChange(kind: $0.kind, key: $0.key, changedAt: $0.changedAt) }
        // Changed again before the answer came: still to send.
        s.put("listen", "a", ["audioUrl": "a", "positionS": 3])
        s.sent(sent)
        #expect(s.records(dirtyOnly: true).count == 1)
        let again = s.records(dirtyOnly: true).map { SyncChange(kind: $0.kind, key: $0.key, changedAt: $0.changedAt) }
        s.sent(again)
        #expect(s.records(dirtyOnly: true).isEmpty)
    }

    @Test func anotherAccountKeepsOnlyThisPhonesListeningAndDays() throws {
        let s = try store()
        s.apply([SyncChange(kind: "word", key: "gist", changedAt: 1, data: AnyJSON(["text": "gist"])),
                 SyncChange(kind: "day", key: "2026-11-13|dictation|desktop-1", changedAt: 1,
                            data: AnyJSON(["day": "2026-11-13", "kind": "dictation", "seconds": 60, "device": "desktop-1"]))])
        s.put("listen", "a", ["audioUrl": "a"])
        s.addSeconds(30, kind: "listening")
        s.flush()
        s.startOver()
        #expect(s.words.isEmpty)
        #expect(Set(s.records(dirtyOnly: true).map(\.kind)) == ["listen", "day"])
        #expect(s.days.allSatisfy { $0.device == s.device })
    }

    @Test func daysAddUpWholeSeconds() throws {
        let s = try store()
        s.addSeconds(0.6, kind: "listening")
        s.flush()
        #expect(s.days.isEmpty)
        s.addSeconds(0.6, kind: "listening")
        s.flush()
        #expect(s.days.first?.seconds == 1)
        s.addSeconds(10, kind: "listening")
        s.flush()
        #expect(s.days.first?.seconds == 11)
    }

    @Test func changesTravelAsTheApiWantsThem() throws {
        let change = SyncChange(kind: "review", key: "gist|1|recall", changedAt: 5,
                                data: AnyJSON(["grade": 1, "correct": NSNull(), "ok": true, "x": 0.5, "n": 0]))
        let json = try #require(try JSONSerialization.jsonObject(with: JSONEncoder().encode(change)) as? [String: Any])
        #expect(json["deleted"] == nil)
        let data = try #require(json["data"] as? [String: Any])
        #expect(data["grade"] as? Int == 1)
        #expect(data["correct"] is NSNull)
        // 0 and 1 stay numbers; true stays a boolean.
        #expect((data["n"] as? NSNumber).map { CFGetTypeID($0) != CFBooleanGetTypeID() } == true)
        #expect((data["ok"] as? NSNumber).map { CFGetTypeID($0) == CFBooleanGetTypeID() } == true)
        #expect(data["x"] as? Double == 0.5)
        let back = try JSONDecoder().decode(SyncChange.self, from: JSONEncoder().encode(change))
        #expect(back == change)
    }

    static func ctx(_ idx: Int, _ sentence: String, practised: Int? = nil) -> [String: Any] {
        ["idx": idx, "sentence": sentence, "practisedAt": practised.map { $0 as Any } ?? NSNull()]
    }

    /// Graded here, while the computer added a sentence: the phone's newer copy is kept and sent, with both sentences.
    @Test func aWordChangedOnBothKeepsBothSentences() throws {
        let s = try store()
        s.apply([SyncChange(kind: "word", key: "gist", changedAt: 1_000,
                            data: AnyJSON(["text": "gist", "level": "new", "contexts": [Self.ctx(0, "One.")]]))])
        s.update("word", "gist") { $0["level"] = "familiar" }
        let mine = s.records(dirtyOnly: true)[0].changedAt
        s.apply([SyncChange(kind: "word", key: "gist", changedAt: mine - 1,
                            data: AnyJSON(["text": "gist", "level": "new", "contexts": [Self.ctx(0, "One."), Self.ctx(3, "Two.")]]))])
        let w = try #require(s.word("gist"))
        #expect(w.level == "familiar")
        #expect(w.contexts.map(\.sentence) == ["One.", "Two."])
        #expect(s.records(dirtyOnly: true).count == 1)

        // The computer's copy is newer: it wins, and keeps the sentence practised here.
        s.update("word", "gist") { json in
            var c = json["contexts"] as! [[String: Any]]
            c[0]["practisedAt"] = 500
            json["contexts"] = c
        }
        let later = s.records(dirtyOnly: true)[0].changedAt + 10
        s.apply([SyncChange(kind: "word", key: "gist", changedAt: later,
                            data: AnyJSON(["text": "gist", "level": "known", "contexts": [Self.ctx(0, "One.")]]))])
        let w2 = try #require(s.word("gist"))
        #expect(w2.level == "known")
        #expect(w2.contexts.map(\.sentence) == ["One.", "Two."])
        #expect(w2.contexts[0].practisedAt == 500)
        // It differs from what came, so it goes back, newer than that copy.
        let r = try #require(s.records(dirtyOnly: true).first)
        #expect(r.changedAt == later + 1)
    }

    /// A word too large for the server is sent without its oldest sentences; a record that can't fit isn't sent.
    @Test func aRecordTooLargeIsCutOrHeldBack() throws {
        let long = String(repeating: "x", count: 900)
        let contexts = (0..<40).map { Self.ctx($0, "\($0) \(long)") }
        let cut = try #require(Syncer.fitted("word", ["text": "gist", "contexts": contexts]))
        let kept = try #require(cut["contexts"] as? [[String: Any]])
        #expect(kept.count > 1 && kept.count < 40)
        #expect((kept.last?["sentence"] as? String)?.hasPrefix("39 ") == true)
        #expect(Syncer.fitted("word", ["text": "gist", "note": String(repeating: "n", count: 20_000)]) == nil)
        #expect(Syncer.fitted("listen", ["audioUrl": "a"]) != nil)
    }

    /// Deleted on the computer while the card was open here: answering it doesn't bring it back.
    @Test func answeringAWordDeletedElsewhereDoesntBringItBack() throws {
        let s = try store()
        s.apply([SyncChange(kind: "word", key: "gist", changedAt: 1, data: AnyJSON(["text": "gist", "contexts": [Self.ctx(0, "One.")]]))])
        var rng = SystemRandomNumberGenerator()
        let word = try #require(s.word("gist"))
        let item = try #require(PracticeRules.item(word, all: s.words, now: 1_000, random: &rng))
        s.apply([SyncChange(kind: "word", key: "gist", changedAt: 2, deleted: true)])
        s.grade(item, grade: 3, mode: "recall", correct: nil, typed: "", seconds: 5)
        s.know(item)
        #expect(s.word("gist") == nil)
        #expect(s.records(dirtyOnly: true).filter { $0.kind != "day" }.isEmpty)
    }
}

struct StatsTests {
    let cal: Calendar = {
        var c = Calendar(identifier: .gregorian)
        c.timeZone = TimeZone(identifier: "UTC")!
        return c
    }()

    @Test func streaksCountDaysInARow() {
        let today = Date(timeIntervalSince1970: 1_794_528_000)  // 2026-11-13 00:00 UTC
        let byDay = ["2026-11-13": 60, "2026-11-12": 30, "2026-11-11": 10, "2026-11-09": 100]
        #expect(Stats.streak(byDay, today: today, calendar: cal) == 3)
        // Nothing yet today: the streak up to yesterday still counts.
        #expect(Stats.streak(["2026-11-12": 30, "2026-11-11": 10], today: today, calendar: cal) == 2)
        #expect(Stats.bestStreak(byDay, calendar: cal) == 3)
    }

    @Test func missedWordsAreMarked() {
        let r = Compare.align("People were likely to follow through.", "People were likely to fall.")
        #expect(r.sentence.filter(\.marked).map(\.text) == ["follow through."])
        #expect(r.typed.filter(\.marked).map(\.text) == ["fall."])
        let gap = Compare.align("It’s less about willpower than about friction.", "It’s than about friction.")
        #expect(gap.sentence.filter(\.marked).map(\.text) == ["less about willpower"])
        #expect(gap.typed.map(\.text).joined() == "It’s ___ than about friction.")
    }
}
