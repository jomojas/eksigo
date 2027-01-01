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

    /// The English words of `file`, each with its time. `progress` is from 0 to 1.
    static func words(in file: URL, progress: @escaping @Sendable (Double) -> Void) async throws -> [Transcript.Word] {
        guard #available(iOS 26.0, *), let locale = await Transcripts.englishLocale() else { throw Unavailable() }
        let transcriber = SpeechTranscriber(locale: locale, transcriptionOptions: [], reportingOptions: [],
                                            attributeOptions: [.audioTimeRange, .transcriptionConfidence])
        // Apple's English model, fetched once.
        if let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) { try await request.downloadAndInstall() }
        let audio = try AVAudioFile(forReading: file)
        let length = Double(audio.length) / audio.processingFormat.sampleRate
        guard length > 0.5 else { return [] }
        let analyzer = SpeechAnalyzer(modules: [transcriber])
        let reader = Task {
            var out: [Transcript.Word] = []
            for try await result in transcriber.results {
                if confidence(result.text) >= sure { out += Transcripts.words(result.text) }
                let upTo = result.range.end.seconds
                if upTo.isFinite { progress(min(1, upTo / length)) }
            }
            return out
        }
        do {
            return try await withTaskCancellationHandler {
                if let last = try await analyzer.analyzeSequence(from: audio) {
                    try await analyzer.finalizeAndFinish(through: last)
                } else {
                    await analyzer.cancelAndFinishNow()
                }
                return try await reader.value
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
