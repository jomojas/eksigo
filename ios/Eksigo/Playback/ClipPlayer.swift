import AVFoundation

/// Plays one stretch of an episode: a word's sentence in review and on the word's page, only from the computer's own
/// file. The episode in the mini player pauses first. The word itself is said by the phone's voice.
@Observable
final class ClipPlayer {
    private(set) var playing: String?
    @ObservationIgnored private let player = AVPlayer()
    @ObservationIgnored private var boundary: Any?
    @ObservationIgnored private let voice = AVSpeechSynthesizer()
    @ObservationIgnored weak var center: PlaybackCenter?
    /// A sentence waiting for its file's size to be checked before it plays; `stop` or a newer request drops it.
    @ObservationIgnored private var pending: Task<Void, Never>?
    /// Goes up with every request and every stop: a check that comes back after either doesn't play.
    @ObservationIgnored private var request = 0
    /// The size of the file an address serves (replaced in tests).
    @ObservationIgnored var sizeOf: @Sendable (URL) async -> Int64? = { await ClipPlayer.size(of: $0) }

    /// Plays `[start, end]` of the audio; `id` tells the screen which one is playing.
    func play(_ url: URL, from startMs: Int, to endMs: Int, rate: Float = 1, id: String) {
        stop()
        center?.pauseAll()
        AudioSession.activate()
        player.replaceCurrentItem(with: AVPlayerItem(url: url))
        player.seek(to: CMTime(value: CMTimeValue(startMs), timescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero)
        boundary = player.addBoundaryTimeObserver(forTimes: [NSValue(time: CMTime(value: CMTimeValue(endMs), timescale: 1000))], queue: .main) { [weak self] in
            MainActor.assumeIsolated { self?.stop() }
        }
        player.playImmediately(atRate: rate)
        playing = id
    }

    /// An episode's file as the computer had it. Two words from one address can come from two different files, each
    /// with other ads in it.
    private struct File: Hashable {
        let address: String
        let bytes: Int64

        init?(_ context: WordContext) {
            guard let address = context.audioUrl, let bytes = context.bytes, bytes > 0 else { return nil }
            (self.address, self.bytes) = (address, bytes)
        }
    }

    /// The size of the file each address serves, once checked. An ad-inserting podcast serves another file than the
    /// computer's, where the sentence is somewhere else, so it isn't played at all.
    private var sizes: [String: Int64] = [:]
    /// Files the last check got no answer about: not played until a later check does.
    private var unsure: Set<File> = []

    /// The sentence can play here, as far as is known yet.
    func canPlay(_ context: WordContext) -> Bool {
        guard context.playable else { return false }
        guard let file = File(context) else { return true }
        let refused = sizes[file.address].map { $0 != file.bytes } ?? unsure.contains(file)
        return !refused || downloaded(file) != nil
    }

    /// The phone's download of it, when that is the same file.
    private func downloaded(_ file: File) -> URL? {
        guard let url = URL(string: file.address), let d = center?.download(of: episode(url)), d.bytes == file.bytes else { return nil }
        return d.url
    }

    /// Plays a word's sentence from the same file the computer had: the download when its size matches, else the
    /// stream once its size is checked. A different file isn't played; `canPlay` tells the screen.
    func play(_ context: WordContext, rate: Float = 1) {
        guard canPlay(context), let address = context.audioUrl, let url = URL(string: address) else { return }
        let id = "\(address)|\(context.idx)"
        let (start, end) = (context.sentenceStartMs, context.sentenceEndMs)
        guard let file = File(context) else {
            // A computer that doesn't send sizes yet: as before.
            return play(center?.download(of: episode(url))?.url ?? url, from: start, to: end, rate: rate, id: id)
        }
        if let download = downloaded(file) {
            return play(download, from: start, to: end, rate: rate, id: id)
        }
        if let size = sizes[address] {
            return size == file.bytes ? play(url, from: start, to: end, rate: rate, id: id) : stop()
        }
        // What played before stops now; this one starts once its file is checked, unless something else came first.
        stop()
        let mine = request
        let sizeOf = sizeOf
        pending = Task {
            let size = await sizeOf(url)
            // Unknown (no connection, a server that won't say): try it rather than refuse.
            let same = size.map { $0 == file.bytes } ?? true
            if let size { sizes[address] = size }
            guard !Task.isCancelled, mine == request else { return }
            pending = nil
            same ? play(url, from: start, to: end, rate: rate, id: id) : stop()
        }
    }

    /// Checks, all at once, which of these sentences' episodes serve the computer's file here, so a review knows
    /// before it starts which sentences it can play. No answer counts as can't: the card then doesn't need the sound.
    func prepare(_ contexts: [WordContext]) async {
        var wanted: Set<File> = []
        for c in contexts where c.playable {
            guard let file = File(c), URL(string: file.address) != nil, downloaded(file) == nil else { continue }
            wanted.insert(file)
        }
        let unknown = Set(wanted.map(\.address)).subtracting(sizes.keys)
        let sizeOf = sizeOf
        let found = await withTaskGroup(of: (String, Int64?).self) { group in
            // A few at a time, not every episode at once.
            var addresses = unknown.makeIterator()
            func next() -> Bool {
                guard !Task.isCancelled, let address = addresses.next() else { return false }
                group.addTask { (address, await sizeOf(URL(string: address)!)) }
                return true
            }
            for _ in 0..<Self.checksAtOnce {
                if !next() { break }
            }
            var out: [String: Int64?] = [:]
            for await (address, size) in group {
                out[address] = size
                _ = next()
            }
            return out
        }
        for case let (address, size?) in found { sizes[address] = size }
        // The learner left the page: an answer that didn't come then says nothing about the file.
        if Task.isCancelled { return }
        for file in wanted {
            if sizes[file.address] == nil { unsure.insert(file) } else { unsure.remove(file) }
        }
    }

    private func episode(_ url: URL) -> PodcastEpisode { PodcastEpisode(audioUrl: url, title: "", summary: "", showTitle: "") }

    static let checksAtOnce = 4

    /// The size of the file an address serves now, from its first byte's answer. Only the answer's headers are read:
    /// a server that ignores the range and sends the whole file is cut off there.
    nonisolated static func size(of url: URL) async -> Int64? {
        var request = URLRequest(url: url, timeoutInterval: 8)
        request.setValue("bytes=0-0", forHTTPHeaderField: "Range")
        guard let (body, response) = try? await URLSession.shared.bytes(for: request) else { return nil }
        body.task.cancel()
        guard let http = response as? HTTPURLResponse else { return nil }
        if http.statusCode == 206, let range = http.value(forHTTPHeaderField: "Content-Range"),
           let total = range.split(separator: "/").last.flatMap({ Int64($0) }) {
            return total
        }
        return http.statusCode == 200 && http.expectedContentLength > 0 ? http.expectedContentLength : nil
    }

    func say(_ text: String) {
        stop()
        center?.pauseAll()
        let u = AVSpeechUtterance(string: text)
        u.voice = AVSpeechSynthesisVoice(language: "en-US")
        u.rate = AVSpeechUtteranceDefaultSpeechRate * 0.9
        voice.speak(u)
    }

    func stop() {
        pending?.cancel()
        pending = nil
        request &+= 1
        player.pause()
        if let boundary { player.removeTimeObserver(boundary) }
        boundary = nil
        playing = nil
        if voice.isSpeaking { voice.stopSpeaking(at: .immediate) }
    }
}
