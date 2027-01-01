import Foundation

// Real Talk on the phone (DESIGN.md section 2, "Real Talk on the iPhone"): what is kept of a conversation, and its
// review, sentence by sentence. The review works as on the computer (desktop/src-tauri/src/realtalk_feedback.rs), with
// the same instructions (Resources/prompts.json is a copy of backend/app/prompts.json; a test keeps them the same).

/// One sentence the learner said, with its review.
nonisolated struct SaidLine: Codable, Equatable, Identifiable, Sendable {
    struct Mistake: Codable, Equatable, Sendable {
        var wrong = ""
        var right = ""
        var why = ""
    }

    /// Its place in the conversation, from 0.
    var id: Int
    /// When it was said, in seconds.
    var at: Double
    /// Their words, the wrong ones in ⟦ ⟧.
    var said: String
    /// The AI has been through it. Without mistakes and `better`, it was said well.
    var reviewed = false
    var mistakes: [Mistake] = []
    /// The whole sentence as a native speaker would say it, what changed in ⟦ ⟧. Empty when it was said well.
    var better = ""
    /// Why `better` sounds more natural, where it isn't a mistake.
    var note = ""
    /// The few words of `better` worth learning, for Words.
    var phrase = ""
    /// What `phrase` means. Nil in one reviewed before the AI was asked for it.
    var meaning: String?
    /// How much this helps the learner, for the order on the page: the AI's 1 to 10, and above that the ones it picked
    /// out of the whole conversation, the first of them highest. Nil in one reviewed before there was an order.
    var help: Int?

    var text: String { said.unmarked }
    var saidWell: Bool { reviewed && mistakes.isEmpty && better.isEmpty }
}

/// The conversation as a whole.
nonisolated struct TalkFeedback: Codable, Equatable, Sendable {
    struct Habit: Codable, Equatable, Sendable {
        var word = ""
        /// It is how they start sentences.
        var opener = false
        var count = 0
        var alternatives: [String] = []
        var note = ""
    }

    var title = ""
    var summary = ""
    var focus = ""
    var sinceLast = ""
    var habits: [Habit] = []
}

nonisolated struct Talk: Codable, Equatable, Identifiable, Sendable {
    enum State: String, Codable, Sendable {
        /// Being recorded. Found at launch: the app was closed while it listened.
        case recording
        /// Over, and the rest of its sound is being written down.
        case writing
        /// On its way to ChatGPT, or waiting for it (`problem` says why).
        case asking
        case done
        /// Too little English to review.
        case short
    }

    var id: String
    var startedAt: Date
    var seconds: Double = 0
    /// How long the learner spoke English, in seconds.
    var spoken: Double = 0
    var state: State = .recording
    /// The sentences that won't change any more. They are reviewed while the conversation is still going on.
    var lines: [SaidLine] = []
    /// How much of the sound is written down, in seconds, and the words after the last finished sentence. Nil in a
    /// conversation from before it was written down while it is recorded.
    var heardTo: Double?
    var rest: [Transcript.Word]?
    var feedback: TalkFeedback?
    /// The language the reviews are in.
    var lang = ""
    /// Why it is held up, in English (translated where it is shown).
    var problem: String?
    /// Answers in a row that couldn't be read: after three it waits for the learner to try again.
    var badAnswers = 0
    /// Sentences an answer left out: asked about once more.
    var missed: Set<Int> = []
    /// Left out again: they stay without a review.
    var givenUp: Set<Int> = []

    var title: String { feedback.map(\.title).flatMap { $0.isEmpty ? nil : $0 } ?? L("Conversation") }
    var reviewedCount: Int { lines.count(where: \.reviewed) }
    /// It is still being recorded or written down.
    var live: Bool { state == .recording || state == .writing }
    /// The sentences there is something to learn from, the most helpful first.
    var toLearn: [SaidLine] {
        lines.filter { !$0.better.isEmpty || !$0.mistakes.isEmpty }
            .sorted { ($0.help ?? 0, $0.mistakes.count, $1.at) > ($1.help ?? 0, $1.mistakes.count, $0.at) }
    }
}

extension String {
    nonisolated var unmarked: String { replacing("⟦", with: "").replacing("⟧", with: "") }

    /// In pieces, the ones in ⟦ ⟧ flagged.
    nonisolated var marks: [(String, Bool)] {
        var out: [(String, Bool)] = []
        var rest = self[...]
        while let open = rest.firstIndex(of: "⟦"), let close = rest[open...].firstIndex(of: "⟧") {
            if open > rest.startIndex { out.append((String(rest[..<open]), false)) }
            out.append((String(rest[rest.index(after: open)..<close]), true))
            rest = rest[rest.index(after: close)...]
        }
        if !rest.isEmpty { out.append((String(rest).unmarked, false)) }
        return out
    }
}

/// Reviewing what was said: what the AI is asked, and its answers checked against the words that were really said.
nonisolated enum TalkReview {
    /// Less than this isn't a conversation to review.
    static let fewestWords = 5
    private static let atOnce = 30
    private static let wordsAtOnce = 450
    private static let before = 4
    /// While the conversation goes on, sentences are sent once there are this many, or the first has waited this long:
    /// one at a time would use up the learner's plan on the instructions.
    private static let few = 8
    private static let patience = 60.0
    /// The AI picks the best from the corrections it gave the highest marks, so many at most.
    private static let bestOf = 60

    struct Unreadable: Error {}

    // MARK: The article

    /// What was said, sentence by sentence: a sentence stays whole unless it runs on for very long, and a pause to
    /// think doesn't end one. The last one may still go on, unless it is `over` or nothing was said for a while after it:
    /// then its words are the `rest`. Numbered on from `first`.
    static func article(_ words: [Transcript.Word], from first: Int = 0, over: Bool = true, heardTo: Double = 0) -> (lines: [SaidLine], rest: [Transcript.Word]) {
        var groups: [[Transcript.Word]] = []
        var current: [Transcript.Word] = []
        for (i, w) in words.enumerated() {
            current.append(w)
            let next = i + 1 < words.count ? words[i + 1] : nil
            if next == nil, !over, heardTo - w.end < 4 { break }
            let pause = next.map { $0.start - w.end >= 4 } ?? true
            // "Yeah." goes with what follows it.
            let fullStop = current.count >= 3 && endsSentence(w.text) && (next.map { startsUpper($0.text) } ?? true)
            if pause || fullStop {
                groups += broken(current)
                current = []
            }
        }
        let lines = groups.enumerated().map { i, g in
            let said = g.map(\.text).joined(separator: " ")
            return SaidLine(id: first + i, at: g[0].start, said: said, reviewed: onlySounds(said))
        }
        return (lines, current)
    }

    /// Nothing but "yeah", "okay", "um": there is nothing to learn from it, so the AI isn't asked.
    private static func onlySounds(_ text: String) -> Bool {
        let sounds: Set<String> = ["yeah", "yes", "yep", "yup", "no", "nope", "ok", "okay", "um", "uh", "uhm", "hmm", "mm", "mhm", "mm-hmm", "uh-huh", "oh", "ah",
                                   "right", "so", "well", "sure", "hi", "bye"]
        return tokens(text).allSatisfy(sounds.contains)
    }

    /// Seconds of speech, without the silences between phrases.
    static func spoken(_ words: [Transcript.Word]) -> Double {
        zip(words, words.dropFirst()).reduce(words.last.map { $0.end - $0.start } ?? 0) { $0 + min($1.1.start - $1.0.start, $1.0.end - $1.0.start + 1) }
    }

    private static func endsSentence(_ word: String) -> Bool {
        let w = word.trimmingCharacters(in: CharacterSet(charactersIn: "\"'”’)]"))
        guard let last = w.last, ".?!…".contains(last) else { return false }
        return !(["mr.", "mrs.", "ms.", "dr.", "st.", "vs.", "etc.", "e.g.", "i.e.", "u.s.", "u.k.", "a.m.", "p.m."].contains(w.lowercased()) || (w.count == 2 && w.first!.isLetter))
    }

    private static func startsUpper(_ word: String) -> Bool {
        word.first { $0.isLetter || $0.isNumber }.map { $0.isUppercase || $0.isNumber } ?? false
    }

    /// A sentence of over 60 words, cut at the comma nearest its middle, or else at its longest pause.
    private static func broken(_ words: [Transcript.Word]) -> [[Transcript.Word]] {
        guard words.count > 60 else { return [words] }
        let places = 3..<(words.count - 3)
        let fromMiddle = { (i: Int) in abs(i - words.count / 2) }
        let comma = places.filter { ",;:—–".contains(words[$0 - 1].text.last ?? " ") }.min { fromMiddle($0) < fromMiddle($1) }
        let at = comma ?? places.max { a, b in
            let (pa, pb) = (words[a].start - words[a - 1].end, words[b].start - words[b - 1].end)
            return pa == pb ? fromMiddle(a) > fromMiddle(b) : pa < pb
        }!
        return broken(Array(words[..<at])) + broken(Array(words[at...]))
    }

    // MARK: What is asked

    /// The next sentences to ask about, in order.
    static func next(_ lines: [SaidLine], skipping: Set<Int>) -> [Int] {
        var out: [Int] = []
        var words = 0
        for l in lines where !l.reviewed && !skipping.contains(l.id) {
            words += l.said.split(separator: " ").count
            if !out.isEmpty, out.count == atOnce || words > wordsAtOnce { break }
            out.append(l.id)
        }
        return out
    }

    /// Whether `asked` are worth a request while the conversation still goes on.
    static func due(_ asked: [Int], in t: Talk) -> Bool {
        guard let first = asked.first else { return false }
        guard asked.count >= few || (t.heardTo ?? 0) - t.lines[first].at >= patience else { return false }
        return enough(t.lines)
    }

    static func enough(_ lines: [SaidLine]) -> Bool { lines.reduce(0) { $0 + tokens($1.text).count } >= fewestWords }

    static func question(_ lines: [SaidLine], _ asked: [Int]) -> String {
        let said = lines[max(0, asked[0] - before)..<asked[0]].map(\.text)
        let context = said.isEmpty ? "" : "Said just before, not to be marked:\n\(said.joined(separator: "\n"))\n\n"
        return context + "The sentences to mark:\n" + numbered(asked.map { lines[$0] })
    }

    static func wholeQuestion(_ lines: [SaidLine], last: Talk?) -> String {
        var text = ""
        if let last, let f = last.feedback {
            text = "The feedback on their last conversation:\nSummary: \(f.summary)\nTo work on: \(f.focus)\n" + mistakes(last.lines, atMost: 12)
            for h in f.habits { text += "- \"\(h.word)\" \(h.count) times\n" }
            text += "\n"
        }
        let found = mistakes(lines, atMost: 200)
        let best = lines.filter { !$0.better.isEmpty }.sorted { ($0.help ?? 0, $0.mistakes.count, $1.id) > ($1.help ?? 0, $1.mistakes.count, $0.id) }
            .prefix(bestOf).sorted { $0.id < $1.id }.map { "- \($0.id + 1): \($0.better.unmarked)\n" }.joined()
        return text + "This conversation:\n\(numbered(lines))\n\nThe mistakes found:\n\(found.isEmpty ? "none\n" : found)"
            + "\nThe corrections that may help the most:\n\(best.isEmpty ? "none\n" : best)"
    }

    private static func numbered(_ lines: [SaidLine]) -> String { lines.map { "\($0.id + 1). \($0.text)" }.joined(separator: "\n") }

    private static func mistakes(_ lines: [SaidLine], atMost: Int) -> String {
        lines.flatMap { l in l.mistakes.map { "- \(l.id + 1): \($0.wrong) → \($0.right)\n" } }.prefix(atMost).joined()
    }

    // MARK: What is answered

    /// The fields an answer leaves out are empty.
    private struct Answer: Decodable {
        let n: Int
        let mistakes: [SaidLine.Mistake]
        let better, note, phrase, meaning: String
        let help: Double

        enum Key: CodingKey { case n, mistakes, better, note, phrase, meaning, help, wrong, right, why }

        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: Key.self)
            n = (try? c.decode(Int.self, forKey: .n)) ?? 0
            let text = { (k: Key) in (try? c.decode(String.self, forKey: k)) ?? "" }
            (better, note, phrase, meaning) = (text(.better), text(.note), text(.phrase), text(.meaning))
            help = (try? c.decode(Double.self, forKey: .help)) ?? 0
            var all: [SaidLine.Mistake] = []
            if var list = try? c.nestedUnkeyedContainer(forKey: .mistakes) {
                while !list.isAtEnd {
                    let m = try list.nestedContainer(keyedBy: Key.self)
                    let text = { (k: Key) in (try? m.decode(String.self, forKey: k)) ?? "" }
                    all.append(.init(wrong: text(.wrong), right: text(.right), why: text(.why)))
                }
            }
            mistakes = all
        }
    }

    private static func json(in answer: String) throws -> Data {
        guard let a = answer.firstIndex(of: "{"), let b = answer.lastIndex(of: "}"), a < b else { throw Unreadable() }
        return Data(answer[a...b].utf8)
    }

    /// `lines` with the reviews in `answer` to the question about `asked`. One without any is unreadable.
    static func takeIn(_ lines: [SaidLine], _ asked: [Int], _ answer: String) throws -> [SaidLine] {
        struct Answers: Decodable { let sentences: [Answer] }
        guard let answers = try? JSONDecoder().decode(Answers.self, from: json(in: answer)) else { throw Unreadable() }
        var out = lines
        var taken = 0
        // Numbered from 1. One it wasn't asked about, or answered twice, is left as it is.
        for a in answers.sentences where asked.contains(a.n - 1) && !out[a.n - 1].reviewed {
            out[a.n - 1] = review(out[a.n - 1], a)
            taken += 1
        }
        guard taken > 0 else { throw Unreadable() }
        return out
    }

    /// The review made to fit what was really said: a mistake quoting words that aren't in the sentence is dropped,
    /// and a better version that changes nothing is none.
    private static func review(_ line: SaidLine, _ a: Answer) -> SaidLine {
        let words = line.text.split(whereSeparator: \.isWhitespace).map(String.init)
        var mark: [Int?] = Array(repeating: nil, count: words.count)
        var out = SaidLine(id: line.id, at: line.at, said: "", reviewed: true)
        for m in a.mistakes {
            let (wrong, right) = (m.wrong.unmarked.trimmed, m.right.unmarked.trimmed)
            guard let place = place(wrong, in: words), tokens(wrong) != tokens(right) else { continue }
            for i in place { mark[i] = out.mistakes.count }
            out.mistakes.append(.init(wrong: wrong, right: right, why: m.why.trimmed))
        }
        for (i, w) in words.enumerated() {
            if i > 0 { out.said += " " }
            if let n = mark[i], i == 0 || mark[i - 1] != n { out.said += "⟦" }
            out.said += w
            if let n = mark[i], i + 1 == words.count || mark[i + 1] != n { out.said += "⟧" }
        }
        guard tokens(a.better.unmarked) != tokens(line.text), !a.better.trimmed.isEmpty else { return out }
        out.better = a.better.trimmed
        out.note = a.note.trimmed
        out.help = Int(min(10, max(0, a.help)))
        let phrase = a.phrase.unmarked.trimmed
        let fits = place(phrase, in: out.better.unmarked.split(whereSeparator: \.isWhitespace).map(String.init)) != nil
        out.phrase = fits ? phrase : out.better.marks.first { $0.1 }?.0.trimmed ?? ""
        // The meaning is of the AI's own phrase, not of what stands in for it.
        out.meaning = fits ? a.meaning.trimmed : ""
        return out
    }

    /// The AI's look at the whole. One without a summary is unreadable. Habits are counted here: the AI counts badly.
    static func whole(_ answer: String, _ lines: [SaidLine]) throws -> TalkFeedback {
        struct Whole: Decodable {
            struct Habit: Decodable {
                let word: String?, opener: Bool?, count: Int?, alternatives: [String]?, note: String?
            }
            let title: String?, summary: String?, focus: String?, sinceLast: String?, habits: [Habit]?
        }
        guard let w = try? JSONDecoder().decode(Whole.self, from: json(in: answer)), let summary = w.summary?.trimmed, !summary.isEmpty else { throw Unreadable() }
        let habits = (w.habits ?? []).compactMap { h -> TalkFeedback.Habit? in
            guard let word = h.word?.trimmed, !word.isEmpty else { return nil }
            let counted = count(word, opening: h.opener ?? false, lines)
            let n = counted > 0 ? counted : h.count ?? 0
            guard n > 1 else { return nil }
            return .init(word: word, opener: h.opener ?? false, count: n, alternatives: Array((h.alternatives ?? []).filter { !$0.trimmed.isEmpty }.prefix(4)), note: h.note?.trimmed ?? "")
        }
        return TalkFeedback(title: String((w.title ?? "").trimmed.prefix(90)), summary: summary, focus: (w.focus ?? "").trimmed,
                            sinceLast: (w.sinceLast ?? "").trimmed, habits: Array(habits.prefix(4)))
    }

    /// `lines` with the corrections the AI picked out of the whole conversation above the rest, in its order. Without
    /// that list the marks are enough.
    static func ranked(_ lines: [SaidLine], _ answer: String) -> [SaidLine] {
        struct First: Decodable { let first: [Int] }
        guard let first = try? JSONDecoder().decode(First.self, from: json(in: answer)).first else { return lines }
        var out = lines
        var help = 10 + first.count
        for n in first where out.indices.contains(n - 1) && !out[n - 1].better.isEmpty && (out[n - 1].help ?? 0) <= 10 {
            out[n - 1].help = help
            help -= 1
        }
        return out
    }

    private static func count(_ habit: String, opening: Bool, _ lines: [SaidLine]) -> Int {
        let want = tokens(habit)
        guard !want.isEmpty else { return 0 }
        return lines.reduce(0) { n, l in
            var have = tokens(l.text)
            if opening {
                let fillers = have.prefix { ["um", "uh", "so", "yeah", "and", "but", "well"].contains($0) && !want.contains($0) }
                have.removeFirst(fillers.count)
                return n + (have.starts(with: want) ? 1 : 0)
            }
            guard have.count >= want.count else { return n }
            return n + (0...(have.count - want.count)).count { have[$0..<($0 + want.count)].elementsEqual(want) }
        }
    }

    // MARK: Words

    /// Lower case, curly quotes made straight, punctuation trimmed from the ends of each word.
    static func tokens(_ text: String) -> [String] {
        text.split(whereSeparator: \.isWhitespace).compactMap { w in
            let t = w.lowercased().replacing("’", with: "'").replacing("‘", with: "'")
                .trimmingCharacters(in: CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-")).inverted)
            return t.isEmpty ? nil : t
        }
    }

    /// Where the words of `quote` stand in `words`. Case and punctuation don't matter.
    private static func place(_ quote: String, in words: [String]) -> Range<Int>? {
        let want = tokens(quote)
        let have = words.enumerated().flatMap { i, w in tokens(w).map { (i, $0) } }
        guard !want.isEmpty, have.count >= want.count else { return nil }
        for from in 0...(have.count - want.count) where zip(have[from...], want).allSatisfy({ $0.1 == $1 }) {
            return have[from].0..<(have[from + want.count - 1].0 + 1)
        }
        return nil
    }
}

private extension String {
    nonisolated var trimmed: String { trimmingCharacters(in: .whitespacesAndNewlines) }
}

/// What ChatGPT is told (as `instructions` in desktop/src-tauri/src/prompts.rs).
nonisolated enum Prompts {
    private struct File: Decodable {
        let learner, learner_english, about_english: String
        let features: [String: String]
    }

    private static let file: File? = Bundle.main.url(forResource: "prompts", withExtension: "json")
        .flatMap { try? Data(contentsOf: $0) }.flatMap { try? JSONDecoder().decode(File.self, from: $0) }

    /// `lang` is the language the app is in, which the answer is written in.
    static func instructions(_ feature: String, lang: AppLanguage) -> String {
        guard let file, let text = file.features[feature] else { return "" }
        let language: String? = switch lang {
        case .chinese: "Simplified Chinese"
        case .japanese: "Japanese"
        case .korean: "Korean"
        case .french: "French"
        case .spanish: "Spanish"
        case .system, .english: nil
        }
        return text.replacing("<<learner>>", with: language == nil ? file.learner_english : file.learner)
            .replacing("<<about>>", with: file.about_english)
            .replacing("<<language>>", with: language ?? "English")
    }
}
