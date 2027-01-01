import Foundation
import Network

/// Sync with the account (DESIGN.md section 7, API.md "Sync"): sends what changed on this phone and takes in what the
/// other devices changed. It runs by itself: when the app opens, a few seconds after a review, when playback pauses,
/// and every ten minutes while the app is open. A sync that couldn't reach the server is tried again soon (after 15 s,
/// doubling to 5 minutes), and at once when the phone's connection comes back.
@Observable
final class Syncer {
    enum State: Equatable { case off, syncing, synced, failed(String) }

    private(set) var state: State = .synced
    /// The last sync that worked.
    private(set) var last: Date?
    /// Never synced with this account yet: what's on the phone is being added to it.
    var first: Bool { account.isSignedIn && last == nil }

    @ObservationIgnored private let store: RecordStore
    @ObservationIgnored private let account: Account
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private var running: Task<Void, Never>?
    @ObservationIgnored private var nudge: Task<Void, Never>?
    @ObservationIgnored private var again = false
    /// The wait before trying again after a failed sync; 0 after one that worked.
    @ObservationIgnored private var retryDelay: Double = 0
    @ObservationIgnored private let network = NWPathMonitor()

    /// Changes per request; the server takes at most 500.
    static let chunk = 400

    init(store: RecordStore, account: Account, defaults: UserDefaults = .standard) {
        self.store = store
        self.account = account
        self.defaults = defaults
        last = (defaults.object(forKey: "sync.last") as? Double).map(Date.init(timeIntervalSince1970:))
        store.onChange = { [weak self] in self?.soon() }
        account.onSignIn = { [weak self] in self?.now() }
        // Back online after a failed sync: send what's waiting now, not at the next retry.
        network.pathUpdateHandler = { [weak self] path in
            guard path.status == .satisfied else { return }
            Task { @MainActor in
                guard let self, case .failed = self.state else { return }
                self.now()
            }
        }
        network.start(queue: .main)
    }

    /// After a failed sync: try again in 15 s, then 30 s, 1, 2, 4 and at most 5 minutes.
    private func retryLater() {
        retryDelay = min(max(retryDelay * 2, 15), 300)
        soon(after: retryDelay)
    }

    var shown: State { account.isSignedIn ? state : .off }

    /// Sync after a few quiet seconds, so a burst of changes goes in one request.
    func soon(after seconds: Double = 4) {
        nudge?.cancel()
        nudge = Task {
            try? await Task.sleep(for: .seconds(seconds))
            guard !Task.isCancelled else { return }
            now()
        }
    }

    /// Sync now (or once more after the one under way).
    func now() {
        store.flush()
        guard account.isSignedIn else { return }
        if running != nil {
            again = true
            return
        }
        running = Task {
            repeat {
                again = false
                await runOnce()
            } while again
            running = nil
        }
    }

    /// Every ten minutes while the app is open.
    func every(minutes: Double = 10) async {
        while !Task.isCancelled {
            try? await Task.sleep(for: .seconds(minutes * 60))
            guard !Task.isCancelled else { return }
            now()
        }
    }

    static let cursorKey = "sync.cursor"

    /// The kinds the server takes (backend/app/sync.py `KINDS`).
    static let kinds: Set<String> = ["word", "review", "missed", "practice", "day", "listen"]
    /// The most a record may take on the server is 16 KB; kept a little under.
    static let maxRecord = RecordStore.maxRecord

    /// A record as it can be sent: a word too large loses its oldest sentences in what is sent (as the computer does;
    /// they stay on this phone). Nil when it can't be made small enough.
    static func fitted(_ kind: String, _ json: [String: Any]) -> [String: Any]? {
        func size(_ j: [String: Any]) -> Int { (try? JSONSerialization.data(withJSONObject: j))?.count ?? .max }
        var j = json
        if kind == "word", var contexts = j["contexts"] as? [[String: Any]] {
            while size(j) > maxRecord && contexts.count > 1 {
                contexts.removeFirst()
                j["contexts"] = contexts
            }
        }
        return size(j) > maxRecord ? nil : j
    }

    /// This phone couldn't write what came to disk (full storage): the sync stops there and tries again later.
    struct SaveFailed: Error {}

    /// One answer of the server: what it took is no longer dirty, what came is kept here, and only then does the
    /// cursor move on. When it couldn't be kept, the cursor stays and the same changes come again next time.
    static func take(_ answer: API.SyncAnswer, for part: [SyncChange], into store: RecordStore, defaults: UserDefaults, joining: Bool = false) throws {
        do {
            let came = Set(answer.changes.map { SyncRecord.id($0.kind, $0.key) })
            try store.sent(part.filter { !came.contains(SyncRecord.id($0.kind, $0.key)) })
            try store.apply(answer.changes, joining: joining)
        } catch {
            throw SaveFailed()
        }
        defaults.set(NSNumber(value: answer.cursor), forKey: cursorKey)
    }

    private func runOnce() async {
        guard let token = account.token, let user = account.user else { return }
        state = .syncing
        do {
            let before = defaults.object(forKey: "sync.account") as? Int
            if before == nil {
                // The first account on this phone: what is here (words from Real Talk) is added to it. What the account
                // has comes first, so a word it knows already keeps its progress. From the start each time, until all
                // of it is here.
                if let other = defaults.object(forKey: "sync.joining") as? Int, other != user.id {
                    // Broken off with another account, whose words may be here already.
                    do { try store.startOver() } catch { throw SaveFailed() }
                }
                defaults.set(user.id, forKey: "sync.joining")
                var since: Int64 = 0
                while true {
                    let answer = try await API.shared.sync(token: token, since: since, changes: [])
                    guard account.token == token else { return }
                    try Self.take(answer, for: [], into: store, defaults: defaults, joining: true)
                    since = answer.cursor
                    if !answer.more { break }
                }
                defaults.set(user.id, forKey: "sync.account")
                defaults.removeObject(forKey: "sync.joining")
            } else if before != user.id {
                // Another account than last time: start over with it.
                do { try store.startOver() } catch { throw SaveFailed() }
                defaults.removeObject(forKey: Self.cursorKey)
                defaults.removeObject(forKey: "sync.last")
                last = nil
                defaults.set(user.id, forKey: "sync.account")
            }
            for _ in 0..<2 {
                var since = (defaults.object(forKey: Self.cursorKey) as? NSNumber)?.int64Value ?? 0
                let outgoing = store.records(dirtyOnly: true).compactMap { r -> SyncChange? in
                    guard Self.kinds.contains(r.kind) else { return nil }
                    if r.removed { return SyncChange(kind: r.kind, key: r.key, changedAt: r.changedAt, deleted: true) }
                    // One record the server refuses (too large) would make it refuse every sync: it waits here instead.
                    guard let json = Self.fitted(r.kind, r.json) else { return nil }
                    return SyncChange(kind: r.kind, key: r.key, changedAt: r.changedAt, data: AnyJSON(json))
                }
                var reset = false
                var start = 0
                while true {
                    let part = Array(outgoing[min(start, outgoing.count)..<min(start + Self.chunk, outgoing.count)])
                    let answer = try await API.shared.sync(token: token, since: since, changes: part)
                    // Signed out, or into another account, while it was on its way: the answer is the old session's.
                    guard account.token == token else { return }
                    start += Self.chunk
                    reset = reset || answer.reset == true
                    // What the server took is no longer dirty; what it refused comes back newer and is applied.
                    try Self.take(answer, for: part, into: store, defaults: defaults)
                    since = answer.cursor
                    if start >= outgoing.count && !answer.more { break }
                }
                guard reset else { break }
                // The server lost its copy: send everything again.
                do { try store.markAllDirty() } catch { throw SaveFailed() }
                defaults.removeObject(forKey: Self.cursorKey)
            }
            last = .now
            defaults.set(Date.now.timeIntervalSince1970, forKey: "sync.last")
            state = .synced
            retryDelay = 0
        } catch {
            // The session changed meanwhile: what went wrong was the old one's.
            guard account.token == token else { return }
            switch error {
            case let e as APIError where e.signedOut:
                account.forget(token: token)
                state = .off
            case let e as APIError:
                state = .failed(e.localizedDescription)
                // The server had a problem; a full account won't get room by itself.
                if e.status >= 500 { retryLater() }
            case is SaveFailed:
                state = .failed(L("Couldn't save the changes on this iPhone. Sync tries again soon."))
                retryLater()
            default:
                state = .failed(L("Couldn't reach Eksigo. Your changes are kept here and sync when the connection is back."))
                retryLater()
            }
        }
    }
}

extension Date {
    /// "2 minutes ago", "yesterday, 21:40".
    var agoText: String {
        let s = Date.now.timeIntervalSince(self)
        if s < 60 { return L("just now") }
        if s < 3600 { let m = Int(s / 60); return L(m, "%lld minute ago", "%lld minutes ago") }
        if Calendar.current.isDateInToday(self) { return L("today, %@", formatted(Date.FormatStyle(date: .omitted, time: .shortened, locale: AppLanguage.locale))) }
        if Calendar.current.isDateInYesterday(self) { return L("yesterday, %@", formatted(Date.FormatStyle(date: .omitted, time: .shortened, locale: AppLanguage.locale))) }
        return formatted(Date.FormatStyle(locale: AppLanguage.locale).day().month(.abbreviated))
    }
}
