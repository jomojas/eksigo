import AVFoundation
import Foundation
import Speech

/// Writes a recorded conversation down on this phone, word for word, with Apple's speech recognition (iOS 26). It
/// leaves a learner's mistakes in, and is quick: half an hour takes well under a minute.
nonisolated enum TalkWriter {
    struct Unavailable: Error {}

    static func supported() async -> Bool {
        guard #available(iOS 26.0, *) else { return false }
        guard SpeechTranscriber.isAvailable else { return false }
        return await Transcripts.englishLocale() != nil
    }

    /// Whatever isn't English comes out as words the recogniser isn't sure of at all: measured on speech in two
    /// languages, English phrases average 0.76 to 0.98, Chinese ones 0.04 to 0.28, and mixed ones about 0.3.
    static let sure = 0.5

    /// Writes down `file` from `from` seconds on, also while it is still being recorded. What was said is handed to
    /// `heard` as it is understood, with how far the recording has been listened to. It is over when `ended` says that
    /// nothing more is recorded and all of it was read.
    static func follow(_ file: URL, from: Double, ended: @escaping @MainActor () -> Bool,
                       heard: @escaping @MainActor ([Transcript.Word], Double) -> Void) async throws {
        guard #available(iOS 26.0, *), let locale = await Transcripts.englishLocale() else { throw Unavailable() }
        let transcriber = SpeechTranscriber(locale: locale, transcriptionOptions: [], reportingOptions: [],
                                            attributeOptions: [.audioTimeRange, .transcriptionConfidence])
        // Apple's English model, fetched once.
        if let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) { try await request.downloadAndInstall() }
        guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [transcriber]) else { throw Unavailable() }
        let sound = try GrowingSound(file, from: from, for: format)
        let analyzer = SpeechAnalyzer(modules: [transcriber])
        let reader = Task {
            for try await result in transcriber.results {
                let words = confidence(result.text) >= sure ? Transcripts.words(result.text) : []
                let upTo = result.range.end.seconds
                guard upTo.isFinite else { continue }
                await heard(words.map { .init(text: $0.text, start: $0.start + from, end: $0.end + from) }, from + upTo)
            }
        }
        do {
            try await withTaskCancellationHandler {
                // Read only as fast as it is understood: three hours of sound don't fit in memory.
                let input = AsyncStream<AnalyzerInput> {
                    while !Task.isCancelled {
                        let over = await ended()
                        if let buffer = sound.next() { return AnalyzerInput(buffer: buffer) }
                        if over { return nil }
                        try? await Task.sleep(for: .seconds(3))
                    }
                    return nil
                }
                if let last = try await analyzer.analyzeSequence(input) {
                    try await analyzer.finalizeAndFinish(through: last)
                } else {
                    await analyzer.cancelAndFinishNow()
                }
                try await reader.value
            } onCancel: {
                reader.cancel()
            }
        } catch {
            reader.cancel()
            await analyzer.cancelAndFinishNow()
            throw error
        }
    }

    /// A phrase's average, the longer words counting for more.
    @available(iOS 26.0, *)
    private static func confidence(_ text: AttributedString) -> Double {
        var (sum, count) = (0.0, 0.0)
        for run in text.runs {
            guard let c = run[AttributeScopes.SpeechAttributes.ConfidenceAttribute.self] else { continue }
            let n = Double(text[run.range].characters.count)
            sum += c * n
            count += n
        }
        return count > 0 ? sum / count : 1
    }
}

/// The sound in a recording that may still be going on, or was cut off when the app was closed. `TalkRecorder` writes
/// plain 16 kHz 16-bit samples into a CAF file, whose header only says how many there are once it is finished, so they
/// are read straight from it.
nonisolated final class GrowingSound: @unchecked Sendable {
    struct Unreadable: Error {}

    static let rate = 16_000.0
    private let handle: FileHandle
    private let plain = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: rate, channels: 1, interleaved: true)!
    private let wanted: AVAudioFormat
    private let converter: AVAudioConverter?
    private var at: UInt64

    /// From `from` seconds on, in pieces the recogniser takes.
    init(_ file: URL, from: Double, for wanted: AVAudioFormat) throws {
        handle = try FileHandle(forReadingFrom: file)
        self.wanted = wanted
        converter = wanted == plain ? nil : AVAudioConverter(from: plain, to: wanted)
        guard let start = try Self.samples(in: handle) else { throw Unreadable() }
        at = start + UInt64(max(0, from) * Self.rate) * 2
    }

    deinit { try? handle.close() }

    /// Where the samples begin: behind the header of the data chunk. Nil when it isn't such a file.
    static func samples(in handle: FileHandle) throws -> UInt64? {
        try handle.seek(toOffset: 0)
        guard try handle.read(upToCount: 8)?.prefix(4) == Data("caff".utf8) else { return nil }
        var at: UInt64 = 8
        while let head = try handle.read(upToCount: 12), head.count == 12 {
            // The chunk's data begins with a number of its own, the edit count.
            if head.prefix(4) == Data("data".utf8) { return at + 12 + 4 }
            at += 12 + head.suffix(8).reduce(0) { $0 << 8 | UInt64($1) }
            try handle.seek(toOffset: at)
        }
        return nil
    }

    /// Up to ten more seconds, or nil when no more has been written yet.
    func next() -> AVAudioPCMBuffer? {
        guard (try? handle.seek(toOffset: at)) != nil, var data = try? handle.read(upToCount: Int(Self.rate) * 2 * 10) else { return nil }
        if data.count % 2 == 1 { data.removeLast() }
        // A tenth of a second at least.
        guard data.count >= 3200, let buffer = AVAudioPCMBuffer(pcmFormat: plain, frameCapacity: AVAudioFrameCount(data.count / 2)) else { return nil }
        buffer.frameLength = buffer.frameCapacity
        data.withUnsafeBytes { buffer.int16ChannelData![0].update(from: $0.bindMemory(to: Int16.self).baseAddress!, count: data.count / 2) }
        at += UInt64(data.count)
        guard let converter else { return buffer }
        let most = AVAudioFrameCount(Double(buffer.frameLength) * wanted.sampleRate / Self.rate) + 1024
        guard let out = AVAudioPCMBuffer(pcmFormat: wanted, frameCapacity: most) else { return nil }
        var given = false
        converter.convert(to: out, error: nil) { _, status in
            status.pointee = given ? .noDataNow : .haveData
            given = true
            return buffer
        }
        return out
    }
}
