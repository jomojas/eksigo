import AVFoundation
import Foundation
import Speech
import os

/// What is said in an episode, sentence by sentence, with each word's time: made on this phone from the episode's own
/// file, so the times match what plays, whatever ads the podcast put in that copy.
nonisolated struct Transcript: Codable, Sendable, Equatable {
    struct Word: Codable, Sendable, Equatable {
        var text: String
        var start: Double
        var end: Double
    }

    struct Sentence: Codable, Sendable, Equatable, Identifiable {
        var id: Int
        var words: [Word]
        var start: Double { words.first?.start ?? 0 }
        var end: Double { words.last?.end ?? 0 }
        var text: String { words.map(\.text).joined(separator: " ") }
    }

    /// The size of the file it was made from: another copy of the episode (other ads) needs its own.
    var bytes: Int64?
    var sentences: [Sentence] = []
    /// Made to the end of the file.
    var done = false
    /// How far the file has been listened through, in seconds.
    var upTo: Double = 0

    /// The sentence being said at `time`: the last one started by then (a pause belongs to the sentence before it).
    func index(at time: Double) -> Int? {
        var lo = 0, hi = sentences.count - 1, found: Int?
        while lo <= hi {
            let mid = (lo + hi) / 2
            if sentences[mid].start <= time + 0.05 { found = mid; lo = mid + 1 } else { hi = mid - 1 }
        }
        return found
    }

    /// Words into sentences: a sentence ends at . ? ! (or …), at a pause of more than 1.5 s, or after 45 words.
    static func sentences(from words: [Word], startingAt id: Int = 0) -> (sentences: [Sentence], rest: [Word]) {
        var out: [Sentence] = []
        var current: [Word] = []
        for w in words {
            if let last = current.last, w.start - last.end > 1.5 {
                out.append(Sentence(id: id + out.count, words: current))
                current = []
            }
            current.append(w)
            let ends = w.text.trimmingCharacters(in: CharacterSet(charactersIn: "\"”’)]")).last.map { ".?!…".contains($0) } ?? false
            // "Mr." and "e.g." don't end a sentence.
            if (ends && !abbreviation(w.text)) || current.count >= 45 {
                out.append(Sentence(id: id + out.count, words: current))
                current = []
            }
        }
        return (out, current)
    }

    private static func abbreviation(_ word: String) -> Bool {
        ["mr.", "mrs.", "ms.", "dr.", "st.", "vs.", "etc.", "e.g.", "i.e."].contains(word.lowercased())
    }
}

/// Makes and keeps transcripts: one episode at a time, the one playing, from its download. Kept on disk next to the
/// downloads; a transcript is made again only when the file changes.
@Observable
final class Transcripts {
    enum State: Equatable {
        /// Not started: no episode, or this iPhone can't (before iOS 26, or no English model for it).
        case idle
        /// The episode streams: it's downloading (by itself on Wi-Fi) so its own file can be read.
        case needsFile
        /// Apple's English model is being downloaded, once.
        case preparingModel
        case working
        case failed(String)
        case done
    }

    private(set) var key: String?
    private(set) var transcript: Transcript?
    private(set) var state: State = .idle
    /// Whether this iPhone can make transcripts at all (iOS 26 and an English model Apple supports here).
    private(set) var supported = false

    @ObservationIgnored private var task: Task<Void, Never>?
    @ObservationIgnored private let log = Logger(subsystem: "com.eksigo.app", category: "transcripts")

    nonisolated static var dir: URL { URL.applicationSupportDirectory.appending(path: "transcripts", directoryHint: .isDirectory) }

    init() {
        #if DEBUG
        // The simulator can't recognise speech: `-transcriptsOnDisk YES` shows transcripts put in its folder by hand.
        if UserDefaults.standard.bool(forKey: "transcriptsOnDisk") { supported = true; return }
        #endif
        if #available(iOS 26.0, *) {
            Task {
                let locale = await Self.englishLocale()
                supported = SpeechTranscriber.isAvailable && locale != nil
            }
        }
    }

    /// Follows the episode playing: shows its transcript, makes it if there isn't one for this file yet.
    func follow(_ episode: PodcastEpisode?, file: (url: URL, bytes: Int64?)?) {
        guard supported, let episode else {
            stop()
            return
        }
        if key != episode.key {
            stop()
            key = episode.key
            transcript = Self.load(episode.key)
        }
        guard let file else {
            // Streaming: only the episode's own file gives the right times, so it is downloaded first.
            if transcript?.done != true { state = .needsFile }
            return
        }
        let bytes = file.bytes ?? Self.size(file.url)
        if let t = transcript, t.bytes == bytes, t.done {
            state = .done
            return
        }
        guard task == nil else { return }
        transcript = Transcript(bytes: bytes)
        state = .working
        let key = episode.key
        if #available(iOS 26.0, *) {
            task = Task { await make(key: key, file: file.url, bytes: bytes) }
        }
    }

    private func stop() {
        task?.cancel()
        task = nil
        key = nil
        transcript = nil
        state = .idle
    }

    @available(iOS 26.0, *)
    private func make(key: String, file: URL, bytes: Int64?) async {
        do {
            guard let locale = await Self.englishLocale() else { state = .idle; return }
            let transcriber = SpeechTranscriber(locale: locale, transcriptionOptions: [], reportingOptions: [],
                                                attributeOptions: [.audioTimeRange])
            if let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
                state = .preparingModel
                try await request.downloadAndInstall()
                state = .working
            }
            let audio = try AVAudioFile(forReading: file)
            let analyzer = SpeechAnalyzer(modules: [transcriber])
            // Results arrive in order as the file is read: shown as they come, kept when the whole file is done.
            let reader = Task { [weak self] in
                var pending: [Transcript.Word] = []
                for try await result in transcriber.results {
                    pending += Self.words(result.text)
                    let (sentences, rest) = Transcript.sentences(from: pending, startingAt: self?.transcript?.sentences.count ?? 0)
                    pending = rest
                    let upTo = result.range.end.seconds
                    guard let self, self.key == key else { return }
                    self.transcript?.sentences += sentences
                    if upTo.isFinite { self.transcript?.upTo = upTo }
                }
                if let self, self.key == key, !pending.isEmpty {
                    // The id is read first: reading `transcript` inside the append, while it is being changed, stops
                    // the app (Swift's exclusive access check) when an episode's transcript is finished.
                    let id = self.transcript?.sentences.count ?? 0
                    self.transcript?.sentences.append(Transcript.Sentence(id: id, words: pending))
                }
            }
            if let last = try await analyzer.analyzeSequence(from: audio) {
                try await analyzer.finalizeAndFinish(through: last)
            } else {
                await analyzer.cancelAndFinishNow()
            }
            try await reader.value
            guard self.key == key, !Task.isCancelled else { return }
            transcript?.done = true
            if let t = transcript { Self.save(t, key: key) }
            state = .done
        } catch is CancellationError {
        } catch {
            log.error("transcript failed: \(error.localizedDescription)")
            if self.key == key { state = .failed(error.localizedDescription) }
        }
        if self.key == key { task = nil }
    }

    /// The words of a result, each with its time.
    @available(iOS 26.0, *)
    nonisolated private static func words(_ text: AttributedString) -> [Transcript.Word] {
        var out: [Transcript.Word] = []
        for run in text.runs {
            guard let range = run[AttributeScopes.SpeechAttributes.TimeRangeAttribute.self] else { continue }
            let piece = String(text[run.range].characters)
            for (i, part) in piece.split(whereSeparator: \.isWhitespace).enumerated() {
                let start = range.start.seconds, end = range.end.seconds
                guard start.isFinite, end.isFinite else { continue }
                // A run is normally one word; when it holds more, they share its time in turn.
                if i == 0 || out.isEmpty {
                    out.append(Transcript.Word(text: String(part), start: start, end: end))
                } else {
                    out.append(Transcript.Word(text: String(part), start: out[out.count - 1].end, end: end))
                }
            }
        }
        return out
    }

    @available(iOS 26.0, *)
    nonisolated private static func englishLocale() async -> Locale? {
        let preferred = Locale(identifier: Locale.current.region?.identifier == "GB" ? "en-GB" : "en-US")
        return await SpeechTranscriber.supportedLocale(equivalentTo: preferred)
    }

    // MARK: On disk

    nonisolated private static func url(_ key: String) -> URL { dir.appending(path: PlaybackCenter.fileName(for: key) + ".json") }

    nonisolated static func load(_ key: String) -> Transcript? {
        guard let data = try? Data(contentsOf: url(key)) else { return nil }
        return try? JSONDecoder().decode(Transcript.self, from: data)
    }

    /// The transcript goes with the download: a new download (maybe other ads) gets its own.
    nonisolated static func remove(_ key: String) {
        try? FileManager.default.removeItem(at: url(key))
    }

    nonisolated private static func save(_ t: Transcript, key: String) {
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try? JSONEncoder().encode(t).write(to: url(key), options: .atomic)
    }

    nonisolated private static func size(_ url: URL) -> Int64? {
        (try? FileManager.default.attributesOfItem(atPath: url.path)[.size] as? NSNumber)?.int64Value
    }
}
