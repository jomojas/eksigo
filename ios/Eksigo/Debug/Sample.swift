#if DEBUG
import Foundation

/// Made-up records, as if synced from the computer, to try the screens in the simulator (`-sample YES`).
enum Sample {
    /// Real Talk: one reviewed, one on its way, one waiting for the limit.
    static var talks: [Talk] {
        func line(_ id: Int, _ said: String, _ better: String = "", _ mistakes: [(String, String, String)] = [], note: String = "", phrase: String = "", meaning: String? = nil, help: Int? = nil, reviewed: Bool = true) -> SaidLine {
            SaidLine(id: id, at: Double(id) * 9, said: said, reviewed: reviewed, mistakes: mistakes.map { .init(wrong: $0.0, right: $0.1, why: $0.2) },
                     better: better, note: note, phrase: phrase, meaning: meaning, help: help)
        }
        let lines = [
            line(0, "So how was your week? Mine was a little crazy."),
            line(1, "Yesterday I ⟦have⟧ the interview and it was very very long.", "I ⟦had⟧ the interview yesterday, and it ⟦went on forever⟧.",
                 [("have", "had", "昨天的事，用过去时。")], note: "“went on forever” 形容一件事长得没完没了，比 very very long 更像口语。", phrase: "went on forever", meaning: "没完没了，拖了很久", help: 14),
            line(2, "They ⟦ask⟧ me ⟦much question⟧ about my last job.", "They ⟦asked⟧ me ⟦a lot of questions⟧ about my last job.",
                 [("ask", "asked", "过去时。"), ("much question", "a lot of questions", "question 可数，不用 much。")], phrase: "a lot of questions", meaning: "很多问题", help: 11),
            line(3, "I think I did okay, but I'm not sure."),
            line(4, "We can meet ⟦at afternoon⟧ if you have time.", "We could ⟦meet up in the afternoon⟧, if you're free.",
                 [("at afternoon", "in the afternoon", "早上、下午、晚上用 in the。")], note: "朋友之间见面，常说 meet up。", phrase: "meet up", meaning: "约着见面", help: 13),
            line(5, "I should have an answer in two weeks.", "I should ⟦hear back⟧ in ⟦a couple of weeks⟧.", note: "hear back 就是“收到回复”，面试后最常这么说。", phrase: "hear back", meaning: "收到回复", help: 12),
        ]
        let feedback = TalkFeedback(title: "Catching up after the interview", summary: "你讲得很清楚，朋友一听就懂。大部分错误都是说过去的事时用了现在时。",
                                    focus: "讲昨天的事时，动词用过去时：had、asked、went。", sinceLast: "上次的 “at afternoon” 还在，再练一练。",
                                    habits: [.init(word: "very", count: 9, alternatives: ["really", "pretty", "super"], note: "换着说，听起来更自然。"),
                                             .init(word: "I think", opener: true, count: 6, alternatives: ["I guess", "I feel like"])])
        let plain = lines.map { l in SaidLine(id: l.id, at: l.at, said: l.text) }
        return [Talk(id: "pretend", startedAt: .now, state: .recording, lines: Array(lines.prefix(5)) + plain.suffix(1)),
                Talk(id: "1", startedAt: .now - 1200, seconds: 640, state: .asking, lines: Array(lines.prefix(3)) + plain.dropFirst(3)),
                Talk(id: "2", startedAt: .now - 90_000, seconds: 1860, spoken: 700, state: .done, lines: lines, feedback: feedback),
                Talk(id: "3", startedAt: .now - 200_000, seconds: 300, state: .asking, lines: plain, problem: ChatGPT.Problem.limit.message)]
    }

    static func fill(_ store: RecordStore) {
        guard store.words.isEmpty else { return }
        let now = Int(Date.now.timeIntervalSince1970)
        let lastNight = Int(Calendar.current.startOfDay(for: .now).timeIntervalSince1970) - 3 * 3600
        let ep1 = ["audioUrl": "https://example.com/morning-walk/small-habits.mp3", "feedUrl": "https://example.com/morning-walk.rss",
                   "guid": "mw-112", "episode": "Why small habits beat big plans", "show": "The Morning Walk"]
        let ep2 = ["audioUrl": "https://example.com/city-science/rain.mp3", "feedUrl": "https://example.com/city-science.rss",
                   "guid": "cs-41", "episode": "What rain does to a city", "show": "City Science"]
        var changes: [SyncChange] = []
        func add(_ kind: String, _ key: String, _ data: [String: Any], at: Int = now) {
            changes.append(SyncChange(kind: kind, key: key, changedAt: Int64(at) * 1000, data: AnyJSON(data)))
        }
        let missed: [([String: String], Int, String, String)] = [
            (ep1, 12, "Most of us overestimate what a single day can hold.", "Most of us over estimate what a single day can hold."),
            (ep1, 31, "People who wrote down their plans were about twice as likely to follow through.",
             "People who wrote down their plans were about twice as likely to fall."),
            (ep1, 44, "It’s less about willpower than about friction.", "It’s than about friction."),
            (ep2, 5, "The drains under the old town were built for a smaller city.", "The trains under the old town were built for a smaller city."),
        ]
        for (ep, idx, text, typed) in missed {
            var d: [String: Any] = ep
            d.merge(["idx": idx, "startMs": idx * 9000, "endMs": idx * 9000 + 4200, "text": text, "typed": typed, "at": lastNight, "flagged": false]) { $1 }
            add("missed", "\(ep["audioUrl"]!)|\(idx)", d, at: lastNight)
        }
        var p1: [String: Any] = ep1
        p1.merge(["startedAt": lastNight - 2460, "updatedAt": lastNight, "finishedAt": lastNight, "seconds": 2460, "answered": 100,
                  "sentences": 100, "accuracy": 862]) { $1 }
        add("practice", "\(ep1["audioUrl"]!)|\(lastNight - 2460)", p1, at: lastNight)
        let words: [(String, String, String, String, Int?)] = [
            ("follow through", "贯彻到底；坚持完成\nto finish something you have started", "learning", "usually with “on”: follow through on a plan", now - 3600),
            ("overestimate", "高估", "new", "", nil),
            ("friction", "摩擦；阻力", "learning", "", now - 60),
            ("in the long run", "从长远来看", "familiar", "", now + 9 * 86400),
            ("doomscrolling", "没完没了地刷坏消息", "familiar", "", now + 12 * 86400),
            ("gist", "要点；大意", "known", "", now + 150 * 86400),
            ("put off", "推迟；拖延", "learning", "", now + 86400),
            ("hold up", "支撑；耽搁", "new", "", nil),
        ]
        for (i, (text, meaning, level, note, due)) in words.enumerated() {
            let sentence = i == 0 ? missed[1].2 : "We talked about \(text) on the way home."
            add("word", text, ["text": text, "headword": text, "ipa": i == 0 ? "/ˌfɒləʊ ˈθruː/" : "", "meaning": meaning, "note": note,
                               "explanation": "", "card": NSNull(), "dueAt": due.map { $0 as Any } ?? NSNull(), "level": level,
                               "addedAt": now - (10 - i) * 86400,
                               "contexts": [["audioUrl": ep1["audioUrl"]!, "title": ep1["episode"]!, "source": "podcast", "idx": 31,
                                             "sentence": sentence, "typed": "", "startMs": 280_000, "endMs": 281_000,
                                             "sentenceStartMs": 279_000, "sentenceEndMs": 283_200, "addedAt": now - (10 - i) * 86400]]])
        }
        // Looked up in an AI answer, not heard in an episode: the Words cards show only the word.
        add("word", "come across", ["text": "come across", "headword": "come across", "ipa": "", "meaning": "偶然遇到；偶然发现", "note": "",
                                    "explanation": "", "card": NSNull(), "dueAt": NSNull(), "level": "new", "addedAt": now - 3600,
                                    "contexts": [["title": "Ask AI", "idx": 0, "sentence": "I came across an old photo.", "typed": "",
                                                  "addedAt": now - 3600, "fromAi": true]]])
        for back in 0..<6 {
            let day = Stats.key(Date.now.addingTimeInterval(TimeInterval(-back * 86400)))
            add("day", "\(day)|dictation|desktop-sample", ["day": day, "kind": "dictation", "seconds": [2460, 1800, 0, 3000, 1200, 2400][back],
                                                           "device": "desktop-sample"])
        }
        try? store.apply(changes)
    }
}
#endif
