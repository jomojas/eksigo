import SwiftUI

/// The tabs (Listen, Library, Real Talk, Words, and Search on its own on the right), the mini player above them, and what opens
/// over them: the player and the word practice. Me is the round button at the top of Listen. The Welcome page comes
/// first, once.
struct RootView: View {
    @Environment(AppUI.self) private var ui
    @Environment(PlaybackCenter.self) private var center
    @Environment(Transcripts.self) private var transcripts
    @Environment(TalkStore.self) private var talks

    var body: some View {
        @Bindable var ui = ui
        Group {
            if ui.welcomed {
                TabView(selection: $ui.tab) {
                    Tab("Listen", systemImage: "headphones", value: AppUI.Tab.listen) { stack { ListenView() } }
                    Tab("Library", systemImage: "square.stack", value: AppUI.Tab.library) { stack { LibraryView() } }
                    Tab("Real Talk", systemImage: "waveform", value: AppUI.Tab.talk) { stack { RealTalkView() } }
                    Tab("Words", systemImage: "text.book.closed", value: AppUI.Tab.words) { stack { WordsView() } }
                    Tab(value: AppUI.Tab.search, role: .search) { stack { SearchView() } }
                }
                .miniPlayerAccessory(showing: hasMiniPlayer)
            } else {
                WelcomeView()
            }
        }
        .fullScreenCover(isPresented: $ui.showPlayer) { NowPlayingView() }
        .fullScreenCover(isPresented: .init(get: { talks.recorder.id != nil }, set: { _ in })) { RecordingView() }
        // The transcript follows the episode playing; a streamed one downloads by itself on Wi-Fi, since only its own
        // file gives the right times.
        .task(id: TranscriptWatch(key: center.episode?.key,
                                  file: center.episode.flatMap { center.isDownloaded($0) ? center.download(of: $0)?.url : nil },
                                  bytes: center.episode.flatMap { center.download(of: $0)?.bytes },
                                  cheap: center.cheapNetwork, supported: transcripts.supported)) {
            let file = center.episode.flatMap { center.download(of: $0) }
            transcripts.follow(center.episode, file: file)
            if let e = center.episode, file == nil, transcripts.supported, center.cheapNetwork, transcripts.transcript?.done != true {
                center.download(e, asked: false)
            }
        }
        .fullScreenCover(isPresented: $ui.showReview) { PracticeView() }
        .alert("Something went wrong", isPresented: Binding(get: { center.error != nil }, set: { if !$0 { center.error = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(center.error ?? "")
        }
    }

    private func stack<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        NavigationStack {
            content()
                .navigationDestination(for: PodcastShow.self) { ShowView(show: $0) }
                .navigationDestination(for: PodcastEpisode.self) { EpisodeView(episode: $0) }
                .navigationDestination(for: Listing.self) { ShowLoader(listing: $0) }
                .navigationDestination(for: Route.self) { $0.view }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: 0) {
                ToastView()
                if !MiniPlayer.isTabAccessory { MiniPlayer() }
            }
        }
    }

    private var hasMiniPlayer: Bool { center.episode != nil }
}

private extension View {
    /// From iOS 26.1 the mini player sits in the tab bar's own accessory spot, so the system leaves room for it at
    /// the bottom of every page (a view placed over the floating tab bar covered the last rows).
    @ViewBuilder func miniPlayerAccessory(showing: Bool) -> some View {
        if #available(iOS 26.1, *) {
            tabViewBottomAccessory(isEnabled: showing) { MiniPlayer() }
        } else {
            self
        }
    }
}

/// What the transcript depends on: the episode playing, its file on the phone, the connection.
private struct TranscriptWatch: Hashable {
    let key: String?
    let file: URL?
    let bytes: Int64?
    let cheap: Bool
    let supported: Bool
}

/// Pages reached from more than one place.
enum Route: Hashable {
    case word(String)
    case me
    case history
    case progress
    case settings
    case account
    case downloads
    case missedList
    case upNext
    case forLearners
    /// Apple's top shows, all or one topic (an Apple genre id).
    case topShows(Int?)
    /// A conversation in Real Talk.
    case talk(String)

    @ViewBuilder var view: some View {
        switch self {
        case .word(let key): WordView(key: key)
        case .me: MeView()
        case .history: HistoryView()
        case .progress: ProgressPage()
        case .settings: SettingsView()
        case .account: AccountView()
        case .downloads: DownloadsView()
        case .missedList: MissedListView(asPage: true)
        case .upNext: UpNextView(asPage: true)
        case .forLearners: ForLearnersView()
        case .topShows(let genre): TopShowsView(genre: genre)
        case .talk(let id): TalkView(id: id)
        }
    }
}

/// The message at the bottom, above the mini player, for a few seconds.
struct ToastView: View {
    @Environment(AppUI.self) private var ui

    var body: some View {
        if let t = ui.toast {
            HStack(spacing: 10) {
                Image(systemName: t.symbol).font(.system(size: 16, weight: .semibold))
                Text(L(t.text)).font(Theme.text(15, .semibold)).lineLimit(1)
                Spacer(minLength: 8)
                if let undo = t.undo {
                    Button("Undo") {
                        undo()
                        ui.toast = nil
                    }
                    .font(Theme.text(15, .semibold)).foregroundStyle(Theme.primary)
                }
            }
            .foregroundStyle(Theme.ink)
            .padding(.leading, 18).padding(.trailing, 16).frame(height: 50)
            .glassCapsule()
            .padding(.horizontal, 21).padding(.bottom, 8)
            .transition(.move(edge: .bottom).combined(with: .opacity))
            .id(t.id)
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.updatesFrequently)
        }
    }
}
