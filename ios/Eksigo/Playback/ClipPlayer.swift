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

    /// Episodes (by address) whose file here isn't the computer's: an ad-inserting podcast serves another file, where
    /// the sentence is somewhere else, so it isn't played at all.
    private(set) var otherFile: Set<String> = []
    /// Addresses checked: true when they serve the computer's file.
    @ObservationIgnored private var checked: [String: Bool] = [:]

    /// The sentence can play here, as far as is known yet.
    func canPlay(_ context: WordContext) -> Bool { context.playable && !otherFile.contains(context.audioUrl ?? "") }

    /// Plays a word's sentence from the same file the computer had: the download when its size matches, else the
    /// stream once its size is checked. A different file isn't played; `otherFile` tells the screen.
    func play(_ context: WordContext, rate: Float = 1) {
        guard canPlay(context), let address = context.audioUrl, let url = URL(string: address) else { return }
        let id = "\(address)|\(context.idx)"
        let (start, end) = (context.sentenceStartMs, context.sentenceEndMs)
        guard let want = context.bytes, want > 0 else {
            // A computer that doesn't send sizes yet: as before.
            return play(center?.download(of: episode(url))?.url ?? url, from: start, to: end, rate: rate, id: id)
        }
        if let d = center?.download(of: episode(url)), d.bytes == want {
            return play(d.url, from: start, to: end, rate: rate, id: id)
        }
        if let same = checked[address] {
            return same ? play(url, from: start, to: end, rate: rate, id: id) : refuse(address)
        }
        // What played before stops now; this one starts once its file is checked, unless something else came first.
        stop()
        let mine = request
        let sizeOf = sizeOf
        pending = Task {
            let size = await sizeOf(url)
            // Unknown (no connection, a server that won't say): try it rather than refuse.
            let same = size.map { $0 == want } ?? true
            if size != nil { checked[address] = same }
            guard !Task.isCancelled, mine == request else { return }
            pending = nil
            same ? play(url, from: start, to: end, rate: rate, id: id) : refuse(address)
        }
    }

    /// Checks, all at once, which of these sentences' episodes serve the computer's file here, so a review knows
    /// before it starts which sentences it can play. No answer counts as can't: the card then doesn't need the sound.
    func prepare(_ contexts: [WordContext]) async {
        var wanted: [String: Int64] = [:]
        for c in contexts where canPlay(c) {
            guard let address = c.audioUrl, let url = URL(string: address), let want = c.bytes, want > 0, checked[address] == nil else { continue }
            if let d = center?.download(of: episode(url)), d.bytes == want { continue }
            wanted[address] = want
        }
        guard !wanted.isEmpty else { return }
        let sizeOf = sizeOf
        let sizes = await withTaskGroup(of: (String, Int64?).self) { group in
            // A few at a time, not every episode at once.
            var addresses = wanted.keys.makeIterator()
            func next() -> Bool {
                guard let address = addresses.next() else { return false }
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
        for (address, size) in sizes {
            if let size { checked[address] = size == wanted[address] }
            if size != wanted[address] { otherFile.insert(address) }
        }
    }

    private func refuse(_ address: String) {
        stop()
        otherFile.insert(address)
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
