import SwiftData
import SwiftUI

@main
struct EksigoApp: App {
    private let container: ModelContainer
    @State private var settings: AppSettings
    @State private var store: RecordStore
    @State private var account: Account
    @State private var syncer: Syncer
    @State private var center: PlaybackCenter
    @State private var clips = ClipPlayer()
    @State private var transcripts = Transcripts()
    @State private var ui = AppUI()
    @State private var talks: TalkStore
    @Environment(\.scenePhase) private var phase

    init() {
        AppLanguage.load()
        // Covers are asked for on every screen: keep them on disk instead of the small default cache.
        URLCache.shared = URLCache(memoryCapacity: 32 << 20, diskCapacity: 300 << 20)
        let container = try! ModelContainer(for: Schema(Store.schema))
        self.container = container
        let settings = AppSettings()
        let store = RecordStore(context: container.mainContext)
        let account = Account()
        let syncer = Syncer(store: store, account: account)
        let center = PlaybackCenter(settings: settings, store: store, context: container.mainContext)
        center.onPause = { [weak syncer] in syncer?.soon(after: 4) }
        let talks = TalkStore(chatGPT: ChatGPT())
        talks.onSpoken = { [weak store] seconds in
            var left = seconds
            while left > 0 {
                store?.addSeconds(min(left, 500), kind: "speaking")
                left -= 500
            }
            store?.flush()
        }
        _talks = State(initialValue: talks)
        _settings = State(initialValue: settings)
        _store = State(initialValue: store)
        _account = State(initialValue: account)
        _syncer = State(initialValue: syncer)
        _center = State(initialValue: center)
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(settings)
                .environment(store)
                .environment(account)
                .environment(syncer)
                .environment(center)
                .environment(clips)
                .environment(transcripts)
                .environment(ui)
                .environment(talks)
                .tint(Theme.ink)
                .preferredColorScheme(settings.appearance.scheme)
                // A new language redraws every page (the texts worked out in code too), and dates follow it.
                .environment(\.locale, AppLanguage.locale)
                .id(settings.language)
                .onAppear { [clips, center, talks] in
                    clips.center = center
                    // The microphone and the speaker take turns.
                    center.onPlay = { [weak clips, weak talks] in
                        clips?.stop()
                        talks?.recorder.pause()
                    }
                    talks.beforeRecording = { [weak clips, weak center] in
                        clips?.stop()
                        center?.pauseAll()
                    }
                }
                .task { await syncer.every(minutes: 10) }
                #if DEBUG
                .task { await DebugLaunch.run(store: store, ui: ui, talks: talks) }
                #endif
        }
        .modelContainer(container)
        .onChange(of: phase) { _, now in
            switch now {
            case .active:
                Task { await account.refresh() }
                syncer.now()
                talks.opened()
            case .background:
                center.saveProgress()
                store.flush()
                syncer.now()
            default: break
            }
        }
    }
}

/// What's open over the tabs.
@Observable
final class AppUI {
    var tab: Tab = .listen
    var showPlayer = false
    /// The word practice, over everything.
    var showReview = false
    /// The next practice goes ahead of time (nothing was due).
    var reviewAhead = false
    /// The Welcome page, on first launch only.
    var welcomed = UserDefaults.standard.bool(forKey: "welcomed") {
        didSet { UserDefaults.standard.set(welcomed, forKey: "welcomed") }
    }

    enum Tab: Hashable { case listen, library, talk, words, search }

    /// A short message at the bottom ("Added to Up Next · 4th"), with Undo when it can be taken back.
    struct Toast: Identifiable {
        let id = UUID()
        let text: String
        var symbol = "text.badge.plus"
        var undo: (() -> Void)?
    }

    var toast: Toast?

    func show(_ toast: Toast) {
        self.toast = toast
        let id = toast.id
        Task {
            try? await Task.sleep(for: .seconds(3))
            if self.toast?.id == id { self.toast = nil }
        }
    }

    /// Adds to Up Next from anywhere, and says where it went.
    func addToUpNext(_ episode: PodcastEpisode, center: PlaybackCenter) {
        guard let place = center.addToQueue(episode) else { return }
        show(Toast(text: place == 1 ? "Added to Up Next · plays next" : L("Added to Up Next · %@", place.ordinal)) {
            center.removeFromQueue(episode.key)
        })
    }
}

extension Int {
    /// 1st, 2nd, 3rd, 4th…
    var ordinal: String {
        let f = NumberFormatter()
        f.numberStyle = .ordinal
        f.locale = AppLanguage.locale
        return f.string(from: NSNumber(value: self)) ?? "\(self)"
    }
}

#if DEBUG
/// Simulator shortcuts: `-sample YES` fills the phone with made-up words and missed sentences, as if synced from the
/// computer, to try the screens without an account; `-tab library|talk|words|search` opens a tab (`-openTalk 1|2|3` a conversation, `-noTalks YES` Real Talk before the first one, `-recording YES` while it listens); `-openPlayer YES` opens
/// the player on the episode last played.
enum DebugLaunch {
    static func run(store: RecordStore, ui: AppUI, talks: TalkStore) async {
        let d = UserDefaults.standard
        if d.bool(forKey: "sample") {
            ui.welcomed = true
            Sample.fill(store)
            talks.fill(d.bool(forKey: "noTalks") ? [] : Sample.talks)
            if d.bool(forKey: "recording") { talks.recorder.pretend() }
        }
        switch d.string(forKey: "tab") {
        case "library": ui.tab = .library
        case "words": ui.tab = .words
        case "talk": ui.tab = .talk
        case "search": ui.tab = .search
        default: break
        }
        if d.bool(forKey: "openReview") { ui.showReview = true }
        if d.bool(forKey: "openPlayer") { ui.showPlayer = true }
    }
}
#endif
