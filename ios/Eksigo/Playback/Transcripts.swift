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
    /// The number of the run in progress: work from an older run changes nothing.
    @ObservationIgnored private var run = 0
    /// The file the run in progress reads.
    @ObservationIgnored private var running: (url: URL, bytes: Int64?)?
    /// The finished transcript couldn't be saved yet.
    @ObservationIgnored private var unsaved = false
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
            // The download was removed (its transcript went with it) or the episode streams: only the episode's own
            // file gives the right times, so it is downloaded first.
            if task != nil {
                cancelRun()
                transcript = Self.load(episode.key)
                state = .idle
            }
            if transcript?.done != true { state = .needsFile }
            return
        }
        let bytes = file.bytes ?? Self.size(file.url)
        if let t = transcript, t.bytes == bytes, t.done {
            cancelRun()
            if unsaved { keep(t, key: episode.key) }
            state = .done
            return
        }
        // Already being made from this very file.
        if task != nil, running?.url == file.url, running?.bytes == bytes { return }
        cancelRun()
        transcript = Transcript(bytes: bytes)
        state = .working
        if #available(iOS 26.0, *) {
            run += 1
            let run = run, key = episode.key
            running = (file.url, bytes)
            task = Task { await make(run: run, key: key, file: file.url) }
        }
    }

    private func stop() {
        cancelRun()
        if unsaved, let key, let t = transcript, t.done { keep(t, key: key) }
        unsaved = false
        key = nil
        transcript = nil
        state = .idle
    }

    /// Ends the run in progress: whatever it still delivers is ignored, since each run checks its number.
    private func cancelRun() {
        run += 1
        task?.cancel()
        task = nil
        running = nil
    }

    /// Whether `run` is still the one wanted: an episode switch, a removed download or a new file starts another.
    private func current(_ run: Int) -> Bool { self.run == run && !Task.isCancelled }

    @available(iOS 26.0, *)
    private func make(run: Int, key: String, file: URL) async {
        defer {
            if self.run == run {
                task = nil
                running = nil
            }
        }
        do {
            guard let locale = await Self.englishLocale() else {
                if current(run) { state = .idle }
                return
            }
            guard current(run) else { return }
            let transcriber = SpeechTranscriber(locale: locale, transcriptionOptions: [], reportingOptions: [],
                                                attributeOptions: [.audioTimeRange])
            if let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
                guard current(run) else { return }
                state = .preparingModel
                try await request.downloadAndInstall()
                guard current(run) else { return }
                state = .working
            }
            let audio = try AVAudioFile(forReading: file)
            let analyzer = SpeechAnalyzer(modules: [transcriber])
            // Results arrive in order as the file is read: shown as they come, kept when the whole file is done.
            let reader = Task { [weak self] in
                var pending: [Transcript.Word] = []
                for try await result in transcriber.results {
                    guard let self, self.run == run else { return }
                    pending += Self.words(result.text)
                    let next = self.transcript?.sentences.count ?? 0
                    let (sentences, rest) = Transcript.sentences(from: pending, startingAt: next)
                    pending = rest
                    self.transcript?.sentences += sentences
                    let upTo = result.range.end.seconds
                    if upTo.isFinite { self.transcript?.upTo = upTo }
                }
                guard let self, self.run == run, !pending.isEmpty else { return }
                // The id is read first: reading `transcript` inside the append, while it is being changed, stops the
                // app (Swift's exclusive access check).
                let next = self.transcript?.sentences.count ?? 0
                self.transcript?.sentences.append(Transcript.Sentence(id: next, words: pending))
            }
            do {
                try await withTaskCancellationHandler {
                    if let last = try await analyzer.analyzeSequence(from: audio) {
                        try await analyzer.finalizeAndFinish(through: last)
                    } else {
                        await analyzer.cancelAndFinishNow()
                    }
                    try await reader.value
                } onCancel: {
                    reader.cancel()
                }
            } catch {
                // Stopped or failed: the analyzer stops reading the file and the reader ends with it.
                reader.cancel()
                await analyzer.cancelAndFinishNow()
                throw error
            }
            guard current(run), var t = transcript else { return }
            t.done = true
            transcript = t
            keep(t, key: key)
            state = .done
        } catch is CancellationError {
        } catch {
            log.error("transcript failed: \(error.localizedDescription)")
            if current(run) { state = .failed(error.localizedDescription) }
        }
    }

    /// Saves a finished transcript; when that fails (a full phone), it is kept in memory and saved again later
    /// instead of being made again from the file.
    private func keep(_ t: Transcript, key: String) {
        do {
            try Self.save(t, key: key)
            if self.key == key { unsaved = false }
        } catch {
            log.error("transcript not saved: \(error.localizedDescription)")
            if self.key == key { unsaved = true }
        }
    }

    /// The words of a result, each with its time.
    @available(iOS 26.0, *)
    nonisolated private static func words(_ text: AttributedString) -> [Transcript.Word] {
        var out: [Transcript.Word] = []
        for run in text.runs {
            guard let range = run[AttributeScopes.SpeechAttributes.TimeRangeAttribute.self] else { continue }
            let parts = String(text[run.range].characters).split(whereSeparator: \.isWhitespace).map(String.init)
            out += spread(parts, start: range.start.seconds, end: range.end.seconds)
        }
        return out
    }

    /// The words of one timed run: normally one word; when it holds more, they share its time in turn.
    nonisolated static func spread(_ parts: [String], start: Double, end: Double) -> [Transcript.Word] {
        guard !parts.isEmpty, start.isFinite, end.isFinite else { return [] }
        let step = max(0, end - start) / Double(parts.count)
        return parts.enumerated().map { i, part in
            Transcript.Word(text: part, start: start + step * Double(i), end: start + step * Double(i + 1))
        }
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

    nonisolated private static func save(_ t: Transcript, key: String) throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try JSONEncoder().encode(t).write(to: url(key), options: .atomic)
    }

    nonisolated private static func size(_ url: URL) -> Int64? {
        (try? FileManager.default.attributesOfItem(atPath: url.path)[.size] as? NSNumber)?.int64Value
    }
}
