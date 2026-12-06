import Foundation
import Testing
@testable import Eksigo

struct TranscriptTests {
    static func words(_ text: String, from start: Double = 0, gapAfter: Int? = nil, gap: Double = 0) -> [Transcript.Word] {
        var t = start
        return text.split(separator: " ").enumerated().map { i, w in
            defer { t += 0.4 + (i == gapAfter ? gap : 0) }
            return Transcript.Word(text: String(w), start: t, end: t + 0.3)
        }
    }

    @Test func sentencesEndAtFullStopsNotAtMister() {
        let (sentences, rest) = Transcript.sentences(from: Self.words("Hello, I'm Phil. And I'm Mr. Smith! Did you know that"))
        #expect(sentences.map(\.text) == ["Hello, I'm Phil.", "And I'm Mr. Smith!"])
        #expect(rest.map(\.text) == ["Did", "you", "know", "that"])
        #expect(sentences.map(\.id) == [0, 1])
    }

    @Test func aLongPauseEndsASentence() {
        let (sentences, rest) = Transcript.sentences(from: Self.words("so anyway the thing is", gapAfter: 1, gap: 2), startingAt: 7)
        #expect(sentences.map(\.text) == ["so anyway"])
        #expect(sentences.first?.id == 7)
        #expect(rest.count == 3)
    }

    @Test func theSentenceAtATimeIsTheLastStarted() {
        let (sentences, _) = Transcript.sentences(from: Self.words("One two. Three four. Five six."))
        let t = Transcript(sentences: sentences)
        #expect(t.index(at: 0) == 0)
        #expect(t.index(at: 0.9) == 1)
        // In the pause after a sentence, still that sentence.
        #expect(t.index(at: 1.45) == 1)
        #expect(t.index(at: 99) == 2)
        #expect(Transcript().index(at: 3) == nil)
    }

    @Test func wordsSharingATimedRunShareItsTime() {
        let words = Transcripts.spread(["hello", "there", "world"], start: 1, end: 2.5)
        #expect(words.map(\.text) == ["hello", "there", "world"])
        #expect(words.map(\.start) == [1, 1.5, 2])
        #expect(words.map(\.end) == [1.5, 2, 2.5])
        #expect(words.allSatisfy { $0.end > $0.start })
    }

    @Test func aRunWithoutATimeGivesNoWords() {
        #expect(Transcripts.spread(["a"], start: .nan, end: 1).isEmpty)
        #expect(Transcripts.spread([], start: 0, end: 1).isEmpty)
        #expect(Transcripts.spread(["a", "b"], start: 2, end: 1).map(\.end) == [2, 2])
    }
}
