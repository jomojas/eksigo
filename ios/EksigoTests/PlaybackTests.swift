import AVFoundation
import Foundation
import SwiftData
import Testing
@testable import Eksigo

/// Sentences in review and on a word's page: one that waits for its file's size to be checked doesn't start after a
/// stop or a newer one.
@MainActor
struct ClipPlayerTests {
    static func sentence(_ name: String) -> WordContext {
        WordContext(audioUrl: "https://example.com/\(name).mp3", idx: 1, sentence: "A sentence.", sentenceStartMs: 1000,
                    sentenceEndMs: 3000, bytes: 1000)
    }

    /// The slow address answers after 300 ms, the others at once; all serve the computer's file.
    static func player() -> ClipPlayer {
        let clips = ClipPlayer()
        clips.sizeOf = { url in
            try? await Task.sleep(for: .milliseconds(url.absoluteString.contains("slow") ? 300 : 10))
            return 1000
        }
        return clips
    }

    @Test func stoppingDropsASentenceStillBeingChecked() async throws {
        let clips = Self.player()
        clips.play(Self.sentence("slow"))
        clips.stop()
        try await Task.sleep(for: .milliseconds(600))
        #expect(clips.playing == nil)
    }

    @Test func theLatestSentenceWins() async throws {
        let clips = Self.player()
        clips.play(Self.sentence("slow"))
        clips.play(Self.sentence("fast"))
        try await Task.sleep(for: .milliseconds(600))
        #expect(clips.playing == "https://example.com/fast.mp3|1")
        clips.stop()
    }

    /// Two words from one address, saved from two different files (other ads): only the one whose file it still is.
    @Test func eachSentenceNeedsItsOwnFile() async throws {
        let clips = Self.player()
        var other = Self.sentence("fast")
        other.bytes = 2000
        await clips.prepare([Self.sentence("fast"), other])
        #expect(clips.canPlay(Self.sentence("fast")) && !clips.canPlay(other))

        let later = Self.player()
        await later.prepare([Self.sentence("fast")])
        later.play(other)
        #expect(later.playing == nil && !later.canPlay(other) && later.canPlay(Self.sentence("fast")))
    }

    /// No connection when the sentences were checked: they can play once a later check gets an answer.
    @Test func aCheckWithoutAnAnswerIsMadeAgain() async {
        let clips = Self.player()
        let answers = clips.sizeOf
        clips.sizeOf = { _ in nil }
        await clips.prepare([Self.sentence("fast")])
        #expect(!clips.canPlay(Self.sentence("fast")))
        clips.sizeOf = answers
        await clips.prepare([Self.sentence("fast")])
        #expect(clips.canPlay(Self.sentence("fast")))
    }

    /// The learner leaves the page while the sentences are being checked.
    @Test func aCheckThatWasStoppedRefusesNothing() async {
        let clips = Self.player()
        clips.sizeOf = { _ in
            try? await Task.sleep(for: .seconds(30))
            return nil
        }
        let check = Task { await clips.prepare([Self.sentence("fast")]) }
        try? await Task.sleep(for: .milliseconds(100))
        check.cancel()
        await check.value
        #expect(clips.canPlay(Self.sentence("fast")))
    }
}

/// An episode played to the end, or marked played, plays again from the beginning.
@MainActor
@Suite(.serialized)
struct ReplayTests {
    let container = try! ModelContainer(for: Schema(Store.schema), configurations: ModelConfiguration(isStoredInMemoryOnly: true))

    /// Five seconds of silence, as a WAV file.
    static func silence() throws -> URL {
        let rate = 8000, seconds = 5
        let samples = rate * seconds
        var data = Data()
        func u32(_ v: Int) { withUnsafeBytes(of: UInt32(v).littleEndian) { data.append(contentsOf: $0) } }
        func u16(_ v: Int) { withUnsafeBytes(of: UInt16(v).littleEndian) { data.append(contentsOf: $0) } }
        data.append(contentsOf: Array("RIFF".utf8)); u32(36 + samples * 2)
        data.append(contentsOf: Array("WAVEfmt ".utf8)); u32(16); u16(1); u16(1); u32(rate); u32(rate * 2); u16(2); u16(16)
        data.append(contentsOf: Array("data".utf8)); u32(samples * 2)
        data.append(Data(count: samples * 2))
        let url = FileManager.default.temporaryDirectory.appending(path: "replay-test-\(UUID()).wav")
        try data.write(to: url)
        return url
    }

    func waitFor(_ condition: () -> Bool) async throws {
        for _ in 0..<60 where !condition() { try await Task.sleep(for: .milliseconds(50)) }
    }

    @Test func markedPlayedThenPlayStartsAtTheBeginning() async throws {
        let saved = UserDefaults.standard.data(forKey: "upNext")
        let last = UserDefaults.standard.string(forKey: "lastEpisode")
        defer {
            UserDefaults.standard.set(saved, forKey: "upNext")
            UserDefaults.standard.set(last, forKey: "lastEpisode")
        }
        UserDefaults.standard.removeObject(forKey: "upNext")
        let file = try Self.silence()
        defer { try? FileManager.default.removeItem(at: file) }
        let defaults = UserDefaults(suiteName: "replay-test-\(UUID())")!
        let center = PlaybackCenter(settings: AppSettings(defaults: defaults), store: RecordStore(context: container.mainContext, defaults: defaults),
                                    context: container.mainContext)
        let episode = PodcastEpisode(audioUrl: file, title: "Silence", summary: "", duration: 5, showTitle: "Show")
        center.play(episode, at: 3)
        try await waitFor { center.playhead >= 2.9 }
        #expect(center.playhead >= 2.9)

        center.markPlayed()
        #expect(center.position == 0)
        #expect(Store.record(for: episode, in: container.mainContext).played)
        try await waitFor { center.playhead < 0.5 }
        #expect(center.playhead < 0.5)

        center.togglePlayPause()
        #expect(center.isPlaying)
        #expect(!Store.record(for: episode, in: container.mainContext).played)
        center.pause()
    }
}
