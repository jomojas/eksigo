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
}
