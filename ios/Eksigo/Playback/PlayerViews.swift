import AVKit
import SwiftUI

/// The episode playing, above the tabs: a tap opens the player.
struct MiniPlayer: View {
    @Environment(PlaybackCenter.self) private var center
    @Environment(AppUI.self) private var ui

    /// From iOS 26.1 the mini player is the tab bar's accessory (the system draws its glass and leaves room for it);
    /// before that it is our own card above the tab bar.
    static var isTabAccessory: Bool {
        if #available(iOS 26.1, *) { true } else { false }
    }

    var body: some View {
        if let e = center.episode {
            if Self.isTabAccessory {
                row(e).padding(.horizontal, 10)
            } else {
                row(e)
                    .padding(.leading, 8).padding(.trailing, 6).padding(.vertical, 6)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .padding(.horizontal, 8).padding(.bottom, 8)
            }
        }
    }

    private func row(_ e: PodcastEpisode) -> some View {
        HStack(spacing: 10) {
            Artwork(episode: e, size: Self.isTabAccessory ? 32 : 40, radius: 6)
            VStack(alignment: .leading, spacing: 1) {
                Text(e.title).font(Theme.text(14, .medium)).foregroundStyle(Theme.ink).lineLimit(1)
                Text("\(center.rate.speedText) · \(Stats.clock(max(0, center.duration - center.position))) left")
                    .font(Theme.mono(11)).foregroundStyle(Theme.inkSubtle).lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            IconButton(symbol: "gobackward.15", label: "Back 15 seconds", size: 18) { center.skip(-center.settings.skipBack) }
            IconButton(symbol: center.isPlaying ? "pause.fill" : "play.fill", label: center.isPlaying ? "Pause" : "Play", size: 18) {
                center.togglePlayPause()
            }
        }
        .contentShape(Rectangle())
        .onTapGesture { ui.showPlayer = true }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Now playing: \(e.title)")
        .accessibilityAction(named: "Open the player") { ui.showPlayer = true }
    }
}

/// Now playing (design P28, P29): the cover, the episode's missed sentences, the time bar and controls, what plays
/// next, and a row of labelled controls (speed, sleep, Up Next, AirPlay, more). Scrolled up: the missed sentences,
/// the episode's notes and details, with a small bar to keep control.
struct NowPlayingView: View {
    @Environment(PlaybackCenter.self) private var center
    @Environment(RecordStore.self) private var store
    @Environment(ClipPlayer.self) private var clips
    @Environment(Transcripts.self) private var transcripts
    @Environment(AppUI.self) private var ui
    @Environment(\.dismiss) private var dismiss
    @State private var scrub: Double?
    @State private var showTranscript = false
    @State private var showUpNext = false
    /// The episode (its audio address) whose missed sentences are open.
    @State private var missedList: String?
    @State private var showShow: PodcastShow?
    @State private var scrolled = false
    @State private var route = RouteName.current()
    @State private var tint: UIColor?

    var body: some View {
        VStack(spacing: 0) {
            NavBar(title: center.episode?.showTitle ?? "", close: true, quiet: true, onBack: { dismiss() }) {
                if let e = center.episode { MoreMenu(episode: e, showShow: $showShow) { moreLabel } }
            }
            if let e = center.episode {
                GeometryReader { g in
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            top(e, side: max(120, min(g.size.width - 72, g.size.height - (saying ? 358 + NowSayingCard.height : 400))))
                                .frame(minHeight: g.size.height)
                            details(e)
                        }
                        .padding(.horizontal, 28)
                    }
                    .onScrollGeometryChange(for: Bool.self) { $0.contentOffset.y > g.size.height * 0.55 } action: { _, new in
                        withAnimation(.easeOut(duration: 0.15)) { scrolled = new }
                    }
                    .overlay(alignment: .top) { if scrolled { compactBar(e) } }
                }
            }
        }
        .background(CoverBackdrop(tint: tint).ignoresSafeArea())
        // White on the cover's colour, whatever the phone's appearance.
        .environment(\.colorScheme, .dark)
        .environment(\.groupFill, .white.opacity(0.13))
        .preferredColorScheme(.dark)
        .task(id: center.episode?.key) {
            guard let e = center.episode else { return }
            let urls = [e.artworkUrl, e.showArtworkUrl].compactMap { $0 }
            let t = await CoverCache.shared.tint(urls)
            withAnimation(.easeOut(duration: 0.4)) { tint = t }
            // The missed sentences are marked on the time bar only when this is the computer's own file.
            await clips.prepare(missedHere(e).map(\.context))
        }
        .sheet(isPresented: $showTranscript) {
            TranscriptView().presentationDetents([.medium, .large]).presentationDragIndicator(.visible)
        }
        .sheet(isPresented: $showUpNext) {
            UpNextView().presentationDetents([.medium, .large]).presentationDragIndicator(.visible)
        }
        .sheet(isPresented: Binding(get: { missedList != nil }, set: { if !$0 { missedList = nil } })) {
            NavigationStack { MissedListView(asPage: false, only: missedList) }
        }
        .sheet(item: $showShow) { show in
            NavigationStack {
                ShowView(show: show)
                    .navigationDestination(for: PodcastEpisode.self) { EpisodeView(episode: $0) }
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.routeChangeNotification).receive(on: RunLoop.main)) { _ in
            route = RouteName.current()
        }
    }

    // MARK: The first screen

    private func top(_ e: PodcastEpisode, side: CGFloat) -> some View {
        // Fixed gaps from the design, top to bottom: cover 22, title 26, progress 22, controls 22, Up Next 26,
        // control row 20. The title row has the same height on every episode (the missed pill sits on its right),
        // so nothing moves between episodes; spare height goes under the control row.
        VStack(alignment: .leading, spacing: 0) {
            Artwork(episode: e, size: side, radius: 16)
                .shadow(color: .black.opacity(0.35), radius: 24, y: 14)
                .frame(maxWidth: .infinity)
                .padding(.top, 22)
            HStack(alignment: .top, spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(e.title).font(Theme.display(21)).foregroundStyle(Theme.ink).lineLimit(2)
                    Text([e.showTitle, e.published?.formatted(Date.FormatStyle(locale: AppLanguage.locale).day().month(.abbreviated))].compactMap { $0 }.joined(separator: " · "))
                        .font(Theme.text(17)).foregroundStyle(Theme.inkSubtle).lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                let missed = missedHere(e)
                if !missed.isEmpty {
                    Button { missedList = missed[0].audioUrl } label: {
                        HStack(spacing: 6) {
                            Image(systemName: "text.alignleft").font(.system(size: 14, weight: .semibold))
                            Text("\(missed.count) missed")
                        }
                        .font(Theme.text(13, .semibold)).foregroundStyle(Theme.ink)
                        .padding(.horizontal, 12).frame(height: 32)
                        .background(.white.opacity(0.16), in: Capsule())
                        .frame(minHeight: 44, alignment: .top)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(L("Read %@", plural(missed.count, "missed sentence")))
                }
            }
            .padding(.top, 26)
            scrubber(e).padding(.top, 22)
            controls.padding(.top, 22 - 10)  // the buttons' tap areas are taller than their glyphs
            if saying {
                NowSayingCard { showTranscript = true }.padding(.horizontal, -12).padding(.top, 8)
            }
            if let next = center.queue.first {
                Button { showUpNext = true } label: {
                    HStack(spacing: 10) {
                        Artwork(episode: next, size: 40, radius: 8)
                        VStack(alignment: .leading, spacing: 2) {
                            Text("UP NEXT · \(center.queue.count)").font(Theme.text(11, .semibold)).tracking(0.3).foregroundStyle(Theme.inkSubtle)
                            Text(next.title).font(Theme.text(15, .semibold)).foregroundStyle(Theme.ink).lineLimit(1)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        Image(systemName: "chevron.right").font(.system(size: 13, weight: .semibold)).foregroundStyle(Theme.inkTertiary)
                    }
                    .padding(.horizontal, 12).frame(height: 60)
                    .background(.white.opacity(0.13), in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Up next: \(next.title)")
                .padding(.horizontal, -12)
                .padding(.top, 26 - 10)
            }
            controlRow(e).padding(.horizontal, -16).padding(.top, 20).padding(.bottom, 8)
            Spacer(minLength: 0)
        }
    }

    private func scrubber(_ e: PodcastEpisode) -> some View {
        let marks = center.duration > 0 ? missedHere(e).filter { clips.canPlay($0.context) }
            .map { min(1, Double($0.startMs) / 1000 / center.duration) } : []
        return VStack(spacing: 8) {
            let value = scrub ?? center.position
            if !marks.isEmpty {
                // Where the missed sentences are, in yellow over the bar.
                GeometryReader { g in
                    ForEach(Array(marks.enumerated()), id: \.offset) { _, f in
                        Capsule().fill(Theme.missYellow).frame(width: 3, height: 9)
                            .position(x: 2 + (g.size.width - 4) * f, y: 4.5)
                    }
                }
                .frame(height: 9)
                .padding(.bottom, -14)
                .allowsHitTesting(false)
                .accessibilityHidden(true)
            }
            Slider(value: Binding(get: { value }, set: { scrub = $0 }), in: 0...max(center.duration, 1)) { editing in
                if !editing, let s = scrub {
                    center.seek(to: s)
                    scrub = nil
                }
            }
            .tint(Theme.ink)
            .accessibilityLabel("Position")
            .accessibilityValue(Stats.clock(value))
            HStack {
                Text(Stats.clock(value))
                Spacer()
                if !marks.isEmpty {
                    HStack(spacing: 5) {
                        Capsule().fill(Theme.missYellow).frame(width: 3, height: 9)
                        Text(L(marks.count, "%lld missed", "%lld missed"))
                    }
                    Spacer()
                }
                Text("−" + Stats.clock(center.duration - value))
            }
            .font(Theme.mono(12)).foregroundStyle(Theme.inkSubtle)
        }
    }

    private var controls: some View {
        HStack {
            IconButton(symbol: "gobackward.\(Int(center.settings.skipBack))", label: L("Back %lld seconds", Int(center.settings.skipBack)), size: 30) {
                center.skip(-center.settings.skipBack)
            }
            .frame(width: 56, height: 56)
            Spacer()
            Button { center.togglePlayPause() } label: {
                Image(systemName: center.isPlaying ? "pause.fill" : "play.fill").font(.system(size: 50))
                    .foregroundStyle(Theme.ink).frame(width: 76, height: 76).contentShape(Rectangle())
                    .contentTransition(.symbolEffect(.replace))
            }
            .buttonStyle(.plain)
            .accessibilityLabel(L(center.isPlaying ? "Pause" : "Play"))
            Spacer()
            IconButton(symbol: "goforward.\(Int(center.settings.skipForward))", label: L("Forward %lld seconds", Int(center.settings.skipForward)), size: 30) {
                center.skip(center.settings.skipForward)
            }
            .frame(width: 56, height: 56)
        }
        .padding(.horizontal, 14)
    }

    /// Speed · Sleep · Up Next · AirPlay · More, each with its name under it.
    private func controlRow(_ e: PodcastEpisode) -> some View {
        HStack(alignment: .top) {
            Menu {
                ForEach(AppSettings.speeds, id: \.self) { s in
                    Button { center.setRate(s) } label: {
                        if s == center.rate { Label(s.speedText, systemImage: "checkmark") } else { Text(s.speedText) }
                    }
                }
            } label: {
                ControlLabel(name: "Speed") { Text(center.rate.speedText).font(Theme.mono(15, .medium)).foregroundStyle(Theme.ink) }
            }
            .accessibilityLabel("Speed \(center.rate.speedText)")
            Spacer(minLength: 0)
            Menu {
                Button("Off") { center.sleep(after: nil) }
                ForEach([5, 15, 30, 45, 60], id: \.self) { m in Button("\(m) minutes") { center.sleep(after: m) } }
                Button("End of episode") { center.sleepAtEndOfEpisode() }
            } label: {
                TimelineView(.periodic(from: .now, by: 20)) { context in
                    ControlLabel(name: sleepText(context.date), on: center.sleepActive) {
                        Image(systemName: center.sleepActive ? "moon.fill" : "moon").font(.system(size: 20))
                    }
                }
            }
            .accessibilityLabel(center.sleepActive ? L("Sleep timer: %@", sleepText(.now)) : L("Sleep timer"))
            Spacer(minLength: 0)
            Button { showUpNext = true } label: {
                ControlLabel(name: "Up Next") {
                    Image(systemName: "list.bullet").font(.system(size: 20))
                        .overlay(alignment: .topTrailing) {
                            if !center.queue.isEmpty {
                                Text("\(center.queue.count)").font(Theme.text(10, .semibold)).foregroundStyle(Theme.canvas)
                                    .padding(.horizontal, 4).frame(minWidth: 16, minHeight: 16)
                                    .background(Theme.ink, in: Capsule())
                                    .offset(x: 10, y: -6)
                            }
                        }
                }
            }
            .buttonStyle(.plain)
            .accessibilityLabel(L("Up Next, %@", plural(center.queue.count, "episode")))
            Spacer(minLength: 0)
            ZStack {
                ControlLabel(name: route) { Image(systemName: "airplayaudio").font(.system(size: 20)) }
                RoutePicker().frame(width: 56, height: 52).opacity(0.02)
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Play on: \(route)")
            .accessibilityAddTraits(.isButton)
            Spacer(minLength: 0)
            MoreMenu(episode: e, showShow: $showShow) { ControlLabel(name: "More") { Image(systemName: "ellipsis").font(.system(size: 20)) } }
        }
    }

    private var moreLabel: some View {
        Image(systemName: "ellipsis").font(.system(size: 20)).foregroundStyle(Theme.ink).frame(width: 44, height: 44)
    }

    private func sleepText(_ now: Date) -> String {
        if center.sleepAtEnd { return L("End") }
        if let at = center.sleepAt { return L("%lld min", max(1, Int((at.timeIntervalSince(now) / 60).rounded(.up)))) }
        return L("Sleep")
    }

    // MARK: Scrolled up

    @ViewBuilder private func details(_ e: PodcastEpisode) -> some View {
        VStack(alignment: .leading, spacing: 22) {
            let missed = missedHere(e)
            if !missed.isEmpty {
                Block("Missed on your computer") {
                    Button { missedList = missed[0].audioUrl } label: {
                        RowGroup {
                            Row(title: L(missed.count, "%lld sentence you missed", "%lld sentences you missed"),
                                subtitle: "The sentences and what you typed",
                                chevron: true, leading: { IconTile("text.alignleft") }, trailing: { EmptyView() })
                        }
                    }
                    .buttonStyle(.plain)
                }
            }
            if !e.summary.isEmpty {
                Block("About this episode") {
                    Text(e.summary).font(Theme.text(15)).lineSpacing(5).foregroundStyle(Theme.inkMuted).padding(.horizontal, 4)
                        .textSelection(.enabled)
                }
            }
            Block("Episode") {
                RowGroup {
                    if let d = e.published { Row("Published") { RowValue(d.formatted(Date.FormatStyle(locale: AppLanguage.locale).day().month(.abbreviated).year())) } }
                    if center.duration > 0 { Row("Length") { RowValue(Stats.length(center.duration)) } }
                    Row("On this phone") { RowValue(downloadText(e)) }
                }
            }
        }
        .padding(.top, 8).padding(.bottom, 40)
    }

    /// The small bar once the cover has scrolled away (design P29).
    private func compactBar(_ e: PodcastEpisode) -> some View {
        HStack(spacing: 12) {
            Artwork(episode: e, size: 44)
            VStack(alignment: .leading, spacing: 3) {
                Text(e.title).font(Theme.text(15, .semibold)).foregroundStyle(Theme.ink).lineLimit(1)
                Text("\(Stats.clock(center.position)) · −\(Stats.clock(max(0, center.duration - center.position)))")
                    .font(Theme.mono(13)).foregroundStyle(Theme.inkSubtle)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            IconButton(symbol: center.isPlaying ? "pause.fill" : "play.fill", label: center.isPlaying ? "Pause" : "Play", size: 24) {
                center.togglePlayPause()
            }
        }
        .padding(.leading, 10).padding(.trailing, 6).padding(.vertical, 8)
        .glassCapsule()
        .padding(.horizontal, 16).padding(.top, 4).padding(.bottom, 10)
        .transition(.move(edge: .top).combined(with: .opacity))
    }

    // MARK: Helpers

    /// The card with what's being said has something to show (iOS 26 and later, English).
    private var saying: Bool { transcripts.supported && transcripts.key == center.episode?.key && transcripts.state != .idle }

    private func missedHere(_ e: PodcastEpisode) -> [Missed] {
        store.missed.filter { $0.ref.key == e.key }.sorted { $0.idx < $1.idx }
    }

    private func downloadText(_ e: PodcastEpisode) -> String {
        if let p = center.downloading[e.key] { return L("Downloading %lld%%", Int(p * 100)) }
        guard center.isDownloaded(e) else { return L("Streaming") }
        let bytes = center.downloads().first { $0.key == e.key }?.fileBytes ?? 0
        return bytes > 0 ? ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file) : L("Downloaded")
    }
}

/// An icon (or value) with its name under it, in the player's bottom row.
private struct ControlLabel<Icon: View>: View {
    let name: String
    var on = false
    @ViewBuilder var icon: Icon

    var body: some View {
        VStack(spacing: 5) {
            icon.foregroundStyle(on ? Theme.ink : Theme.inkMuted).frame(height: 24)
            Text(L(name)).font(Theme.text(11, .medium)).foregroundStyle(on ? Theme.ink : Theme.inkSubtle).lineLimit(1)
        }
        .frame(width: 64, height: 52)
        .contentShape(Rectangle())
    }
}

/// The player's More (design P31): download, go to the show, mark played, share, skip to what's next.
private struct MoreMenu<Label: View>: View {
    let episode: PodcastEpisode
    @Binding var showShow: PodcastShow?
    @ViewBuilder var label: Label
    @Environment(PlaybackCenter.self) private var center

    var body: some View {
        Menu {
            if let p = center.downloading[episode.key] {
                Button("Downloading \(Int(p * 100))%", systemImage: "arrow.down.circle") {}.disabled(true)
            } else if center.isDownloaded(episode) {
                Button("Remove download", systemImage: "trash", role: .destructive) { center.deleteDownload(episode) }
            } else {
                Button(episode.audioBytes.flatMap { $0 > 0 ? L("Download · %@", ByteCountFormatter.string(fromByteCount: $0, countStyle: .file)) : nil } ?? L("Download"),
                       systemImage: "arrow.down.circle") { center.download(episode) }
            }
            if let feed = episode.feedUrl {
                Button("Go to show", systemImage: "square.stack") {
                    showShow = PodcastShow(feedUrl: feed, title: episode.showTitle, author: nil, artworkUrl: episode.showArtworkUrl ?? episode.artworkUrl)
                }
            }
            Button("Mark as played", systemImage: "checkmark.circle") { center.markPlayed() }
            ShareLink(item: episode.audioUrl, subject: Text(episode.title), message: Text("\(episode.title) · \(episode.showTitle)")) {
                SwiftUI.Label("Share episode", systemImage: "square.and.arrow.up")
            }
            if let next = center.queue.first {
                Section {
                    Button("Skip to “\(next.title)”", systemImage: "forward.end") { center.playNextInQueue() }
                }
            }
        } label: {
            label
        }
        .accessibilityLabel("More")
    }
}

/// Where the sound goes: "iPhone", "AirPods Pro", a speaker's name.
enum RouteName {
    static func current() -> String {
        guard let out = AVAudioSession.sharedInstance().currentRoute.outputs.first else { return "iPhone" }
        switch out.portType {
        case .builtInSpeaker, .builtInReceiver: return UIDevice.current.model
        default: return out.portName
        }
    }
}

/// The system's AirPlay button.
struct RoutePicker: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView {
        let v = AVRoutePickerView()
        v.tintColor = UIColor(Theme.inkSubtle)
        v.activeTintColor = UIColor(Theme.ink)
        v.prioritizesVideoDevices = false
        return v
    }

    func updateUIView(_ uiView: AVRoutePickerView, context: Context) {}
}

/// The player's background: the cover's colour, from a lighter top to near-black, so white text always reads.
struct CoverBackdrop: View {
    var tint: UIColor?
    var body: some View {
        let base = tint ?? UIColor(white: 0.35, alpha: 1)
        LinearGradient(colors: [Self.shade(base, 0.7), Self.shade(base, 0.4), Self.shade(base, 0.16)], startPoint: .top, endPoint: .bottom)
    }

    /// The colour at most this bright, a little richer: white text reads on it.
    static func shade(_ c: UIColor, _ brightness: CGFloat) -> Color {
        var h: CGFloat = 0, s: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
        c.getHue(&h, saturation: &s, brightness: &b, alpha: &a)
        return Color(hue: h, saturation: min(0.85, s * 1.15), brightness: min(b, brightness))
    }
}

/// Read along (like Spotify's lyrics card): the transcript in a window of fixed height and one type size. Sentences come
/// in at the bottom and leave at the top, a line at a time, each under its time; the words already said are bright.
/// A tap on a sentence plays from there; the corner button opens the whole transcript. Until there is one, how it's
/// coming along.
struct NowSayingCard: View {
    static let height: CGFloat = 214
    var openAll: () -> Void
    @Environment(PlaybackCenter.self) private var center
    @Environment(Transcripts.self) private var transcripts

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let t = transcripts.transcript, !t.sentences.isEmpty, center.position < t.upTo || t.done {
                let now = t.index(at: center.position)
                HStack(spacing: 8) {
                    Text("READ ALONG").font(Theme.text(12, .bold)).tracking(0.4).foregroundStyle(Theme.inkSubtle)
                    Spacer()
                    if let now {
                        CardButton("arrow.counterclockwise", label: L("Replay sentence")) {
                            center.seek(to: max(0, t.sentences[now].start - 0.15)); if !center.isPlaying { center.resume() }
                        }
                    }
                    CardButton("arrow.up.left.and.arrow.down.right", label: L("Show the transcript"), action: openAll)
                }
                ReadAlong(transcript: t, now: now, time: center.position) { s in
                    center.seek(to: max(0, s.start - 0.15)); if !center.isPlaying { center.resume() }
                }
            } else {
                status
                Spacer(minLength: 0)
            }
        }
        .padding(.horizontal, 16).padding(.top, 10).padding(.bottom, 4)
        .frame(height: Self.height, alignment: .top)
        .background(.white.opacity(0.12), in: RoundedRectangle(cornerRadius: 22, style: .continuous))
        .accessibilityElement(children: .contain)
        .accessibilityAction(named: L("Show the transcript")) { openAll() }
    }

    @ViewBuilder private var status: some View {
        let line: String = switch transcripts.state {
        case .needsFile:
            center.episode.flatMap { center.downloading[$0.key] }.map { L("Downloading the episode to read along · %lld%%", Int($0 * 100)) }
                ?? L("What's said shows here once the episode is downloaded.")
        case .preparingModel: L("Getting Apple's English speech model ready, once…")
        case .working: transcripts.transcript.map { L("Writing down what's said · up to %@", Stats.clock($0.upTo)) } ?? L("Writing down what's said…")
        case .failed(let message): L("Couldn't write down what's said: %@", message)
        default: ""
        }
        Text("READ ALONG").font(Theme.text(12, .bold)).tracking(0.4).foregroundStyle(Theme.inkSubtle).frame(height: 36)
        HStack(alignment: .top, spacing: 10) {
            if transcripts.state == .working || transcripts.state == .preparingModel { ProgressView().controlSize(.small) }
            Text(line).font(Theme.text(15)).foregroundStyle(Theme.inkMuted).lineLimit(4)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        if transcripts.state == .needsFile, let e = center.episode, center.downloading[e.key] == nil {
            Button("Download") { center.download(e) }.buttonStyle(.eks(.secondary, small: true, height: 30)).padding(.top, 4)
        }
    }

    /// The sentence with the words said by `time` bright and the rest dim.
    static func spoken(_ s: Transcript.Sentence, at time: Double) -> AttributedString {
        var out = AttributedString()
        for (i, w) in s.words.enumerated() {
            var a = AttributedString((i > 0 ? " " : "") + w.text)
            a.foregroundColor = w.start <= time ? Theme.ink : Theme.inkSubtle
            out += a
        }
        return out
    }
}

/// A round icon button in the card's header.
private struct CardButton: View {
    let icon: String
    let label: String
    let action: () -> Void
    init(_ icon: String, label: String, action: @escaping () -> Void) { self.icon = icon; self.label = label; self.action = action }
    var body: some View {
        Button(action: action) {
            Image(systemName: icon).font(.system(size: 14, weight: .semibold)).foregroundStyle(Theme.ink)
                .frame(width: 34, height: 34).background(.white.opacity(0.14), in: Circle())
                .frame(width: 44, height: 36).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

/// The transcript's window: the sentences around the one being said, every word its own view, slid so that the line
/// being said sits a third of the way down. Lines leave at the top and come in at the bottom, however long the
/// sentence. Not scrolled by hand: it always shows where the episode is.
private struct ReadAlong: View {
    let transcript: Transcript
    let now: Int?
    let time: Double
    let play: (Transcript.Sentence) -> Void

    var body: some View {
        let all = transcript.sentences
        let from = max(0, (now ?? 0) - 3), to = min(all.count, (now ?? 0) + 6)
        let target = target
        ReadAlongLayout(gap: 14, wordSpacing: 5, lineSpacing: 3, focus: target.map { $0.0 * 1000 + $0.1 }, at: 0.34) {
            ForEach(all[from..<to]) { s in
                Text(Stats.clock(s.start)).font(Theme.mono(12, .medium)).foregroundStyle(Theme.inkTertiary)
                    .layoutValue(key: SentenceStart.self, value: true)
                    .onTapGesture { play(s) }
                ForEach(Array(s.words.enumerated()), id: \.offset) { j, w in
                    // The dim word stays as it is; the bright one shows over it once said (a changed word would
                    // skip the slide).
                    Text(w.text).font(Theme.text(20, .bold)).foregroundStyle(Theme.inkSubtle.opacity(0.75))
                        .overlay(alignment: .topLeading) {
                            Text(w.text).font(Theme.text(20, .bold)).foregroundStyle(Theme.ink).fixedSize()
                                .opacity(w.start <= time + 0.05 ? 1 : 0)
                        }
                        .layoutValue(key: WordTag.self, value: s.id * 1000 + j)
                        .onTapGesture { play(s) }
                }
            }
        }
        .animation(.easeInOut(duration: 0.35), value: target.map { $0.0 * 1000 + $0.1 })
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .clipped()
        // Lines leave at the top and come in at the bottom softly.
        .mask(LinearGradient(stops: [.init(color: .clear, location: 0), .init(color: .black, location: 0.16),
                                     .init(color: .black, location: 0.84), .init(color: .clear, location: 1)],
                             startPoint: .top, endPoint: .bottom))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(now.map { all[$0].text } ?? "")
    }

    /// The word being said: its sentence and place in it.
    private var target: (Int, Int)? {
        guard let now else { return nil }
        let words = transcript.sentences[now].words
        return (now, words.lastIndex { $0.start <= time + 0.05 } ?? 0)
    }
}

nonisolated private struct SentenceStart: LayoutValueKey { static let defaultValue = false }
/// Which word a view is (sentence × 1000 + word): fixed, so a word never changes but its colour.
nonisolated private struct WordTag: LayoutValueKey { static let defaultValue = -1 }

/// Lays a sentence's time on its own line, then its words left to right like text; the line holding the focused word
/// goes at `at` of the height (before any word is said, the first sentence starts there).
private struct ReadAlongLayout: Layout {
    var gap: CGFloat
    var wordSpacing: CGFloat
    var lineSpacing: CGFloat
    /// The word being said, as its `WordTag`.
    var focus: Int?
    var at: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        CGSize(width: proposal.width ?? 300, height: proposal.height ?? 160)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var points: [CGPoint] = []
        var sizes: [CGSize] = []
        var x: CGFloat = 0, y: CGFloat = 0, lineHeight: CGFloat = 0
        var focusY: CGFloat?
        var first = true
        for v in subviews {
            let size = v.sizeThatFits(ProposedViewSize(width: bounds.width, height: nil))
            if v[SentenceStart.self] {
                if !first { y += lineHeight + gap }
                first = false
                points.append(CGPoint(x: 0, y: y))
                y += size.height + 2
                x = 0; lineHeight = 0
            } else {
                if x > 0, x + size.width > bounds.width {
                    y += lineHeight + lineSpacing
                    x = 0; lineHeight = 0
                }
                points.append(CGPoint(x: x, y: y))
                x += size.width + wordSpacing
                lineHeight = max(lineHeight, size.height)
                if let focus, v[WordTag.self] == focus { focusY = y }
            }
            sizes.append(size)
        }
        let shift = (focusY ?? 0) - bounds.height * at
        for (i, v) in subviews.enumerated() {
            v.place(at: CGPoint(x: bounds.minX + points[i].x, y: bounds.minY + points[i].y - shift),
                    proposal: ProposedViewSize(sizes[i]))
        }
    }
}

/// The whole transcript (design A): every sentence, the one playing bright and kept in view; a tap plays from there.
struct TranscriptView: View {
    @Environment(PlaybackCenter.self) private var center
    @Environment(Transcripts.self) private var transcripts

    var body: some View {
        let t = transcripts.transcript
        let now = t?.index(at: center.position)
        NavigationStack {
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 14) {
                        ForEach(t?.sentences ?? []) { s in
                            Button { center.seek(to: max(0, s.start - 0.15)); if !center.isPlaying { center.resume() } } label: {
                                HStack(alignment: .firstTextBaseline, spacing: 12) {
                                    Text(Stats.clock(s.start)).font(Theme.mono(12)).foregroundStyle(Theme.inkTertiary).frame(width: 44, alignment: .leading)
                                    Text(s.id == now ? NowSayingCard.spoken(s, at: center.position) : AttributedString(s.text))
                                        .font(Theme.text(17, s.id == now ? .semibold : .regular))
                                        .foregroundStyle(s.id == now ? Theme.ink : Theme.inkSubtle)
                                        .multilineTextAlignment(.leading)
                                        .frame(maxWidth: .infinity, alignment: .leading)
                                }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .id(s.id)
                            .accessibilityLabel("\(Stats.clock(s.start)), \(s.text)")
                            .accessibilityHint("Plays from here")
                        }
                        if transcripts.state == .working {
                            HStack(spacing: 8) {
                                ProgressView().controlSize(.small)
                                Text(L("Writing down what's said · up to %@", Stats.clock(t?.upTo ?? 0)))
                            }
                            .font(Theme.text(14)).foregroundStyle(Theme.inkSubtle).padding(.top, 8)
                        }
                        Note("Written on this iPhone from the episode's own file, so it may have small mistakes.").padding(.top, 8)
                    }
                    .padding(.horizontal, 20).padding(.vertical, 12)
                }
                // Once the sheet has laid out its rows: the sentence playing in the middle.
                .task {
                    try? await Task.sleep(for: .milliseconds(80))
                    if let now { proxy.scrollTo(now, anchor: .center) }
                }
                .onChange(of: now) { _, i in
                    if let i { withAnimation(.easeInOut(duration: 0.3)) { proxy.scrollTo(i, anchor: .center) } }
                }
            }
            .navigationTitle("Transcript")
            .navigationBarTitleDisplayMode(.inline)
        }
    }
}
