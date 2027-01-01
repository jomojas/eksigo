import Foundation

/// The learner's conversations, on this phone only, and the work on them: written down, then reviewed by ChatGPT, one
/// after another, without being asked. What is done is kept as it comes, so after a limit, a lost connection or a
/// closed app it carries on where it stopped.
@Observable
final class TalkStore {
    /// Newest first.
    private(set) var talks: [Talk] = []
    /// This iPhone can write speech down (iOS 26, and a model Apple has). Nil until known.
    private(set) var supported: Bool?
    /// How much of the conversation being written down is done, 0 to 1.
    private(set) var written: Double = 0
    /// The conversation being worked on.
    private(set) var working: String?

    let recorder = TalkRecorder()
    let chatGPT: ChatGPT

    /// Seconds of English spoken, for the streak.
    @ObservationIgnored var onSpoken: ((Double) -> Void)?
    /// Audio in the app stops before the microphone turns on.
    @ObservationIgnored var beforeRecording: (() -> Void)?

    typealias Ask = (_ feature: String, _ question: String, _ lang: AppLanguage) async throws -> String
    typealias Write = (_ file: URL, _ progress: @escaping @Sendable (Double) -> Void) async throws -> [Transcript.Word]
    @ObservationIgnored private let ask: Ask
    @ObservationIgnored private let write: Write
    @ObservationIgnored private let dir: URL
    @ObservationIgnored private var work: Task<Void, Never>?
    /// Between tries after a lost connection, in seconds.
    @ObservationIgnored private let waits: [Double]

    init(chatGPT: ChatGPT, dir: URL = .applicationSupportDirectory.appending(path: "realtalk", directoryHint: .isDirectory),
         waits: [Double] = [2, 8, 20], ask: Ask? = nil, write: Write? = nil) {
        self.chatGPT = chatGPT
        self.dir = dir
        self.waits = waits
        self.ask = ask ?? { feature, question, lang in
            try await chatGPT.ask(Prompts.instructions(feature, lang: lang), question)
        }
        self.write = write ?? { try await TalkWriter.words(in: $0, progress: $1) }
        load()
        recorder.onEnd = { [weak self] in self?.stop() }
        Task {
            let can = await TalkWriter.supported()
            if !sampling { supported = can }
        }
    }

    func talk(_ id: String) -> Talk? { talks.first { $0.id == id } }

    /// The one being recorded.
    var current: Talk? { recorder.id.flatMap(talk) }

    // MARK: Recording

    func record() async throws {
        guard recorder.id == nil else { return }
        let talk = Talk(id: UUID().uuidString, startedAt: .now)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        beforeRecording?()
        try await recorder.start(talk.id, into: audio(talk.id))
        // It is a big file, and gone as soon as it is text.
        var url = audio(talk.id), values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? url.setResourceValues(values)
        talks.insert(talk, at: 0)
        save(talk)
    }

    /// Done: it is written down and reviewed from here on. Under two seconds was a slip.
    @discardableResult
    func stop() -> String? {
        guard let id = recorder.id else { return nil }
        let seconds = recorder.stop()
        guard seconds >= 2 else {
            delete(id)
            return nil
        }
        change(id) { ($0.seconds, $0.state) = (seconds, .writing) }
        go()
        return id
    }

    /// Throws away what is being recorded.
    func discard() {
        guard let id = recorder.id else { return }
        recorder.stop()
        delete(id)
    }

    func delete(_ id: String) {
        talks.removeAll { $0.id == id }
        try? FileManager.default.removeItem(at: audio(id))
        try? FileManager.default.removeItem(at: text(id))
    }

    // MARK: The work

    /// Carries on with whatever is waiting. Called when the app opens, after Done, after connecting and on Try again.
    func go(again: Bool = false) {
        guard !sampling else { return }
        if again {
            for t in talks where t.problem != nil { change(t.id) { ($0.problem, $0.badAnswers) = (nil, 0) } }
        }
        guard work == nil else { return }
        work = Task {
            // Half a minute more when the app is left, which mostly is enough.
            let awake = Awake("Real Talk")
            while let t = next() {
                working = t.id
                if t.state == .writing { await writeDown(t) } else { await review(t) }
            }
            working = nil
            work = nil
            awake.end()
        }
    }

    /// Back in the app: what was held up by a limit or the connection is tried again.
    func opened() {
        guard !sampling else { return }
        chatGPT.loadTokens()
        recorder.carryOn()
        for t in talks where t.problem != nil && t.badAnswers < 3 { change(t.id) { $0.problem = nil } }
        go()
    }

    private func next() -> Talk? {
        talks.first { $0.state == .writing && $0.problem == nil } ?? (chatGPT.connected ? talks.first { $0.state == .asking && $0.problem == nil } : nil)
    }

    private func writeDown(_ t: Talk) async {
        written = 0
        do {
            let words = try await write(audio(t.id)) { done in
                Task { @MainActor in
                    if self.working == t.id { self.written = done }
                }
            }
            let lines = TalkReview.article(words)
            change(t.id) {
                $0.lines = lines
                $0.spoken = TalkReview.spoken(words)
                $0.state = words.count < TalkReview.fewestWords ? .short : .asking
                if $0.seconds == 0 { $0.seconds = words.last?.end ?? 0 }
            }
            guard let kept = talk(t.id) else { return }
            // The sound goes only once its text is safely on the phone.
            guard save(kept) else {
                change(t.id) { ($0.state, $0.lines, $0.problem) = (.writing, [], "The conversation couldn't be saved. Check the space on this phone.") }
                return
            }
            try? FileManager.default.removeItem(at: audio(t.id))
            if kept.spoken > 0 { onSpoken?(kept.spoken) }
        } catch {
            change(t.id) { $0.problem = "The recording couldn't be turned into text. Try again." }
        }
    }

    /// One step: the next sentences, or the look at the whole once all are done.
    private func review(_ t: Talk) async {
        let lang = AppLanguage(rawValue: t.lang) ?? .current
        if t.lang.isEmpty { change(t.id) { $0.lang = lang.rawValue } }
        do {
            let asked = TalkReview.next(t.lines, skipping: t.givenUp)
            if asked.isEmpty {
                let last = talks.first { $0.id != t.id && $0.startedAt < t.startedAt && $0.feedback != nil }
                let answer = try await patiently { try await self.ask("real-talk-summary", TalkReview.wholeQuestion(t.lines, last: last), lang) }
                let feedback = try TalkReview.whole(answer, t.lines)
                change(t.id) { ($0.feedback, $0.state, $0.badAnswers) = (feedback, .done, 0) }
            } else {
                let answer = try await patiently { try await self.ask("real-talk-lines", TalkReview.question(t.lines, asked), lang) }
                // None of them in the answer, and all asked about before: that's all there will be.
                let again = t.missed.isSuperset(of: asked)
                guard let lines = try again ? try? TalkReview.takeIn(t.lines, asked, answer) : TalkReview.takeIn(t.lines, asked, answer) else {
                    change(t.id) { $0.givenUp.formUnion(asked) }
                    return
                }
                change(t.id) {
                    let without = asked.filter { !lines[$0].reviewed }
                    $0.givenUp.formUnion(t.missed.intersection(without))
                    $0.missed.formUnion(without)
                    ($0.lines, $0.badAnswers) = (lines, 0)
                }
            }
        } catch is TalkReview.Unreadable {
            change(t.id) {
                $0.badAnswers += 1
                if $0.badAnswers >= 3 { $0.problem = "ChatGPT's answer couldn't be read. Try again." }
            }
        } catch let p as ChatGPT.Problem {
            change(t.id) { $0.problem = p.message }
        } catch {
            change(t.id) { $0.problem = "The connection to ChatGPT broke. Try again." }
        }
    }

    /// A few more tries when the connection or ChatGPT stumbles; not for a limit.
    private func patiently(_ ask: () async throws -> String) async throws -> String {
        for wait in waits {
            do { return try await ask() } catch ChatGPT.Problem.failed {
                try? await Task.sleep(for: .seconds(wait))
            }
        }
        return try await ask()
    }

    // MARK: On disk

    private func audio(_ id: String) -> URL { dir.appending(path: id + ".caf") }
    private func text(_ id: String) -> URL { dir.appending(path: id + ".json") }

    /// Nothing for one deleted meanwhile.
    private func change(_ id: String, _ change: (inout Talk) -> Void) {
        guard let i = talks.firstIndex(where: { $0.id == id }) else { return }
        var t = talks[i]
        change(&t)
        guard t != talks[i] else { return }
        talks[i] = t
        save(t)
    }

    @discardableResult
    private func save(_ t: Talk) -> Bool {
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            try JSONEncoder().encode(t).write(to: text(t.id), options: .atomic)
            return true
        } catch {
            return false
        }
    }

    private func load() {
        let files = (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? []
        // A recording whose own file couldn't be written (a full phone): it isn't lost.
        for f in files where f.pathExtension == "caf" && !files.contains(where: { $0.lastPathComponent == f.deletingPathExtension().lastPathComponent + ".json" }) {
            let id = f.deletingPathExtension().lastPathComponent
            save(Talk(id: id, startedAt: (try? f.resourceValues(forKeys: [.creationDateKey]).creationDate) ?? .now))
        }
        let all = (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? []
        talks = all.filter { $0.pathExtension == "json" }
            .compactMap { try? JSONDecoder().decode(Talk.self, from: Data(contentsOf: $0)) }
            .sorted { $0.startedAt > $1.startedAt }
        for t in talks {
            change(t.id) {
                // The app was closed while it listened: what was recorded until then counts.
                if $0.state == .recording { $0.state = .writing }
                ($0.problem, $0.badAnswers) = (nil, 0)
            }
            let hasAudio = FileManager.default.fileExists(atPath: audio(t.id).path)
            if talk(t.id)?.state == .writing, !hasAudio { delete(t.id) }
            // Written down, but the app was closed before the sound was deleted.
            if t.state != .writing, t.state != .recording, hasAudio { try? FileManager.default.removeItem(at: audio(t.id)) }
        }
    }

    /// Made-up conversations are shown: nothing is asked.
    @ObservationIgnored private var sampling = false

    #if DEBUG
    func fill(_ sample: [Talk]) {
        sampling = true
        talks = sample
        supported = true
    }
    #endif
}
