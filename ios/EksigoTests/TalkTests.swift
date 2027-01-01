import Foundation
import Testing
@testable import Eksigo

/// Reviewing a conversation: the same rules as the computer's (realtalk_feedback.rs).
struct TalkTests {
    /// Words a quarter of a second apart; "|" marks a two-second pause.
    private func words(_ text: String) -> [Transcript.Word] {
        var t = 1.0
        var out: [Transcript.Word] = []
        for w in text.split(separator: " ") {
            if w == "|" { t += 2; continue }
            out.append(.init(text: String(w), start: t, end: t + 0.2))
            t += 0.25
        }
        return out
    }

    private func texts(_ text: String) -> [String] { TalkReview.article(words(text)).map(\.said) }

    @Test func whatWasSaidStaysInWholeSentences() {
        #expect(texts("Yeah. So I go there | yesterday evening. Really? Yes, it was nice.") == ["Yeah. So I go there yesterday evening.", "Really? Yes, it was nice."])
        #expect(texts("so I think | | we should") == ["so I think", "we should"])
        #expect(texts("I met Mr. Smith at 5 p.m. He was late.") == ["I met Mr. Smith at 5 p.m. He was late."])
        let long = Array(repeating: "word", count: 50).joined(separator: " ")
        #expect(texts(long).count == 1)
        #expect(texts("\(long), \(long)").map { $0.split(separator: " ").count } == [50, 50])
        #expect(texts(long + " " + long).count == 2)
        #expect(texts("").isEmpty)
    }

    @Test func aReviewFitsWhatWasSaid() throws {
        let said = TalkReview.article(words("Yesterday I go to the interview, and he don't ask much question."))
        let answer = #"""
        Here: {"sentences": [{"n": 1, "mistakes": [{"wrong": "go", "right": "went", "why": "w"}, {"wrong": "he DON’T", "right": "he didn't", "why": "w"},
          {"wrong": "much question", "right": "many questions"}, {"wrong": "never said", "right": "x"}, {"wrong": "the interview", "right": "The interview."}],
          "better": "Yesterday I ⟦went⟧ to the interview, and he ⟦didn't ask many questions⟧.", "note": " n ", "phrase": "ask many questions"}]}
        """#
        let l = try TalkReview.takeIn(said, [0], answer)[0]
        #expect(l.said == "Yesterday I ⟦go⟧ to the interview, and ⟦he don't⟧ ask ⟦much question.⟧")
        #expect(l.text == said[0].said && l.mistakes.count == 3 && l.note == "n" && l.phrase == "ask many questions" && l.reviewed)
        #expect(l.better.marks.map(\.0) == ["Yesterday I ", "went", " to the interview, and he ", "didn't ask many questions", "."])
    }

    @Test func aBetterVersionThatChangesNothingIsNone() throws {
        let said = TalkReview.article(words("I very like it. Yeah it was totally. It was very very long."))
        let lines = try TalkReview.takeIn(said, [0, 1, 2], #"""
        {"sentences": [{"n": 1, "mistakes": [{"wrong": "I", "right": "We"}, {"wrong": "very like", "right": "really like"}]},
          {"n": 2, "better": "Yeah, it was totally!", "note": "x", "phrase": "totally"}, {"n": 3, "better": "It ⟦went on forever⟧.", "phrase": "take ages"}]}
        """#)
        #expect(lines[0].said == "⟦I⟧ ⟦very like⟧ it.")
        #expect(lines[1].saidWell && lines[1].note.isEmpty && lines[1].phrase.isEmpty)
        #expect(lines[2].phrase == "went on forever" && !lines[2].saidWell)
    }

    @Test func answersGoToTheirSentencesAndEmptyOnesAreRejected() throws {
        let lines = TalkReview.article(words("One is here. Then he go. Three is here."))
        for bad in ["", "no json", "{}", #"{"sentences": []}"#, #"{"sentences": [{"n": 9}]}"#, #"{"sentences": [{"n": 1}]}"#] {
            #expect(throws: TalkReview.Unreadable.self) { try TalkReview.takeIn(lines, [1, 2], bad) }
        }
        let out = try TalkReview.takeIn(lines, [1, 2], #"{"sentences": [{"n": 2, "better": "Then he ⟦goes⟧."}, {"n": 2}, {"n": 0}, {"n": 1}]}"#)
        #expect(out.map(\.reviewed) == [false, true, false] && out[1].better == "Then he ⟦goes⟧.")
        #expect(TalkReview.next(out, skipping: [2]) == [0])
    }

    @Test func aFewDozenSentencesGoAtOnce() {
        let lines = (0..<70).map { SaidLine(id: $0, at: 0, said: "so we talk") }
        #expect(TalkReview.next(lines, skipping: []).count == 30)
        let long = (0..<3).map { SaidLine(id: $0, at: 0, said: Array(repeating: "word", count: 200).joined(separator: " ")) }
        #expect(TalkReview.next(long, skipping: []) == [0, 1])
        let q = TalkReview.question(lines, [30, 31])
        #expect(q.hasPrefix("Said just before, not to be marked:\nso we talk\n") && q.hasSuffix("The sentences to mark:\n31. so we talk\n32. so we talk"))
        #expect(TalkReview.question(lines, [0]).hasPrefix("The sentences to mark:\n1. "))
    }

    @Test func theWholeIsCheckedAndHabitsCounted() throws {
        let lines = TalkReview.article(words("So I think it is very nice. I think we go at afternoon. Um, I think it was very, very good, you know."))
        for bad in ["", "{}", #"{"summary": "  "}"#] { #expect(throws: TalkReview.Unreadable.self) { try TalkReview.whole(bad, lines) } }
        let f = try TalkReview.whole(#"""
        {"title": "A chat", "summary": "Fine.", "habits": [{"word": "very", "count": 14, "alternatives": ["really", " "]}, {"word": "I think", "opener": true, "count": 1},
          {"word": " "}, {"word": "trailing off", "count": 5}, {"word": "never said", "count": 1}]}
        """#, lines)
        #expect(f.habits.map(\.word) == ["very", "I think", "trailing off"] && f.habits.map(\.count) == [3, 3, 5])
        #expect(f.habits[0].alternatives == ["really"])
    }

    /// ChatGPT on the phone is told the same as on the computer.
    @Test func theInstructionsAreTheComputers() throws {
        let here = URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        let theirs = here.deletingLastPathComponent().appending(path: "backend/app/prompts.json")
        #expect(try Data(contentsOf: theirs) == Data(contentsOf: here.appending(path: "Eksigo/Resources/prompts.json")), "copy backend/app/prompts.json to ios/Eksigo/Resources/")
        for feature in ["real-talk-lines", "real-talk-summary"] {
            for lang in AppLanguage.allCases {
                let i = Prompts.instructions(feature, lang: lang)
                #expect(i.count > 500 && !i.contains("<<"))
            }
        }
        #expect(Prompts.instructions("real-talk-lines", lang: .chinese).contains("write in Simplified Chinese"))
    }
}
