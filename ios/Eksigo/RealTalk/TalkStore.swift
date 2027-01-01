import Foundation

/// The learner's conversations, on this phone only, and the work on them, without being asked: written down and reviewed
/// by ChatGPT while they are still being recorded, so that after Done little is left to wait for. What is done is kept as
/// it comes, so after a limit, a lost connection or a closed app it carries on where it stopped.
@Observable
final class TalkStore {
    /// Newest first.
    private(set) var talks: [Talk] = []
    /// This iPhone can write speech down (iOS 26, and a model Apple has). Nil until known.
    private(set) var supported: Bool?
    /// The conversation being written down.
    private(set) var writing: String?
    /// What ChatGPT is being asked now: the sentences, by conversation; none of them when it is asked about the whole.
    private var asking: [String: [[Int]]] = [:]
    /// The same requests, to stop them when the conversation is deleted.
    @ObservationIgnored private var requests: [String: [Task<Void, Never>]] = [:]

    let recorder = TalkRecorder()
    let chatGPT: ChatGPT

    /// Seconds of English spoken, for the streak.
    @ObservationIgnored var onSpoken: ((Double) -> Void)?
    /// Audio in the app stops before the microphone turns on.
    @ObservationIgnored var beforeRecording: (() -> Void)?

    typealias Ask = (_ feature: String, _ question: String, _ lang: AppLanguage) async throws -> String
    typealias Write = (_ file: URL, _ from: Double, _ ended: @escaping @MainActor () -> Bool,
                       _ heard: @escaping @MainActor ([Transcript.Word], Double) -> Void) async throws -> Void
    @ObservationIgnored private let ask: Ask
    @ObservationIgnored private let write: Write
    @ObservationIgnored private let dir: URL
    @ObservationIgnored private var writer: Task<Void, Never>?
    @ObservationIgnored private var awake: Awake?
    /// A conversation still going on whose writing down or review failed is tried again after this, without a word.
    @ObservationIgnored private var restUntil: [String: Date] = [:]
    /// Requests at the same time.
    private static let atOnce = 3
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
        self.write = write ?? { try await TalkWriter.follow($0, from: $1, ended: $2, heard: $3) }
        load()
        recorder.onEnd = { [weak self] in self?.stop() }
        Task {
            let can = await TalkWriter.supported()
            if !sampling { supported = can }
        }
    }

    func talk(_ id: String) -> Talk? { talks.first { $0.id == id } }

    /// Something is being done with it right now.
    func busy(_ id: String) -> Bool { writing == id || asking[id] != nil }
    var idle: Bool { writing == nil && asking.isEmpty }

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
        go()
    }

    /// Done: what is left of it is written down and reviewed. Under two seconds was a slip.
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
        if writing == id { writer?.cancel() }
        requests.removeValue(forKey: id)?.forEach { $0.cancel() }
        try? FileManager.default.removeItem(at: audio(id))
        try? FileManager.default.removeItem(at: text(id))
    }

    // MARK: The work

    /// Carries on with whatever is waiting. Called when the app opens, when recording starts and ends, after connecting
    /// and on Try again.
    func go(again: Bool = false) {
        guard !sampling else { return }
        if again {
            for t in talks where t.problem != nil { change(t.id) { ($0.problem, $0.badAnswers) = (nil, 0) } }
        }
        writeDown()
        review()
        // Half a minute more when the app is left, which mostly is enough.
        // While it records, iOS keeps the app awake by itself.
        if idle || recorder.id != nil {
            awake?.end()
            awake = nil
        } else if awake == nil {
            awake = Awake("Real Talk")
        }
    }

    /// Back in the app: what was held up by a limit or the connection is tried again.
    func opened() {
        guard !sampling else { return }
        chatGPT.loadTokens()
        recorder.carryOn()
        restUntil = [:]
        for t in talks where t.problem != nil && t.badAnswers < 3 { change(t.id) { $0.problem = nil } }
        go()
    }

    private func resting(_ t: Talk) -> Bool { t.live && restUntil[t.id].map { $0 > .now } ?? false }

    /// What went wrong is only said once the conversation is over; until then it is tried again.
    private func fail(_ id: String, _ problem: String, rest: Double) {
        if talk(id)?.live == true { restUntil[id] = .now + rest } else { change(id) { $0.problem = problem } }
    }

    // MARK: Written down

    /// One at a time; one that is over first, which takes a moment.
    private func writeDown() {
        guard writer == nil, let t = talks.first(where: { $0.state == .writing && $0.problem == nil }) ?? talks.first(where: { $0.state == .recording && !resting($0) })
        else { return }
        let id = t.id
        writing = id
        writer = Task {
            do {
                try await write(audio(id), t.heardTo ?? 0, { self.talk(id)?.state != .recording }) { self.heard(id, $0, upTo: $1) }
                // It can only be over when the recording is.
                guard talk(id)?.state != .recording else { throw CancellationError() }
                finish(id)
            } catch {
                switch talk(id)?.state {
                case .recording:
                    restUntil[id] = .now + 30
                    Task {
                        try? await Task.sleep(for: .seconds(31))
                        go()
                    }
                case .writing: change(id) { $0.problem = "The recording couldn't be turned into text. Try again." }
                default: break
                }
            }
            (writer, writing) = (nil, nil)
            go()
        }
    }

    private func heard(_ id: String, _ words: [Transcript.Word], upTo: Double) {
        change(id) {
            let (lines, rest) = TalkReview.article(($0.rest ?? []) + words, from: $0.lines.count, over: false, heardTo: upTo)
            $0.lines += lines
            ($0.rest, $0.heardTo) = (rest, upTo)
            $0.spoken += TalkReview.spoken(words)
        }
        go()
    }

    private func finish(_ id: String) {
        change(id) {
            $0.lines += TalkReview.article($0.rest ?? [], from: $0.lines.count).lines
            $0.rest = nil
            $0.state = TalkReview.enough($0.lines) ? .asking : .short
            if $0.seconds == 0 { $0.seconds = $0.heardTo ?? 0 }
        }
        guard let kept = talk(id) else { return }
        // The sound goes only once its text is safely on the phone.
        guard save(kept) else {
            change(id) { ($0.state, $0.problem) = (.writing, "The conversation couldn't be saved. Check the space on this phone.") }
            return
        }
        try? FileManager.default.removeItem(at: audio(id))
        if kept.spoken > 0 { onSpoken?(kept.spoken) }
    }

    // MARK: Reviewed

    /// Asks ChatGPT the next things there are to ask, a few at the same time.
    private func review() {
        while chatGPT.connected, asking.values.reduce(0, { $0 + $1.count }) < Self.atOnce, let (t, asked) = nextToAsk() {
            asking[t.id, default: []].append(asked)
            requests[t.id, default: []].append(Task {
                if asked.isEmpty { await askAboutTheWhole(t) } else { await ask(asked, of: t) }
                if let i = asking[t.id]?.firstIndex(of: asked) { asking[t.id]?.remove(at: i) }
                if asking[t.id]?.isEmpty == true { (asking[t.id], requests[t.id]) = (nil, nil) }
                go()
            })
        }
    }

    /// The next sentences of a conversation, or none of them: the whole, once all are done and it is over.
    private func nextToAsk() -> (Talk, [Int])? {
        // After three bad answers, one still going on waits until it is over.
        for t in talks where (t.live && t.badAnswers < 3 || t.state == .asking) && t.problem == nil && !resting(t) {
            let now = asking[t.id]
            let asked = TalkReview.next(t.lines, skipping: t.givenUp.union((now ?? []).joined()))
            if asked.isEmpty ? t.state == .asking && now == nil : !t.live || TalkReview.due(asked, in: t) { return (t, asked) }
        }
        return nil
    }

    private func language(_ t: Talk) -> AppLanguage {
        let lang = AppLanguage(rawValue: t.lang) ?? .current
        if t.lang.isEmpty { change(t.id) { $0.lang = lang.rawValue } }
        return lang
    }

    private func ask(_ asked: [Int], of t: Talk) async {
        let lang = language(t)
        await minding(t.id) {
            let answer = try await patiently(t.id) { try await self.ask("real-talk-lines", TalkReview.question(t.lines, asked), lang) }
            // More may have been said and reviewed meanwhile.
            guard let now = talk(t.id) else { return }
            // None of them in the answer, and all asked about before: that's all there will be.
            let again = now.missed.isSuperset(of: asked)
            guard let lines = try again ? try? TalkReview.takeIn(now.lines, asked, answer) : TalkReview.takeIn(now.lines, asked, answer) else {
                change(t.id) { $0.givenUp.formUnion(asked) }
                return
            }
            change(t.id) {
                let without = asked.filter { !lines[$0].reviewed }
                $0.givenUp.formUnion($0.missed.intersection(without))
                $0.missed.formUnion(without)
                ($0.lines, $0.badAnswers) = (lines, 0)
            }
        }
    }

    private func askAboutTheWhole(_ t: Talk) async {
        let lang = language(t)
        await minding(t.id) {
            let last = talks.first { $0.id != t.id && $0.startedAt < t.startedAt && $0.feedback != nil }
            let answer = try await patiently(t.id) { try await self.ask("real-talk-summary", TalkReview.wholeQuestion(t.lines, last: last), lang) }
            let feedback = try TalkReview.whole(answer, t.lines)
            change(t.id) { ($0.feedback, $0.lines, $0.state, $0.badAnswers) = (feedback, TalkReview.ranked($0.lines, answer), .done, 0) }
        }
    }

    private func minding(_ id: String, _ work: () async throws -> Void) async {
        do {
            try await work()
        } catch is TalkReview.Unreadable {
            change(id) { $0.badAnswers += 1 }
            if let t = talk(id), t.badAnswers >= 3 { fail(id, "ChatGPT's answer couldn't be read. Try again.", rest: 300) }
        } catch let p as ChatGPT.Problem {
            if p == ChatGPT.broke { change(id) { $0.badAnswers += 1 } }
            fail(id, p.message, rest: 300)
        } catch {
            fail(id, "The connection to ChatGPT broke. Try again.", rest: 60)
        }
    }

    /// A few more tries when the connection or ChatGPT stumbles; not for a limit. An answer that broke off may have
    /// counted towards the learner's plan, so it is asked for only once more.
    private func patiently(_ id: String, _ ask: () async throws -> String) async throws -> String {
        var (tries, broke) = (0, false)
        while true {
            // Discarded or deleted meanwhile: its text isn't sent any more.
            guard talk(id) != nil else { throw CancellationError() }
            do { return try await ask() } catch let p as ChatGPT.Problem {
                guard case .failed = p, tries < waits.count, !(broke && p == ChatGPT.broke) else { throw p }
                broke = broke || p == ChatGPT.broke
                try? await Task.sleep(for: .seconds(waits[tries]))
                tries += 1
            }
        }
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
                if $0.state == .recording {
                    $0.state = .writing
                    let bytes = (try? audio(t.id).resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
                    $0.seconds = Double(bytes) / (2 * GrowingSound.rate)
                }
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
