import AVFoundation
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

    private func texts(_ text: String) -> [String] { TalkReview.article(words(text)).lines.map(\.said) }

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
        let said = TalkReview.article(words("Yesterday I go to the interview, and he don't ask much question.")).lines
        let answer = #"""
        Here: {"sentences": [{"n": 1, "mistakes": [{"wrong": "go", "right": "went", "why": "w"}, {"wrong": "he DON’T", "right": "he didn't", "why": "w"},
          {"wrong": "much question", "right": "many questions"}, {"wrong": "never said", "right": "x"}, {"wrong": "the interview", "right": "The interview."}],
          "better": "Yesterday I ⟦went⟧ to the interview, and he ⟦didn't ask many questions⟧.", "note": " n ", "phrase": "ask many questions", "meaning": " 问很多问题 "}]}
        """#
        let l = try TalkReview.takeIn(said, [0], answer)[0]
        #expect(l.said == "Yesterday I ⟦go⟧ to the interview, and ⟦he don't⟧ ask ⟦much question.⟧")
        #expect(l.text == said[0].said && l.mistakes.count == 3 && l.note == "n" && l.phrase == "ask many questions" && l.meaning == "问很多问题" && l.reviewed)
        #expect(l.better.marks.map(\.0) == ["Yesterday I ", "went", " to the interview, and he ", "didn't ask many questions", "."])
    }

    @Test func aBetterVersionThatChangesNothingIsNone() throws {
        let said = TalkReview.article(words("I very like it. Yeah it was totally. It was very very long.")).lines
        let lines = try TalkReview.takeIn(said, [0, 1, 2], #"""
        {"sentences": [{"n": 1, "mistakes": [{"wrong": "I", "right": "We"}, {"wrong": "very like", "right": "really like"}]},
          {"n": 2, "better": "Yeah, it was totally!", "note": "x", "phrase": "totally"}, {"n": 3, "better": "It ⟦went on forever⟧.", "phrase": "take ages", "meaning": "花很久"}]}
        """#)
        #expect(lines[0].said == "⟦I⟧ ⟦very like⟧ it.")
        #expect(lines[1].saidWell && lines[1].note.isEmpty && lines[1].phrase.isEmpty)
        #expect(lines[2].phrase == "went on forever" && lines[2].meaning == "" && !lines[2].saidWell, "a meaning of other words isn't its meaning")
        // One kept from before the AI was asked for the meaning.
        let old = try JSONDecoder().decode(SaidLine.self, from: Data(#"{"id": 0, "at": 1, "said": "a", "reviewed": true, "mistakes": [], "better": "b", "note": "", "phrase": "b"}"#.utf8))
        #expect(old.meaning == nil && old.phrase == "b")
    }

    @Test func answersGoToTheirSentencesAndEmptyOnesAreRejected() throws {
        let lines = TalkReview.article(words("One is here. Then he go. Three is here.")).lines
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
        let lines = TalkReview.article(words("So I think it is very nice. I think we go at afternoon. Um, I think it was very, very good, you know.")).lines
        for bad in ["", "{}", #"{"summary": "  "}"#] { #expect(throws: TalkReview.Unreadable.self) { try TalkReview.whole(bad, lines) } }
        let f = try TalkReview.whole(#"""
        {"title": "A chat", "summary": "Fine.", "habits": [{"word": "very", "count": 14, "alternatives": ["really", " "]}, {"word": "I think", "opener": true, "count": 1},
          {"word": " "}, {"word": "trailing off", "count": 5}, {"word": "never said", "count": 1}]}
        """#, lines)
        #expect(f.habits.map(\.word) == ["very", "I think", "trailing off"] && f.habits.map(\.count) == [3, 3, 5])
        #expect(f.habits[0].alternatives == ["really"])
    }

    @Test func theLastSentenceWaitsUntilItIsOver() {
        let said = words("Yeah. So I go there. It was nice. And then")
        let end = said.last!.end
        let (lines, rest) = TalkReview.article(said, from: 7, over: false, heardTo: end + 1)
        #expect(lines.map(\.said) == ["Yeah. So I go there.", "It was nice."] && lines.map(\.id) == [7, 8] && rest.map(\.text) == ["And", "then"])
        #expect(TalkReview.article(said, over: false, heardTo: end + 5).lines.count == 3)
        #expect(TalkReview.article(said).lines.count == 3)
        #expect(TalkReview.article(words("Yeah, okay. | | So I go.")).lines.map(\.reviewed) == [true, false], "nothing to learn from yeah")
    }

    @Test func theMostHelpfulComesFirst() throws {
        var t = Talk(id: "a", startedAt: .now)
        t.lines = (0..<5).map { SaidLine(id: $0, at: Double($0), said: "So we go.") }
        t.lines = try TalkReview.takeIn(t.lines, [0, 1, 2, 3, 4], #"""
        {"sentences": [{"n": 1, "better": "a", "help": 3}, {"n": 2, "better": "b", "help": 9}, {"n": 3, "help": 9}, {"n": 4, "better": "d", "help": "x"}, {"n": 5, "better": "e", "help": 3}]}
        """#)
        #expect(t.toLearn.map(\.id) == [1, 0, 4, 3])
        t.lines = TalkReview.ranked(t.lines, #"{"summary": "s", "first": [5, 3, 99, 2, 5]}"#)
        #expect(t.toLearn.map(\.id) == [4, 1, 0, 3])
        #expect(TalkReview.ranked(t.lines, #"{"summary": "s"}"#) == t.lines)
    }

    /// A recording is read while it grows, and when it was cut off: its header doesn't say how long it is.
    @Test func aRecordingIsReadWhileItGrows() throws {
        let url = URL.temporaryDirectory.appending(path: UUID().uuidString + ".caf")
        defer { try? FileManager.default.removeItem(at: url) }
        let samples = (0..<400_000).map { Int16(truncatingIfNeeded: $0) }
        func bytes(_ r: Range<Int>) -> Data { samples[r].withUnsafeBytes { Data($0) } }
        let size = { (n: UInt64) in withUnsafeBytes(of: n.bigEndian) { Data($0) } }
        var file = Data("caff".utf8) + Data([0, 1, 0, 0]) + Data("desc".utf8) + size(32) + Data(count: 32)
        file += Data("free".utf8) + size(100) + Data(count: 100) + Data("data".utf8) + size(.max) + Data(count: 4)
        try (file + bytes(0..<200_000)).write(to: url)
        let format = try #require(AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true))
        let sound = try GrowingSound(url, from: 1, for: format)
        func firstSample(_ b: AVAudioPCMBuffer) -> Int16 { withExtendedLifetime(b) { b.int16ChannelData![0][0] } }
        let first = try #require(sound.next())
        #expect(first.frameLength == 160_000 && firstSample(first) == samples[16_000])
        #expect(sound.next()?.frameLength == 24_000 && sound.next() == nil)
        let more = try FileHandle(forWritingTo: url)
        try more.seekToEnd()
        try more.write(contentsOf: bytes(200_000..<400_000))
        #expect(firstSample(try #require(sound.next())) == samples[200_000])
        // To another format, nothing is lost between the pieces.
        let other = try #require(AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, channels: 1, interleaved: false))
        let converted = try GrowingSound(url, from: 0, for: other)
        var frames = 0
        while let b = converted.next() { frames += Int(b.frameLength) }
        #expect((1_195_000...1_200_000).contains(frames), "all but what the converter still holds at the very end: \(frames)")
        try Data("nonsense".utf8).write(to: url)
        #expect(throws: GrowingSound.Unreadable.self) { try GrowingSound(url, from: 0, for: format) }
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
