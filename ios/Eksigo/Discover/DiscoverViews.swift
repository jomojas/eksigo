import SwiftData
import SwiftUI

/// The Search tab (design A): the system's search field; before a search, shows for learners, Apple's top shows and
/// topics. Shows or episodes from Apple's directory; an RSS link opens that feed.
struct SearchView: View {
    @Query(sort: \Subscription.subscribedAt) private var subscriptions: [Subscription]
    @State private var top: [Listing] = []
    /// Why Apple's top shows couldn't be shown (no connection, or an empty chart); nil while they load.
    @State private var topError: String?
    @State private var text = ""
    @State private var kind = 0
    @State private var shows: [PodcastShow] = []
    @State private var episodes: [PodcastEpisode] = []
    @State private var loading = false
    @State private var error: String?
    private let learners = Directory.forLearners()

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 26) {
                if term.isEmpty { browse } else { results }
            }
            .padding(.horizontal, 16).padding(.top, 4).padding(.bottom, 24)
        }
        .canvas()
        .navigationTitle("Search")
        .toolbarTitleDisplayMode(.inlineLarge)
        // Always showing at the top, not tucked away until the page is pulled down.
        .searchable(text: $text, placement: .navigationBarDrawer(displayMode: .always), prompt: Text("Shows, episodes or an RSS link"))
        .searchScopes($kind, activation: .onSearchPresentation) {
            Text("Shows").tag(0)
            Text("Episodes").tag(1)
        }
        .autocorrectionDisabled()
        .textInputAutocapitalization(.never)
        .onSubmit(of: .search) { Task { await search() } }
        // Searches as you type, once you stop for a moment.
        .task(id: "\(term)|\(kind)") {
            guard !term.isEmpty, !isLink else { return }
            try? await Task.sleep(for: .milliseconds(450))
            guard !Task.isCancelled else { return }
            await search()
        }
        .task {
            guard top.isEmpty else { return }
            topError = nil
            do {
                top = try await Directory.top()
                if top.isEmpty { topError = L("No shows in this chart right now.") }
            } catch is CancellationError {
            } catch let e as URLError where e.code == .cancelled {
            } catch {
                topError = L("Couldn't load the chart: %@", error.localizedDescription)
            }
        }
    }

    private var term: String { text.trimmingCharacters(in: .whitespaces) }
    private var isLink: Bool { URL(string: term)?.scheme?.hasPrefix("http") == true }

    @ViewBuilder private var browse: some View {
        Block("For learners", trailing: { NavigationLink("See All", value: Route.forLearners) }) {
            PlainRows {
                ForEach(learners.prefix(4)) { ListingRow(listing: $0) }
            }
            .padding(.horizontal, -16)
        }

        Block("Top shows", trailing: { NavigationLink("See All", value: Route.topShows(nil)) }) {
            if let topError, top.isEmpty {
                Note(topError)
            } else if top.isEmpty {
                HStack { Spacer(); ProgressView(); Spacer() }.frame(height: 192)
            } else {
                ChartColumns(listings: Array(top.prefix(12)))
            }
        }

        Block("Browse categories") {
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 10), GridItem(.flexible(), spacing: 10)], spacing: 10) {
                ForEach(Directory.topics) { t in
                    NavigationLink(value: Route.topShows(t.id)) {
                        VStack(alignment: .leading) {
                            Image(systemName: t.symbol).font(.system(size: 20, weight: .semibold))
                            Spacer(minLength: 0)
                            Text(L(t.name)).font(Theme.display(17)).lineLimit(1).minimumScaleFactor(0.8)
                        }
                        .foregroundStyle(.white)
                        .padding(12).frame(maxWidth: .infinity, alignment: .leading).frame(height: 80)
                        .background(TopicColor.gradient(t.id), in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    @ViewBuilder private var results: some View {
        VStack(alignment: .leading, spacing: 12) {
            if loading && shows.isEmpty && episodes.isEmpty { HStack { Spacer(); ProgressView(); Spacer() }.padding(.top, 20) }
            if let error { Note(error) }
            if kind == 0 || isLink, !shows.isEmpty {
                PlainRows {
                    ForEach(shows) { ShowRow(show: $0) }
                }
                .padding(.horizontal, -16)
            }
            if kind == 1 || isLink, !episodes.isEmpty {
                PlainRows { ForEach(episodes) { EpisodeRow(episode: $0, showArt: true, plain: true) } }
                    .padding(.horizontal, -16)
            }
            Note("Paste an RSS link to add a show that isn't listed.")
        }
    }

    private func search() async {
        let term = term
        guard !term.isEmpty else { return }
        loading = true
        error = nil
        defer { loading = false }
        do {
            if isLink, let url = URL(string: term) {
                let feed = try await FeedCache.shared.load(url)
                shows = [feed.show]
                episodes = feed.episodes
            } else if kind == 0 {
                let found = try await ApplePodcasts.searchShows(term)
                guard term == self.term else { return }
                shows = found
                if found.isEmpty { error = L("No shows found for “%@”.", term) }
            } else {
                let found = try await ApplePodcasts.searchEpisodes(term)
                guard term == self.term else { return }
                episodes = found
                if found.isEmpty { error = L("No episodes found for “%@”.", term) }
            }
        } catch is CancellationError {
        } catch let e as URLError where e.code == .cancelled {
        } catch {
            self.error = L("Couldn't search: %@", error.localizedDescription)
        }
    }
}

/// Follow, or Following with a check: a show's button in lists and on its page.
struct FollowButton: View {
    let following: Bool
    var title: String = ""
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 4) {
                if following { Image(systemName: "checkmark").font(.system(size: 12, weight: .bold)) }
                Text(L(following ? "Following" : "Follow"))
            }
            .font(Theme.text(14, .semibold))
            .foregroundStyle(following ? Theme.inkSubtle : Theme.primary)
            .padding(.horizontal, 12).frame(height: 32)
            .background(following ? Theme.surface2 : Theme.primarySoft, in: Capsule())
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(L(following ? "Following %@. Unfollow" : "Follow %@", title))
    }
}

/// A show found in a search: a tap opens it; Follow on the right.
struct ShowRow: View {
    let show: PodcastShow
    @Environment(\.modelContext) private var context
    @Query private var subscriptions: [Subscription]

    var body: some View {
        let following = subscriptions.contains { $0.feedUrl == show.feedUrl.absoluteString }
        NavigationLink(value: show) {
            Row(title: show.title, subtitle: [show.author, show.genre].compactMap { $0 }.joined(separator: " · "),
                leading: { Artwork(url: show.artworkUrl, size: 56, radius: 12) },
                trailing: { FollowButton(following: following, title: show.title) { Store.setSubscribed(show, !following, in: context) } })
        }
        .buttonStyle(.plain)
    }
}

/// A row that scrolls sideways, to the screen's edges.
struct Shelf<Content: View>: View {
    var spacing: CGFloat = 12
    @ViewBuilder var content: Content
    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            LazyHStack(alignment: .top, spacing: spacing) { content }
                .scrollTargetLayout()
                .padding(.horizontal, 16)
        }
        .scrollTargetBehavior(.viewAligned)
        .padding(.horizontal, -16)
    }
}

/// A show as a cover with its name under it.
struct ListingTile: View {
    let listing: Listing
    var size: CGFloat? = nil

    var body: some View {
        link {
            VStack(alignment: .leading, spacing: 6) {
                if let size {
                    Artwork(url: listing.artworkUrl, size: size, radius: 14)
                } else {
                    Color.clear.aspectRatio(1, contentMode: .fit)
                        .overlay { GeometryReader { g in Artwork(url: listing.artworkUrl, size: g.size.width, radius: 14) } }
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(listing.title).font(Theme.text(15, .medium)).foregroundStyle(Theme.ink).lineLimit(1)
                    Text(listing.note ?? listing.author).font(Theme.text(13)).foregroundStyle(Theme.inkSubtle).lineLimit(1)
                }
            }
            .frame(width: size)
            .contentShape(Rectangle())
        }
    }

    @ViewBuilder private func link<L: View>(@ViewBuilder _ label: () -> L) -> some View {
        if let show = listing.show {
            NavigationLink(value: show, label: label).buttonStyle(.plain)
        } else {
            NavigationLink(value: listing, label: label).buttonStyle(.plain)
        }
    }
}

/// Top shows three to a column, columns side by side: swipe for the next three.
private struct ChartColumns: View {
    let listings: [Listing]

    var body: some View {
        let columns = stride(from: 0, to: listings.count, by: 3).map { Array(listings[$0..<min($0 + 3, listings.count)]) }
        ScrollView(.horizontal, showsIndicators: false) {
            LazyHStack(alignment: .top, spacing: 16) {
                ForEach(Array(columns.enumerated()), id: \.offset) { c, column in
                    VStack(spacing: 0) {
                        ForEach(Array(column.enumerated()), id: \.offset) { r, item in
                            ChartRow(listing: item, rank: c * 3 + r + 1)
                            if r < column.count - 1 { Rectangle().fill(Theme.hairline).frame(height: 0.5).padding(.leading, 94) }
                        }
                    }
                    .containerRelativeFrame(.horizontal) { w, _ in w - 32 - 40 }
                }
            }
            .scrollTargetLayout()
            .padding(.horizontal, 16)
        }
        .scrollTargetBehavior(.viewAligned)
        .padding(.horizontal, -16)
    }
}

private struct ChartRow: View {
    let listing: Listing
    let rank: Int

    var body: some View {
        NavigationLink(value: listing) {
            HStack(spacing: 12) {
                Artwork(url: listing.artworkUrl, size: 52)
                Text("\(rank)").font(Theme.mono(17, .semibold)).foregroundStyle(Theme.inkSubtle).frame(width: 18, alignment: .leading)
                VStack(alignment: .leading, spacing: 2) {
                    Text(listing.title).font(Theme.text(16, .semibold)).foregroundStyle(Theme.ink).lineLimit(1)
                    Text(listing.author).font(Theme.text(13)).foregroundStyle(Theme.inkSubtle).lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(height: 64)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// For learners, all of it (design P25): a grid of covers.
struct ForLearnersView: View {
    private let learners = Directory.forLearners()

    var body: some View {
        Page(title: "For learners") {
            Text("Shows made for people learning English: clear voices, a gentler pace.")
                .font(Theme.text(15)).lineSpacing(2).foregroundStyle(Theme.inkSubtle).padding(.horizontal, 4)
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 16), GridItem(.flexible(), spacing: 16)], spacing: 18) {
                ForEach(learners) { ListingTile(listing: $0) }
            }
        }
    }
}

/// Apple's top shows, all or one topic (design P24), each with Follow.
struct TopShowsView: View {
    @State var genre: Int?
    @State private var shows: [Listing] = []
    @State private var error: String?
    @State private var loaded = false

    var body: some View {
        Page(title: "Top shows") {
            ChipRow(items: [(Int?.none, "All")] + Directory.topics.map { (Int?.some($0.id), $0.name) }, selection: $genre)
            Note("Apple Podcasts chart · United States")
            if let error {
                Note(error)
            } else if shows.isEmpty && loaded {
                Note("No shows in this chart right now.")
            } else if shows.isEmpty {
                HStack { Spacer(); ProgressView(); Spacer() }.padding(.vertical, 30)
            } else {
                RowGroup {
                    ForEach(Array(shows.enumerated()), id: \.element.id) { i, l in ListingRow(listing: l, rank: i + 1) }
                }
            }
        }
        .task(id: genre) {
            shows = []
            error = nil
            loaded = false
            do {
                shows = try await Directory.top(genre: genre)
                loaded = true
            } catch is CancellationError {
            } catch let e as URLError where e.code == .cancelled {
            } catch {
                self.error = L("Couldn't load the chart: %@", error.localizedDescription)
            }
        }
    }
}

/// A show in a list, with Follow (a chart show is looked up first: Apple's charts give no feed).
struct ListingRow: View {
    let listing: Listing
    var rank: Int? = nil
    @Environment(\.modelContext) private var context
    @Query private var subscriptions: [Subscription]
    @State private var working = false

    var body: some View {
        if let show = listing.show {
            NavigationLink(value: show) { row }.buttonStyle(.plain)
        } else {
            NavigationLink(value: listing) { row }.buttonStyle(.plain)
        }
    }

    private var feedUrl: URL? { listing.feedUrl ?? listing.appleId.flatMap { Directory.looked[$0]?.feedUrl } }

    private var row: some View {
        let subscribed = !matching.isEmpty
        return Row(title: listing.title, subtitle: listing.note ?? listing.author,
                   leading: {
                       HStack(spacing: 10) {
                           if let rank { Text("\(rank)").font(Theme.mono(17, .semibold)).foregroundStyle(Theme.inkSubtle).frame(width: 22) }
                           Artwork(url: listing.artworkUrl, size: 56, radius: 10)
                       }
                   },
                   trailing: {
                       if working {
                           ProgressView().frame(width: 44, height: 44)
                       } else {
                           FollowButton(following: subscribed, title: listing.title) { Task { await toggle(subscribed) } }
                       }
                   })
    }

    /// Subscriptions for this show. Apple's charts give no feed until the show is looked up, so before that the
    /// title decides (both come from Apple's directory, so they match).
    private var matching: [Subscription] {
        if let url = feedUrl?.absoluteString { return subscriptions.filter { $0.feedUrl == url } }
        let title = Self.normal(listing.title)
        return subscriptions.filter { $0.show.map { Self.normal($0.title) == title } ?? false }
    }

    private static func normal(_ s: String) -> String {
        s.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }

    private func toggle(_ subscribed: Bool) async {
        if subscribed {
            matching.forEach(context.delete)
            try? context.save()
            return
        }
        if let show = listing.show {
            Store.setSubscribed(show, !subscribed, in: context)
            return
        }
        guard let id = listing.appleId else { return }
        working = true
        defer { working = false }
        guard let show = try? await Directory.lookupCached(id) else { return }
        Store.setSubscribed(show, !subscribed, in: context)
    }
}

/// A chart show has no feed until Apple's directory is asked.
struct ShowLoader: View {
    let listing: Listing
    @State private var show: PodcastShow?
    @State private var error: String?

    var body: some View {
        Group {
            if let show {
                ShowView(show: show)
            } else if let error {
                Page(title: listing.title) { Note(error) }
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity).canvas()
            }
        }
        .task {
            guard show == nil, let id = listing.appleId else { return }
            do { show = try await Directory.lookup(id) } catch { self.error = error.localizedDescription }
        }
    }
}

/// A show (design A): the cover on its own colour, the latest episode and Follow, then its episodes, all, unplayed or
/// downloaded.
struct ShowView: View {
    let show: PodcastShow
    @Environment(\.modelContext) private var context
    @Environment(PlaybackCenter.self) private var center
    @Query private var subscriptions: [Subscription]
    @Query private var records: [EpisodeRecord]
    @State private var feed: FeedParser.Feed?
    @State private var error: String?
    @State private var newestFirst = true
    @State private var filter = Filter.all
    @State private var expanded = false
    @State private var tint: UIColor?

    enum Filter: Hashable { case all, unplayed, downloaded }

    var body: some View {
        let subscribed = subscriptions.contains { $0.feedUrl == show.feedUrl.absoluteString }
        let current = feed?.show ?? show
        Page {
            // The cover on its own colour, edge to edge under the bar.
            VStack(spacing: 14) {
                Artwork(url: current.artworkUrl ?? show.artworkUrl, size: 168, radius: 22)
                    .shadow(color: .black.opacity(0.3), radius: 20, y: 12)
                VStack(spacing: 4) {
                    Text(current.title.isEmpty ? show.title : current.title).font(Theme.display(24, .heavy)).foregroundStyle(.white)
                        .multilineTextAlignment(.center).lineLimit(3)
                    let line = [current.author ?? show.author, current.genre ?? show.genre,
                                feed.map { L($0.episodes.count, "%lld episode", "%lld episodes") }].compactMap { $0 }.filter { !$0.isEmpty }
                    if !line.isEmpty {
                        Text(line.joined(separator: " · ")).font(Theme.text(15)).foregroundStyle(.white.opacity(0.78)).lineLimit(2)
                            .multilineTextAlignment(.center)
                    }
                }
                HStack(spacing: 10) {
                    Button {
                        if let e = feed?.episodes.first { center.play(e) }
                    } label: {
                        Label("Latest episode", systemImage: "play.fill")
                            .font(Theme.text(16, .bold)).foregroundStyle(.black)
                            .frame(maxWidth: .infinity).frame(height: 48)
                            .background(.white, in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .disabled(feed?.episodes.isEmpty ?? true)
                    Button {
                        Store.setSubscribed(current.artworkUrl == nil ? show : current, !subscribed, in: context)
                    } label: {
                        Label(L(subscribed ? "Following" : "Follow"), systemImage: subscribed ? "checkmark" : "plus")
                            .font(Theme.text(16, .bold)).foregroundStyle(.white)
                            .frame(maxWidth: .infinity).frame(height: 48)
                            .background(subscribed ? AnyShapeStyle(.white.opacity(0.22)) : AnyShapeStyle(Theme.primary), in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(L(subscribed ? "Following %@. Unfollow" : "Follow %@", current.title))
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.top, 8).padding(.bottom, 44)
            .background {
                // Fades out over the last 36 points, under the buttons, never behind them.
                CoverBackdrop(tint: tint)
                    .padding(.horizontal, -16).padding(.top, -400)
                    .mask {
                        VStack(spacing: 0) {
                            Color.black
                            LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .bottom).frame(height: 36)
                        }
                        .padding(.horizontal, -16).padding(.top, -400)
                    }
            }
            .task {
                let urls = [current.artworkUrl ?? show.artworkUrl].compactMap { $0 }
                let t = await CoverCache.shared.tint(urls)
                withAnimation(.easeOut(duration: 0.3)) { tint = t }
            }
            if let summary = current.summary ?? show.summary, !summary.isEmpty {
                Text(summary).font(Theme.text(15)).lineSpacing(2).foregroundStyle(Theme.inkSubtle)
                    .lineLimit(expanded ? nil : 3)
                    .onTapGesture { expanded.toggle() }
            }
            Block("Episodes", trailing: {
                Button(L(newestFirst ? "Newest first" : "Oldest first")) { newestFirst.toggle() }
            }) {
                ChipRow(items: [(Filter.all, "All"), (.unplayed, "Unplayed"), (.downloaded, "Downloaded")], selection: $filter)
                    .padding(.bottom, 4)
                if let feed {
                    let list = filtered(newestFirst ? feed.episodes : Array(feed.episodes.reversed()))
                    if list.isEmpty {
                        Note(filter == .downloaded ? "No episodes of this show are downloaded." : "You've played every episode.")
                            .padding(.vertical, 12)
                    } else {
                        episodeList(list)
                    }
                } else if let error {
                    Note(error)
                } else {
                    HStack { Spacer(); ProgressView(); Spacer() }.padding(.vertical, 20)
                }
            }
        }
        .task {
            if let f = FeedCache.shared.feed(show.feedUrl) { feed = f }
            do { feed = try await FeedCache.shared.load(show.feedUrl) } catch { self.error = L("Couldn't read this show's feed: %@", error.localizedDescription) }
        }
    }

    private func filtered(_ episodes: [PodcastEpisode]) -> [PodcastEpisode] {
        switch filter {
        case .all: return episodes
        case .downloaded: return episodes.filter { center.isDownloaded($0) }
        case .unplayed:
            let played = Set(records.filter(\.played).map(\.key))
            return episodes.filter { !played.contains($0.key) }
        }
    }
}

extension ShowView {
    /// A show can have thousands of episodes: rows are made only as they scroll in, and played/left come from one
    /// lookup rather than a query per row.
    fileprivate func episodeList(_ episodes: [PodcastEpisode]) -> some View {
        let byKey = Dictionary(records.map { ($0.key, $0) }, uniquingKeysWith: { a, _ in a })
        let last = episodes.last?.id
        return LazyVStack(spacing: 0) {
            ForEach(episodes) { e in
                ShowEpisodeRow(episode: e, record: byKey[e.key])
                if e.id != last { Rectangle().fill(Theme.hairline).frame(height: 0.5) }
            }
        }
    }
}

/// An episode on its show's page: the date, the title, two lines about it, then play (with what's left), Up Next and
/// download.
private struct ShowEpisodeRow: View {
    let episode: PodcastEpisode
    let record: EpisodeRecord?
    @Environment(PlaybackCenter.self) private var center
    @Environment(AppUI.self) private var ui

    var body: some View {
        let current = center.episode?.key == episode.key
        let playing = current && center.isPlaying
        let position = current ? center.position : record?.position ?? 0
        let duration = record?.duration ?? 0 > 0 ? record!.duration : episode.duration ?? 0
        let started = position > 30 && duration > 0 && record?.played != true
        VStack(alignment: .leading, spacing: 6) {
            NavigationLink(value: episode) {
                VStack(alignment: .leading, spacing: 6) {
                    if let d = episode.published {
                        Text(relativeDay(d).uppercased()).font(Theme.text(13, .medium)).foregroundStyle(Theme.inkSubtle)
                    }
                    Text(episode.title).font(Theme.text(17, .bold)).foregroundStyle(record?.played == true ? Theme.inkSubtle : Theme.ink)
                        .lineLimit(3).multilineTextAlignment(.leading)
                    if !episode.summary.isEmpty {
                        Text(episode.summary).font(Theme.text(14)).lineSpacing(1).foregroundStyle(Theme.inkSubtle).lineLimit(2)
                            .multilineTextAlignment(.leading)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            HStack(spacing: 6) {
                Button { current ? center.togglePlayPause() : center.play(episode) } label: {
                    HStack(spacing: 7) {
                        Image(systemName: playing ? "pause.fill" : "play.fill").font(.system(size: 12))
                        if started {
                            ZStack(alignment: .leading) {
                                Capsule().fill(Theme.primary.opacity(0.25))
                                Capsule().fill(Theme.primary).frame(width: 34 * min(1, position / duration))
                            }
                            .frame(width: 34, height: 4)
                            Text(L("%@ left", Stats.length(max(60, duration - position))))
                        } else if record?.played == true {
                            Text("Played")
                        } else if duration > 0 {
                            Text(Stats.length(duration))
                        } else {
                            Text("Play")
                        }
                    }
                    .font(Theme.text(14, .bold)).foregroundStyle(Theme.primary)
                    .padding(.horizontal, 12).frame(height: 34)
                    .background(Theme.primarySoft, in: Capsule())
                    .frame(minHeight: 44)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(L(playing ? "Pause %@" : "Play %@", episode.title))
                Spacer(minLength: 0)
                if !current {
                    let queued = center.isQueued(episode)
                    IconButton(symbol: queued ? "text.badge.checkmark" : "text.badge.plus",
                               label: queued ? "In Up Next. Remove" : "Add to Up Next", size: 18, color: Theme.primary) {
                        if queued { center.removeFromQueue(episode.key) } else { ui.addToUpNext(episode, center: center) }
                    }
                }
                if let p = center.downloading[episode.key] {
                    ProgressView(value: p).progressViewStyle(.circular).frame(width: 44, height: 44)
                        .accessibilityLabel("Downloading")
                } else if center.isDownloaded(episode) {
                    Label("Downloaded", systemImage: "arrow.down.circle.fill").font(Theme.text(13, .semibold))
                        .foregroundStyle(Theme.success).labelStyle(.titleAndIcon).frame(minHeight: 44)
                } else {
                    IconButton(symbol: "arrow.down.circle", label: "Download", size: 20, color: Theme.primary) { center.download(episode) }
                }
            }
        }
        .padding(.vertical, 12)
    }
}

/// An episode (design P09): play, download, and how its dictation went on the computer.
struct EpisodeView: View {
    let episode: PodcastEpisode
    @Environment(PlaybackCenter.self) private var center
    @Environment(RecordStore.self) private var store
    @Environment(AppUI.self) private var ui
    @State private var expanded = false
    @State private var showMissed = false

    var body: some View {
        let missed = store.missed.filter { $0.ref.key == episode.key }.sorted { $0.idx < $1.idx }
        let practice = store.practices.first { $0.ref.key == episode.key }
        Page {
            HStack(spacing: 14) {
                Artwork(episode: episode, size: 64)
                VStack(alignment: .leading, spacing: 4) {
                    Text([episode.showTitle, episode.published?.formatted(Date.FormatStyle(locale: AppLanguage.locale).day().month(.abbreviated))].compactMap { $0 }.joined(separator: " · "))
                        .font(Theme.text(12, .medium)).foregroundStyle(Theme.inkSubtle).lineLimit(1)
                    Text(episode.title).font(Theme.display(20)).tracking(-0.3).foregroundStyle(Theme.ink)
                }
            }
            HStack(spacing: 8) {
                Button { center.play(episode) } label: {
                    Label(center.episode?.key == episode.key && center.isPlaying ? L("Playing") : L("Play") + (episode.duration.map { " · \(Stats.length($0))" } ?? ""),
                          systemImage: "play.fill")
                }
                .buttonStyle(.eks(.primary, block: true))
                upNextButton
                downloadButton
            }
            if let practice {
                Block("Dictated on your computer") {
                    Cells(items: [("\(Int((Double(practice.accuracy) / 10).rounded()))%", "Words right"),
                                  ("\(missed.count)", "Missed"),
                                  (Stats.short(practice.seconds), relativeDay(Date(timeIntervalSince1970: TimeInterval(practice.updatedAt))).capFirst)])
                    if !missed.isEmpty {
                        Button { showMissed = true } label: {
                            RowGroup {
                                Row(title: L(missed.count, "The %lld missed sentence", "The %lld missed sentences"),
                                    subtitle: "The sentences and what you typed",
                                    chevron: true, leading: { IconTile("text.alignleft") }, trailing: { EmptyView() })
                            }
                        }
                        .buttonStyle(.plain)
                        .sheet(isPresented: $showMissed) {
                            NavigationStack { MissedListView(asPage: false, only: missed[0].audioUrl) }
                        }
                    }
                }
            }
            if !episode.summary.isEmpty {
                Block("About this episode") {
                    Text(episode.summary).font(Theme.text(14)).lineSpacing(4).foregroundStyle(Theme.inkSubtle)
                        .lineLimit(expanded ? nil : 8).padding(.horizontal, 4)
                        .onTapGesture { expanded.toggle() }
                }
            }
        }
    }

    /// Adds to Up Next (a check once it's there; a tap then takes it out).
    @ViewBuilder private var upNextButton: some View {
        let queued = center.isQueued(episode)
        Button {
            if queued { center.removeFromQueue(episode.key) } else { ui.addToUpNext(episode, center: center) }
        } label: {
            Image(systemName: queued ? "checkmark" : "text.badge.plus")
        }
        .buttonStyle(.eks(.secondary))
        .disabled(center.episode?.key == episode.key && center.mode == .episode)
        .accessibilityLabel(L(queued ? "In Up Next. Remove" : "Add to Up Next"))
    }

    @ViewBuilder private var downloadButton: some View {
        if let p = center.downloading[episode.key] {
            Button {} label: { Label("\(Int(p * 100))%", systemImage: "arrow.down") }
                .buttonStyle(.eks(.secondary)).disabled(true)
        } else if center.isDownloaded(episode) {
            Menu {
                Button("Remove download", systemImage: "trash", role: .destructive) { center.deleteDownload(episode) }
            } label: {
                Label(sizeText, systemImage: "checkmark").font(Theme.text(15, .medium)).foregroundStyle(Theme.inkSubtle)
                    .padding(.horizontal, 16).frame(height: 50)
                    .background(Theme.surface2, in: Capsule())
            }
            .accessibilityLabel("Downloaded")
        } else {
            Button { center.download(episode) } label: { Image(systemName: "arrow.down.to.line") }
                .buttonStyle(.eks(.secondary))
                .accessibilityLabel("Download")
        }
    }

    private var sizeText: String {
        let bytes = center.downloads().first { $0.key == episode.key }?.fileBytes ?? episode.audioBytes ?? 0
        return bytes > 0 ? ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file) : L("Downloaded")
    }
}

/// Each topic tile has its own colour (design N02), so Discover isn't grey.
enum TopicColor {
    static func gradient(_ genre: Int) -> LinearGradient {
        let pair: (UInt32, UInt32) = switch genre {
        case 1489: (0xFF6B5E, 0xD63A5A)   // News
        case 1533: (0x30B0C7, 0x1F6FD1)   // Science
        case 1321: (0x5E5CE6, 0x3A2FB0)   // Business
        case 1324: (0xFF9F0A, 0xE0610A)   // Society & Culture
        case 1487: (0xA2845E, 0x6D5235)   // History
        case 1512: (0x34C759, 0x1F8F53)   // Health
        case 1318: (0x64748B, 0x334155)   // Technology
        case 1303: (0xFF2D92, 0xBF5AF2)   // Comedy
        default: (0x8E8E93, 0x48484A)
        }
        return LinearGradient(colors: [Color(hex: pair.0), Color(hex: pair.1)], startPoint: .topLeading, endPoint: .bottomTrailing)
    }
}
