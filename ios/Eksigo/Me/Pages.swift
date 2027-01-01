import SwiftUI

/// The Words tab (design A): what to practise today on top, then every saved word as a card. A word saved from an
/// episode shows the sentence it was heard in, to play; any other word shows just the word and its meaning.
struct WordsView: View {
    @Environment(RecordStore.self) private var store
    @Environment(ClipPlayer.self) private var clips
    @State private var search = ""
    @State private var filter = "all"
    /// The word swiped to remove.
    @State private var removing: Word?

    var body: some View {
        let now = Int(Date.now.timeIntervalSince1970)
        let words = store.words.sorted { $0.addedAt > $1.addedAt }
        let due = words.filter { $0.level != "new" && ($0.dueAt ?? 0) <= now }
        let shown = (filter == "all" ? words : filter == "due" ? due : words.filter { $0.level == filter })
            .filter { search.isEmpty || $0.text.localizedCaseInsensitiveContains(search) || $0.meaning.localizedCaseInsensitiveContains(search) }
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 14) {
                PracticeBanner(words: words, now: now)
                if !words.isEmpty {
                    HStack(spacing: 8) {
                        Image(systemName: "magnifyingglass").foregroundStyle(Theme.inkSubtle)
                        TextField(L(words.count, "Search %lld word", "Search %lld words"), text: $search)
                            .autocorrectionDisabled().textInputAutocapitalization(.never)
                        if !search.isEmpty {
                            Button { search = "" } label: { Image(systemName: "xmark.circle.fill").foregroundStyle(Theme.inkTertiary) }
                                .buttonStyle(.plain).accessibilityLabel("Clear")
                        }
                    }
                    .font(Theme.text(17))
                    .padding(.horizontal, 12).frame(height: 40)
                    .background(Theme.surface2, in: Capsule())
                    ChipRow(items: [("all", L("All %lld", words.count)), ("due", L("Due %lld", due.count))]
                                + Word.Level.allCases.compactMap { l in
                                    let n = words.filter { $0.level == l.rawValue }.count
                                    return n == 0 ? nil : (l.rawValue, "\(l.label) \(n)")
                                },
                            selection: $filter)
                    if shown.isEmpty {
                        Note("No words here.").padding(.top, 8)
                    }
                    ForEach(shown) { w in
                        Swipeable(actions: [SwipeAction(title: "Remove", symbol: "trash", background: Theme.error) { removing = w }]) {
                            WordCard(word: w, now: now)
                        }
                        .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
                    }
                }
            }
            .padding(.horizontal, 16).padding(.top, 4).padding(.bottom, 24)
        }
        .canvas()
        .navigationTitle("Words")
        .toolbarTitleDisplayMode(.inlineLarge)
        .confirm("Remove this word?", isPresented: .init(get: { removing != nil }, set: { if !$0 { removing = nil } }), "Remove",
                 message: "It's removed on all your devices.") { [removing] in
            if let removing { store.remove("word", removing.key) }
        }
        .task(id: store.words.count) { await clips.prepare(store.words.compactMap(\.episodeContext)) }
        .onDisappear { clips.stop() }
    }
}

/// Today's practice: how many words and how long, and Start; when nothing is due, when the next ones come back.
private struct PracticeBanner: View {
    let words: [Word]
    let now: Int
    @Environment(RecordStore.self) private var store
    @Environment(Account.self) private var account
    @Environment(AppUI.self) private var ui

    var body: some View {
        let today = Int(Calendar.current.startOfDay(for: .now).timeIntervalSince1970)
        let counts = PracticeRules.counts(words: words, reviews: store.reviews, now: now, today: today)
        let session = min(counts.total, PracticeRules.perSession)
        if words.isEmpty {
            VStack(alignment: .leading, spacing: 12) {
                IconTile("laptopcomputer", color: Theme.primary)
                Text(L(account.isSignedIn ? "No words yet" : "Your words come from the computer")).font(Theme.display(20)).foregroundStyle(Theme.ink)
                Text("Save words while you dictate on your computer. They come here with the sentence you heard them in, to practise on the way.")
                    .font(Theme.text(15)).lineSpacing(3).foregroundStyle(Theme.inkSubtle)
                if !account.isSignedIn {
                    NavigationLink(value: Route.account) { Text("Sign in") }.buttonStyle(.eks(.primary, small: true))
                }
            }
            .card(padding: 18)
        } else if session > 0 {
            Button { ui.showReview = true } label: {
                HStack(spacing: 14) {
                    ZStack {
                        RoundedRectangle(cornerRadius: 8, style: .continuous).fill(.white.opacity(0.35))
                            .frame(width: 38, height: 50).rotationEffect(.degrees(8)).offset(x: 3)
                        Text("\(session)").font(Theme.display(18, .heavy)).foregroundStyle(Theme.primary)
                            .frame(width: 38, height: 50)
                            .background(.white, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                    }
                    .frame(width: 54, height: 54)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(L(session, "%lld word to practise", "%lld words to practise")).font(Theme.text(17, .bold))
                        Text(L("About %lld min · swipe through", max(1, Int((Double(session) * 0.3).rounded()))))
                            .font(Theme.text(14)).opacity(0.85)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    Text("Start").font(Theme.text(15, .bold)).foregroundStyle(Theme.primary)
                        .padding(.horizontal, 16).frame(height: 40)
                        .background(.white, in: Capsule())
                }
                .foregroundStyle(.white)
                .padding(16)
                .background(Theme.primary, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
        } else {
            HStack(spacing: 14) {
                Image(systemName: "checkmark").font(.system(size: 18, weight: .bold)).foregroundStyle(Theme.success)
                    .frame(width: 44, height: 44).background(Theme.success.opacity(0.15), in: Circle())
                VStack(alignment: .leading, spacing: 2) {
                    Text("All practised").font(Theme.text(17, .bold)).foregroundStyle(Theme.ink)
                    Text(nextText).font(Theme.text(14)).foregroundStyle(Theme.inkSubtle)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if words.contains(where: { $0.level != "known" }) {
                    Button("Ahead") { ui.reviewAhead = true; ui.showReview = true }
                        .buttonStyle(.eks(.secondary, small: true))
                        .accessibilityLabel("Practise ahead")
                        .accessibilityHint("Practises the words that come back soonest")
                }
            }
            .card(padding: 16)
        }
    }

    private var nextText: String {
        guard let next = words.filter({ $0.level != "new" }).compactMap(\.dueAt).filter({ $0 > now }).min() else {
            return L("Nothing due today.")
        }
        let date = Date(timeIntervalSince1970: TimeInterval(next))
        let n = words.filter { ($0.dueAt ?? 0) > now && Calendar.current.isDate(Date(timeIntervalSince1970: TimeInterval($0.dueAt ?? 0)), inSameDayAs: date) }.count
        if Calendar.current.isDateInTomorrow(date) {
            return L(n, "Nothing due today. The next %lld comes back tomorrow.", "Nothing due today. The next %lld come back tomorrow.")
        }
        // A weekday only says when within the week; further off it reads as this week ("Thursday" for next year).
        if next - now > 6 * 86400 {
            return L(n == 1 ? "Nothing due today. The next %lld comes back in %@." : "Nothing due today. The next %lld come back in %@.",
                     n, intervalText(next - now))
        }
        return L(n == 1 ? "Nothing due today. The next %lld comes back on %@." : "Nothing due today. The next %lld come back on %@.",
                 n, date.formatted(Date.FormatStyle(locale: AppLanguage.locale).weekday(.wide)))
    }
}

/// A saved word: the word, its meaning, when it comes back; the episode's sentence under it when it was saved from
/// one.
private struct WordCard: View {
    let word: Word
    let now: Int
    @Environment(ClipPlayer.self) private var clips

    var body: some View {
        NavigationLink(value: Route.word(word.key)) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(word.text).font(Theme.display(19)).foregroundStyle(Theme.ink).lineLimit(2)
                    Text(word.firstMeaning).font(Theme.text(15)).foregroundStyle(Theme.inkMuted).lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    status
                }
                if let day = addedText(word) {
                    Text(day).font(Theme.text(12)).foregroundStyle(Theme.inkSubtle).lineLimit(1).padding(.top, -5)
                }
                if let c = word.episodeContext {
                    SentenceBand(word: word, context: c)
                }
            }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Theme.surface1, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    @ViewBuilder private var status: some View {
        let due = word.level != "new" && (word.dueAt ?? 0) <= now
        Text(due ? L("Due") : word.level == "new" ? L("New") : dueText(word, now: now))
            .font(Theme.text(12, .semibold)).foregroundStyle(due ? Theme.error : Theme.inkSubtle).lineLimit(1)
            .fixedSize()
    }
}

/// The sentence a word was heard in, the word marked, on a lighter band: a play button when it plays on this phone,
/// and the episode and time under it.
struct SentenceBand: View {
    let word: Word
    let context: WordContext
    var fill: Color = Theme.canvas
    @Environment(ClipPlayer.self) private var clips

    var body: some View {
        let id = "\(context.audioUrl ?? "")|\(context.idx)"
        HStack(alignment: .top, spacing: 10) {
            if clips.canPlay(context) {
                Button { clips.playing == id ? clips.stop() : clips.play(context) } label: {
                    Image(systemName: clips.playing == id ? "stop.fill" : "play.fill").font(.system(size: 12))
                        .foregroundStyle(Theme.primary)
                        .frame(width: 30, height: 30).background(Theme.primarySoft, in: Circle())
                        .frame(width: 44, height: 44).contentShape(Circle())
                }
                .buttonStyle(.plain)
                .padding(-7)
                .accessibilityLabel(L(clips.playing == id ? "Stop" : "Play the sentence"))
            }
            VStack(alignment: .leading, spacing: 4) {
                let parts = PracticeRules.split(context.sentence, word.text)
                Text(MissedWordsText.attributed(parts.map { [("“" + $0[0], false), ($0[1], true), ($0[2] + "”", false)] }
                                                ?? [("“\(context.sentence)”", false)]))
                    .font(Theme.text(15)).lineSpacing(2).multilineTextAlignment(.leading)
                let where_ = [context.title, context.playable ? Stats.clock(Double(context.sentenceStartMs) / 1000) : nil].compactMap { $0 }
                if !where_.isEmpty {
                    Text(where_.joined(separator: " · ")).font(Theme.text(12)).foregroundStyle(Theme.inkSubtle).lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 12).padding(.vertical, 10)
        .background(fill, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    }
}

extension String {
    /// The first letter in capitals, the rest as it is.
    var capFirst: String { prefix(1).uppercased() + dropFirst() }
}

/// "today", "tomorrow", "in 9 days", "in 5 mo", "—" for a new word.
func dueText(_ w: Word, now: Int = Int(Date.now.timeIntervalSince1970)) -> String {
    guard w.level != "new", let due = w.dueAt else { return "—" }
    if due <= now { return L("today") }
    let date = Date(timeIntervalSince1970: TimeInterval(due))
    if Calendar.current.isDateInToday(date) { return L("today") }
    if Calendar.current.isDateInTomorrow(date) { return L("tomorrow") }
    let days = Calendar.current.dateComponents([.day], from: Calendar.current.startOfDay(for: .now), to: Calendar.current.startOfDay(for: date)).day ?? 0
    return days < 60 ? L("in %lld days", days) : days < 365 ? L("in %lld mo", days / 30) : L("in %lld yr", days / 365)
}

/// "Added 1 Jan 2027": the day the word was saved, on this phone or the computer; always with its year.
func addedText(_ w: Word) -> String? {
    guard w.addedAt > 0 else { return nil }
    return L("Added %@", Date(timeIntervalSince1970: TimeInterval(w.addedAt))
        .formatted(Date.FormatStyle(locale: AppLanguage.locale).day().month(.abbreviated).year()))
}

/// A word (design P18): meaning, note, its sentences to play.
struct WordView: View {
    let key: String
    @Environment(RecordStore.self) private var store
    @Environment(ClipPlayer.self) private var clips
    @Environment(\.dismiss) private var dismiss
    @State private var removing = false
    /// Removed from here: the page is closing.
    @State private var removed = false

    var body: some View {
        if let w = store.word(key) {
            let reviews = store.reviews.filter { Word.key($0.word) == key }.count
            Page {
                HStack(spacing: 10) {
                    VStack(alignment: .leading, spacing: 6) {
                        Text(w.text).font(Theme.display(30)).tracking(-0.7).foregroundStyle(Theme.ink)
                        let sub = [w.ipa, w.headword.lowercased() != w.text.lowercased() ? w.headword : ""].filter { !$0.isEmpty }
                        if !sub.isEmpty { Text(sub.joined(separator: " · ")).font(Theme.mono(13)).foregroundStyle(Theme.inkSubtle) }
                        if let day = addedText(w) { Text(day).font(Theme.text(13)).foregroundStyle(Theme.inkSubtle) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    RoundButton(symbol: "speaker.wave.2", label: "Say the word", size: 44) { clips.say(w.text) }
                }
                MeaningBlock(word: w)
                HStack(spacing: 8) {
                    fact(w.level_.label, "Level")
                    fact(dueText(w).capFirst, "Next review")
                    fact("\(reviews)", "Reviews")
                }
                if !w.note.isEmpty {
                    Block("Your note") {
                        Text(w.note).font(Theme.text(15)).foregroundStyle(Theme.inkMuted).card(padding: 14)
                    }
                }
                if !w.explanation.isEmpty {
                    Block("Explained") {
                        Text(w.explanation).font(Theme.text(14)).lineSpacing(3).foregroundStyle(Theme.inkMuted).card(padding: 14)
                    }
                }
                let heard = w.contexts.filter(\.fromEpisode)
                if !heard.isEmpty {
                Block(L(heard.count, "Heard in · %lld sentence", "Heard in · %lld sentences")) {
                    RowGroup {
                        ForEach(heard, id: \.self) { c in
                            let id = "\(c.audioUrl ?? "")|\(c.idx)"
                            HStack(alignment: .top, spacing: 12) {
                                if clips.canPlay(c) {
                                    RoundButton(symbol: clips.playing == id ? "stop.fill" : "play.fill", label: clips.playing == id ? "Stop" : "Play") {
                                        clips.playing == id ? clips.stop() : clips.play(c)
                                    }
                                } else {
                                    Image(systemName: "textformat").foregroundStyle(Theme.inkSubtle).frame(width: 44, height: 44)
                                        .accessibilityLabel("Text only")
                                }
                                VStack(alignment: .leading, spacing: 2) {
                                    let parts = PracticeRules.split(c.sentence, w.text)
                                    Text(MissedWordsText.attributed(parts.map { [("“" + $0[0], false), ($0[1], true), ($0[2] + "”", false)] }
                                                                    ?? [("“\(c.sentence)”", false)]))
                                        .font(Theme.text(15)).lineSpacing(3)
                                    Text([c.title, c.playable ? Stats.clock(Double(c.sentenceStartMs) / 1000) : nil].compactMap { $0 }.joined(separator: " · "))
                                        .font(Theme.text(13)).foregroundStyle(Theme.inkSubtle).lineLimit(1)
                                }
                                .frame(maxWidth: .infinity, alignment: .leading)
                            }
                            .padding(12)
                        }
                    }
                }
                }
            }
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Remove", systemImage: "trash") { removing = true }
                }
            }
            .confirm("Remove this word?", isPresented: $removing, "Remove", message: "It's removed on all your devices.") {
                removed = true
                dismiss()
                store.remove("word", key)
            }
            .task { await clips.prepare(w.contexts) }
            .onDisappear { clips.stop() }
        } else if removed {
            Color.clear.canvas()
        } else {
            Page { Note("This word is no longer in My words.") }
        }
    }

    private func fact(_ value: String, _ label: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(L(value)).font(Theme.display(18)).foregroundStyle(Theme.ink).lineLimit(1).minimumScaleFactor(0.7)
            Text(L(label)).font(Theme.text(13)).foregroundStyle(Theme.inkSubtle)
        }
        .padding(12).frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface1, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
    }
}

/// History (design P19): listening on this phone and dictation on the computer, by day.
struct HistoryView: View {
    @Environment(RecordStore.self) private var store
    @State private var filter = 0

    struct Entry: Identifiable {
        let id: String
        let date: Date
        let title: String
        let detail: String
        let phone: Bool
        let artwork: URL?
        let episode: PodcastEpisode?
    }

    var body: some View {
        let byDay = Stats.secondsByDay(store.days)
        let entries = (filter == 2 ? [] : listens) + (filter == 1 ? [] : dictations)
        let days = Dictionary(grouping: entries) { Calendar.current.startOfDay(for: $0.date) }.sorted { $0.key > $1.key }
        Page(title: "History") {
            Segmented(items: [(0, "All"), (1, "Listened"), (2, "Dictated")], selection: $filter, label: "Show")
            if days.isEmpty {
                Note("What you listen to here and dictate on the computer shows up here, day by day.")
            }
            ForEach(days, id: \.key) { day, items in
                Block(dayTitle(day), trailing: {
                    Text(Stats.duration(byDay[Stats.key(day)] ?? 0)).font(Theme.mono(12)).foregroundStyle(Theme.inkSubtle)
                }) {
                    RowGroup {
                        ForEach(items.sorted { $0.date > $1.date }) { e in
                            let row = Row(title: e.title, subtitle: e.detail,
                                          leading: { Artwork(url: e.artwork, size: 40) },
                                          trailing: {
                                              Image(systemName: e.phone ? "iphone" : "laptopcomputer").foregroundStyle(Theme.inkSubtle)
                                                  .accessibilityLabel(L(e.phone ? "On this phone" : "On the computer"))
                                          })
                            if let ep = e.episode {
                                NavigationLink(value: ep) { row }.buttonStyle(.plain)
                            } else {
                                row
                            }
                        }
                    }
                }
            }
        }
    }

    private var listens: [Entry] {
        store.listens.map { l in
            let date = Date(timeIntervalSince1970: TimeInterval(l.listenedAt) / 1000)
            let detail = l.finished || (l.durationS > 0 && l.positionS / l.durationS > 0.97)
                ? L("Listened · all %@", Stats.length(l.durationS))
                : l.durationS > 0 ? L("Listened · %lld of %lld min", Int(l.positionS / 60), Int((l.durationS / 60).rounded())) : L("Listened")
            return Entry(id: "l" + l.audioUrl, date: date, title: l.episode, detail: "\(detail) · \(date.formatted(Date.FormatStyle(date: .omitted, time: .shortened, locale: AppLanguage.locale)))",
                         phone: true, artwork: l.artworkUrl.flatMap(URL.init(string:)), episode: l.ref.episodeValue)
        }
    }

    private var dictations: [Entry] {
        store.practices.map { p in
            let date = Date(timeIntervalSince1970: TimeInterval(p.updatedAt))
            var parts = [L("Dictated"), p.answered >= p.sentences ? L(p.sentences, "%lld sentence", "%lld sentences") : L("%lld of %lld sentences", p.answered, p.sentences)]
            if p.answered > 0 { parts.append("\(Int((Double(p.accuracy) / 10).rounded()))%") }
            parts.append(Stats.duration(p.seconds))
            return Entry(id: "p\(p.audioUrl)|\(p.startedAt)", date: date, title: p.episode, detail: parts.joined(separator: " · "),
                         phone: false, artwork: p.artworkUrl.flatMap(URL.init(string:)), episode: p.ref.episodeValue)
        }
    }

    private func dayTitle(_ d: Date) -> String {
        if Calendar.current.isDateInToday(d) { return L("Today") }
        if Calendar.current.isDateInYesterday(d) { return L("Yesterday") }
        return d.formatted(Date.FormatStyle(locale: AppLanguage.locale).weekday(.wide).day().month(.abbreviated))
    }
}

/// Progress (design P20): streak, time per week, accuracy in dictation, words by level.
struct ProgressPage: View {
    @Environment(RecordStore.self) private var store

    var body: some View {
        let byDay = Stats.secondsByDay(store.days)
        let weeks = Stats.weeks(byDay)
        let peak = max(weeks.max() ?? 0, 1800)
        let total = byDay.values.reduce(0, +)
        let finished = store.practices.filter { $0.answered > 0 }.sorted { $0.updatedAt < $1.updatedAt }.suffix(8)
        Page(title: "Progress") {
            Cells(items: [(L(Stats.streak(byDay), "%lld day", "%lld days"), L("Streak · best %lld", Stats.bestStreak(byDay))),
                          (Stats.short(total), "Practised in all")])
            Block("Time per week", trailing: {
                Text("\(Stats.duration(weeks.last ?? 0)) this week").font(Theme.mono(12)).foregroundStyle(Theme.inkSubtle)
            }) {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(alignment: .bottom, spacing: 8) {
                        ForEach(Array(weeks.enumerated()), id: \.offset) { i, s in
                            RoundedRectangle(cornerRadius: 3).fill(i == weeks.count - 1 ? Theme.ink : Theme.inkMuted)
                                .frame(height: max(4, 90 * CGFloat(s) / CGFloat(peak))).frame(maxWidth: .infinity)
                        }
                    }
                    .frame(height: 90, alignment: .bottom)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel("Time per week for 8 weeks: \(weeks.map(Stats.duration).joined(separator: ", "))")
                    let week = thisWeekByKind()
                    HStack(spacing: 14) {
                        Text("Dictation \(Stats.duration(week["dictation"] ?? 0))")
                        Text("Listening \(Stats.duration(week["listening"] ?? 0))")
                        Text("Words \(Stats.duration(week["words"] ?? 0))")
                    }
                    .font(Theme.text(12)).foregroundStyle(Theme.inkSubtle).lineLimit(1).minimumScaleFactor(0.8)
                }
                .card()
            }
            if !finished.isEmpty {
                Block("Words right in dictation", trailing: {
                    Text("\(Int((Double(finished.last!.accuracy) / 10).rounded()))% last").font(Theme.mono(12)).foregroundStyle(Theme.inkSubtle)
                }) {
                    AccuracyLine(values: finished.map { Double($0.accuracy) / 10 }).frame(height: 76).card(padding: 14)
                }
            }
            Block("Words by level") {
                let counts = Word.Level.allCases.map { l in store.words.filter { $0.level == l.rawValue }.count }
                VStack(spacing: 10) {
                    GeometryReader { g in
                        let sum = max(counts.reduce(0, +), 1)
                        let fills = [Theme.hairlineStrong, Theme.inkTertiary, Theme.inkMuted, Theme.ink]
                        let gaps = CGFloat(counts.filter { $0 > 0 }.count - 1) * 2
                        HStack(spacing: 2) {
                            ForEach(Array(counts.enumerated()), id: \.offset) { i, n in
                                if n > 0 { Rectangle().fill(fills[i]).frame(width: max(2, (g.size.width - gaps) * CGFloat(n) / CGFloat(sum))) }
                            }
                        }
                        .clipShape(Capsule())
                    }
                    .frame(height: 10)
                    HStack {
                        ForEach(Array(Word.Level.allCases.enumerated()), id: \.offset) { i, l in
                            Text("\(l.label) \(counts[i])")
                            if i < 3 { Spacer() }
                        }
                    }
                    .font(Theme.text(12)).foregroundStyle(Theme.inkSubtle)
                }
                .card()
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(Word.Level.allCases.enumerated().map { "\(counts[$0.offset]) \($0.element.label)" }.joined(separator: ", "))
            }
        }
    }

    private func thisWeekByKind() -> [String: Int] {
        var out: [String: Int] = [:]
        for kind in ["dictation", "listening", "words"] {
            out[kind] = Stats.thisWeek(Stats.secondsByDay(store.days, kind: kind))
        }
        return out
    }
}

/// Accuracy over the last sessions: one line, the last point marked.
struct AccuracyLine: View {
    let values: [Double]
    var body: some View {
        GeometryReader { g in
            let lo = max(0, (values.min() ?? 0) - 5), hi = min(100, (values.max() ?? 100) + 5)
            let span = max(hi - lo, 1)
            let pts = values.enumerated().map { i, v in
                CGPoint(x: values.count == 1 ? g.size.width / 2 : 6 + (g.size.width - 12) * CGFloat(i) / CGFloat(values.count - 1),
                        y: (g.size.height - 6) - (g.size.height - 12) * CGFloat((v - lo) / span))
            }
            ZStack {
                Path { p in p.move(to: CGPoint(x: 0, y: g.size.height - 1)); p.addLine(to: CGPoint(x: g.size.width, y: g.size.height - 1)) }
                    .stroke(Theme.hairline, lineWidth: 1)
                Path { p in p.addLines(pts) }.stroke(Theme.inkMuted, style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))
                if let last = pts.last {
                    Circle().fill(Theme.ink).frame(width: 8, height: 8).overlay(Circle().stroke(Theme.surface1, lineWidth: 2)).position(last)
                }
            }
        }
        .accessibilityElement()
        .accessibilityLabel("Accuracy over \(values.count) sessions, from \(Int(values.first ?? 0))% to \(Int(values.last ?? 0))%")
    }
}

/// Settings (design P21).
struct SettingsView: View {
    @Environment(AppSettings.self) private var settings
    @Environment(TalkStore.self) private var talks
    @Environment(PlaybackCenter.self) private var center

    var body: some View {
        @Bindable var s = settings
        Page(title: "Settings") {
            Block("Playback") {
                RowGroup {
                    pickerRow("Speed", selection: $s.speed, options: AppSettings.speeds.map { ($0, $0.speedText) })
                    pickerRow("Skip back", selection: $s.skipBack, options: [10.0, 15, 30].map { ($0, L("%lld s", Int($0))) })
                    pickerRow("Skip forward", selection: $s.skipForward, options: [15.0, 30, 45].map { ($0, L("%lld s", Int($0))) })
                }
            }
            Block("Downloads") {
                RowGroup {
                    NavigationLink(value: Route.downloads) {
                        Row(title: "Downloaded", subtitle: { let n = center.downloads().count; return L(n, "%lld episode", "%lld episodes") }(), chevron: true, leading: { EmptyView() }, trailing: {
                            RowValue(center.downloadedText)
                        })
                    }
                    .buttonStyle(.plain)
                }
            }
            if talks.chatGPT.connected {
                Block("Real Talk") {
                    RowGroup {
                        Row("ChatGPT", subtitle: talks.chatGPT.email ?? L("Connected")) {
                            Button("Disconnect") { Task { await talks.chatGPT.disconnect() } }.buttonStyle(.eks(.secondary, small: true))
                        }
                    }
                    Note("Reviews what you say in Real Talk. It gets the text, never the sound.")
                }
            }
            Block("General") {
                RowGroup {
                    pickerRow("Language", selection: $s.language, options: AppLanguage.allCases.map { ($0, $0.label) })
                    pickerRow("Appearance", selection: $s.appearance, options: AppSettings.Appearance.allCases.map { ($0, $0.label) })
                }
            }
            Block("About Eksigo") {
                RowGroup {
                    Row("Version") { RowValue(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "") }
                    webRow("Privacy policy", "privacy")
                    webRow("Terms of use", "terms")
                    webRow("Help and contact", "support")
                }
            }
        }
    }

    /// A page on eksigo.com, opened in Safari.
    private func webRow(_ title: String, _ page: String) -> some View {
        Link(destination: URL(string: "https://eksigo.com/\(page).html")!) {
            Row(title, chevron: true)
        }
        .buttonStyle(.plain)
    }

    private func pickerRow<V: Hashable>(_ title: String, selection: Binding<V>, options: [(V, String)]) -> some View {
        Menu {
            Picker(L(title), selection: selection) {
                ForEach(options, id: \.0) { Text($0.1).tag($0.0) }
            }
        } label: {
            Row(title, chevron: true) { RowValue(options.first { $0.0 == selection.wrappedValue }?.1 ?? "") }
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(L(title)), \(options.first { $0.0 == selection.wrappedValue }?.1 ?? "")")
    }
}

/// Episodes downloaded on this phone; swipe to remove.
struct DownloadsView: View {
    @Environment(PlaybackCenter.self) private var center
    @State private var version = 0

    var body: some View {
        let items = center.downloads()
        List {
            if items.isEmpty {
                Text("Nothing downloaded. Download an episode from its page or the player to listen without a connection.")
                    .font(Theme.text(14)).foregroundStyle(Theme.inkSubtle).listRowBackground(Theme.surface1)
            }
            ForEach(items, id: \.key) { r in
                if let e = r.episode {
                    NavigationLink(value: e) {
                        HStack(spacing: 12) {
                            Artwork(episode: e, size: 40)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(e.title).font(Theme.text(15, .medium)).foregroundStyle(Theme.ink).lineLimit(1)
                                Text([e.showTitle, r.fileBytes.map { ByteCountFormatter.string(fromByteCount: $0, countStyle: .file) }].compactMap { $0 }.joined(separator: " · "))
                                    .font(Theme.text(13)).foregroundStyle(Theme.inkSubtle).lineLimit(1)
                            }
                        }
                    }
                    .listRowBackground(Theme.surface1)
                    .swipeActions {
                        Button("Remove", role: .destructive) {
                            center.deleteDownload(e)
                            version += 1
                        }
                    }
                }
            }
        }
        .id(version)
        .scrollContentBackground(.hidden)
        .canvas()
        .navigationTitle("Downloads")
        .navigationBarTitleDisplayMode(.inline)
    }
}
