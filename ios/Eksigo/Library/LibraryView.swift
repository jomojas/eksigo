import SwiftData
import SwiftUI

/// The Library tab (design A): Up Next, downloads, the missed sentences and history in one group, then the shows you
/// follow as covers.
struct LibraryView: View {
    @Environment(PlaybackCenter.self) private var center
    @Environment(RecordStore.self) private var store
    @Environment(AppUI.self) private var ui
    @Query(sort: \Subscription.subscribedAt) private var subscriptions: [Subscription]
    @AppStorage("librarySort") private var sort = Sort.updated
    private let feeds = FeedCache.shared

    enum Sort: String, CaseIterable {
        case updated, name, followed
        var label: String {
            switch self {
            case .updated: L("Recently updated")
            case .name: L("Name")
            case .followed: L("Recently followed")
            }
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 26) {
                RowGroup {
                    NavigationLink(value: Route.upNext) {
                        Row(title: "Up Next", chevron: true, leading: { IconTile("list.bullet", color: Theme.primary) },
                            trailing: { RowValue(center.queue.isEmpty ? "" : "\(center.queue.count)") })
                    }
                    NavigationLink(value: Route.downloads) {
                        Row(title: "Downloads", chevron: true, leading: { IconTile("arrow.down", color: Color(uiColor: .systemGreen)) },
                            trailing: { RowValue(downloadsText) })
                    }
                    NavigationLink(value: Route.missedList) {
                        Row(title: "Missed sentences", chevron: true, leading: { IconTile("text.alignleft", color: Color(uiColor: .systemOrange)) },
                            trailing: { RowValue(store.missed.isEmpty ? "" : "\(store.missed.count)") })
                    }
                    NavigationLink(value: Route.history) {
                        Row(title: "History", chevron: true, leading: { IconTile("clock") }, trailing: { EmptyView() })
                    }
                }
                .buttonStyle(.plain)

                Block("Shows you follow", trailing: {
                    if subscriptions.count > 1 {
                        Menu {
                            Picker("Sort", selection: $sort) {
                                ForEach(Sort.allCases, id: \.self) { Text($0.label).tag($0) }
                            }
                        } label: {
                            Text(sort.label)
                        }
                        .accessibilityLabel(L("Sort: %@", sort.label))
                    }
                }) {
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 12, alignment: .top), count: 3), spacing: 16) {
                        ForEach(shows) { show in
                            NavigationLink(value: show) { ShowTile(show: show) }.buttonStyle(.plain)
                        }
                        Button { ui.tab = .search } label: {
                            VStack(alignment: .leading, spacing: 6) {
                                Color.clear.aspectRatio(1, contentMode: .fit)
                                    .overlay {
                                        Image(systemName: "magnifyingglass").font(.system(size: 26, weight: .semibold))
                                            .foregroundStyle(Theme.primary)
                                    }
                                    .background(Theme.surface1, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                                Text("Find shows").font(Theme.text(13, .semibold)).foregroundStyle(Theme.primary).lineLimit(2)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                    if subscriptions.isEmpty {
                        Note("Shows you follow come here. Find one in Search.")
                    }
                }
            }
            .padding(.horizontal, 16).padding(.top, 4).padding(.bottom, 24)
            .refreshSpinnerFix()
        }
        .canvas()
        .navigationTitle("Library")
        .toolbarTitleDisplayMode(.inlineLarge)
        .pullToRefresh { await feeds.load(subscriptions.compactMap { URL(string: $0.feedUrl) }, force: true) }
        .task(id: subscriptions.count) { await feeds.load(subscriptions.compactMap { URL(string: $0.feedUrl) }) }
    }

    private var downloadsText: String {
        let n = center.downloads().count
        return n == 0 ? "" : "\(n) · \(center.downloadedText)"
    }

    private var shows: [PodcastShow] {
        let subs: [Subscription]
        switch sort {
        case .followed:
            subs = subscriptions.reversed()
        case .name:
            subs = subscriptions.sorted { ($0.show?.title ?? "").localizedCaseInsensitiveCompare($1.show?.title ?? "") == .orderedAscending }
        case .updated:
            func latest(_ s: Subscription) -> Date {
                URL(string: s.feedUrl).flatMap { feeds.feed($0)?.episodes.compactMap(\.published).max() } ?? .distantPast
            }
            subs = subscriptions.sorted { latest($0) > latest($1) }
        }
        return subs.compactMap(\.show)
    }
}

/// A followed show: its cover filling the column, its name under it.
private struct ShowTile: View {
    let show: PodcastShow

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Color.clear.aspectRatio(1, contentMode: .fit)
                .overlay { GeometryReader { g in Artwork(url: show.artworkUrl, size: g.size.width, radius: 16) } }
            Text(show.title).font(Theme.text(13, .semibold)).foregroundStyle(Theme.ink).lineLimit(2)
                .multilineTextAlignment(.leading)
        }
        .contentShape(Rectangle())
    }
}
