import SwiftUI

/// Word practice (design A): one word per card, in a stack. A tap turns the card to its meaning; swipe right (or ✓)
/// when you knew it, left (or ✕) to see it again soon. A word saved from an episode shows that sentence on the card
/// and plays it; any other word is just the word.
struct PracticeView: View {
    @Environment(RecordStore.self) private var store
    @Environment(ClipPlayer.self) private var clips
    @Environment(AppUI.self) private var ui
    @Environment(\.dismiss) private var dismiss

    @State private var queue: [PracticeRules.Item] = []
    @State private var pos = 0
    @State private var flipped = false
    @State private var drag: CGFloat = 0
    @State private var flying = false
    @State private var shownAt = Date.now
    @State private var loaded = false
    /// The sentences' files are checked: until then the cards wait, so each knows whether its sentence plays here.
    @State private var ready = false
    @State private var done = false
    /// Each word's first answer in this session: true when it was known (a second try doesn't change it).
    @State private var results: [String: Bool] = [:]
    @State private var againCount: [String: Int] = [:]
    /// Checking the sentences' files; stopped when the practice closes, so no sentence starts after it.
    @State private var preparing: Task<Void, Never>?

    private static let maxAgain = 2
    /// How far a card goes before it counts as swiped.
    private static let threshold: CGFloat = 100

    var body: some View {
        VStack(spacing: 0) {
            header
            if done {
                DoneCard(knew: results.values.filter { $0 }.count, again: results.values.filter { !$0 }.count,
                         more: more, practiseMore: restart, close: { dismiss() })
                    .padding(.horizontal, 24).padding(.top, 40)
                Spacer()
            } else if ready, let item = queue[safe: pos] {
                stack(item).padding(.horizontal, 24).padding(.top, 24).padding(.bottom, 20)
                controls(item)
            } else if loaded && queue.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Nothing to practise now").font(Theme.display(24)).foregroundStyle(Theme.ink)
                    Text("Words come back here when they're due.").font(Theme.text(16)).foregroundStyle(Theme.inkSubtle)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(24)
                Spacer()
            } else {
                Spacer()
                ProgressView().frame(maxWidth: .infinity)
                Spacer()
            }
        }
        .background(Color(uiColor: .systemGroupedBackground).ignoresSafeArea())
        .sensoryFeedback(.impact(weight: .light), trigger: pos)
        .onAppear(perform: load)
        .onDisappear {
            preparing?.cancel()
            preparing = nil
            clips.stop()
        }
    }

    // MARK: Pieces

    private var header: some View {
        HStack(spacing: 12) {
            GlassCircleButton(symbol: "xmark", label: "Stop practising", action: end)
            Track(value: queue.isEmpty ? 0 : Double(done ? queue.count : pos) / Double(queue.count), height: 6)
            if !queue.isEmpty {
                Text("\(min(pos + 1, queue.count)) / \(queue.count)").font(Theme.mono(15, .semibold)).foregroundStyle(Theme.inkMuted)
                    .accessibilityLabel(L("%lld of %lld", min(pos + 1, queue.count), queue.count))
            }
            if !done, let item = queue[safe: pos] {
                Menu {
                    Button("I know this word", systemImage: "checkmark.seal") { know(item) }
                    Button("End the practice", systemImage: "xmark") { end() }
                } label: {
                    Image(systemName: "ellipsis").font(.system(size: 18, weight: .semibold)).foregroundStyle(Theme.ink)
                        .frame(width: 44, height: 44)
                }
                .accessibilityLabel("More")
            }
        }
        .padding(.horizontal, 16).padding(.top, 8)
    }

    private func stack(_ item: PracticeRules.Item) -> some View {
        let left = queue.count - pos - 1
        return ZStack {
            // The next cards peek out under this one.
            if left >= 2 {
                RoundedRectangle(cornerRadius: 30, style: .continuous).fill(Theme.surface3)
                    .padding(.horizontal, 24).offset(y: 28)
            }
            if left >= 1 {
                RoundedRectangle(cornerRadius: 30, style: .continuous).fill(Theme.surface2)
                    .padding(.horizontal, 12).offset(y: 14)
            }
            WordFace(item: item, flipped: flipped, drag: drag, threshold: Self.threshold)
                .id(item.id)
                .offset(x: drag, y: abs(drag) / 14)
                .rotationEffect(.degrees(Double(drag / 22)))
                .gesture(
                    DragGesture(minimumDistance: 12)
                        .onChanged { v in if !flying { drag = v.translation.width } }
                        .onEnded { v in
                            guard !flying else { return }
                            let x = v.predictedEndTranslation.width
                            if abs(drag) > Self.threshold || abs(x) > Self.threshold * 2.2 {
                                swipe(knew: (abs(drag) > Self.threshold ? drag : x) > 0)
                            } else {
                                withAnimation(.spring(duration: 0.3, bounce: 0.35)) { drag = 0 }
                            }
                        }
                )
                .onTapGesture { flip() }
                .accessibilityAddTraits(.isButton)
                .accessibilityHint(flipped ? "" : L("Shows the meaning"))
                .accessibilityAction(named: L("Got it")) { swipe(knew: true) }
                .accessibilityAction(named: L("Again")) { swipe(knew: false) }
        }
        .padding(.bottom, 28)
    }

    private func controls(_ item: PracticeRules.Item) -> some View {
        VStack(spacing: 14) {
            HStack(spacing: 22) {
                Button { swipe(knew: false) } label: {
                    Image(systemName: "xmark").font(.system(size: 24, weight: .bold)).foregroundStyle(Theme.error)
                        .frame(width: 68, height: 68)
                        .background { Circle().fill(Theme.surfaceCard).shadow(color: .black.opacity(0.08), radius: 9, y: 6) }
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Again: show it soon")
                Button(L(flipped ? "Hide meaning" : "Show meaning")) { flip() }
                    .buttonStyle(.eks(.inverse, block: true, height: 52))
                    .frame(width: 180)
                Button { swipe(knew: true) } label: {
                    Image(systemName: "checkmark").font(.system(size: 24, weight: .bold)).foregroundStyle(Theme.success)
                        .frame(width: 68, height: 68)
                        .background { Circle().fill(Theme.surfaceCard).shadow(color: .black.opacity(0.08), radius: 9, y: 6) }
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Got it")
            }
            Text("Swipe right if you knew it, left to see it again").font(Theme.text(13)).foregroundStyle(Theme.inkSubtle)
                .multilineTextAlignment(.center)
        }
        .padding(.horizontal, 16).padding(.bottom, 16)
        .disabled(flying)
    }

    // MARK: Flow

    private func load() {
        guard !loaded else { return }
        var rng = SystemRandomNumberGenerator()
        let now = Int(Date.now.timeIntervalSince1970)
        queue = PracticeRules.queue(words: store.words, reviews: store.reviews, now: now,
                                    today: Int(Calendar.current.startOfDay(for: .now).timeIntervalSince1970), random: &rng)
        if queue.isEmpty && ui.reviewAhead { queue = PracticeRules.ahead(words: store.words, now: now, random: &rng) }
        ui.reviewAhead = false
        loaded = true
        preparing?.cancel()
        preparing = Task {
            // Whether each sentence plays here decides its card, so the files are checked before the first one.
            await clips.prepare(queue.map(\.context))
            guard !Task.isCancelled else { return }
            preparing = nil
            for i in queue.indices { queue[i].heard = clips.canPlay(queue[i].context) }
            ready = true
            cardShown()
        }
    }

    /// Words still due after this session.
    private var more: Bool {
        PracticeRules.counts(words: store.words, reviews: store.reviews, now: Int(Date.now.timeIntervalSince1970),
                             today: Int(Calendar.current.startOfDay(for: .now).timeIntervalSince1970)).total > 0
    }

    private func restart() {
        queue = []
        pos = 0
        results = [:]
        againCount = [:]
        done = false
        ready = false
        loaded = false
        load()
    }

    private func cardShown() {
        shownAt = .now
        flipped = false
        if let item = queue[safe: pos], item.heard, item.context.fromEpisode { clips.play(item.context) }
    }

    private func flip() {
        guard !flying else { return }
        withAnimation(.snappy(duration: 0.25)) { flipped.toggle() }
    }

    /// The card flies off to one side, then the answer is saved and the next card comes up.
    private func swipe(knew: Bool) {
        guard !flying, let item = queue[safe: pos] else { return }
        flying = true
        clips.stop()
        withAnimation(.easeIn(duration: 0.22)) { drag = knew ? 700 : -700 } completion: {
            answer(item, knew: knew)
            var t = Transaction()
            t.disablesAnimations = true
            withTransaction(t) {
                drag = 0
                flying = false
            }
        }
    }

    private func answer(_ item: PracticeRules.Item, knew: Bool) {
        store.grade(item, grade: knew ? 3 : 1, mode: "recall", correct: nil, typed: "",
                    seconds: Int(Date.now.timeIntervalSince(shownAt)))
        if results[item.word.key] == nil { results[item.word.key] = knew }
        if !knew, againCount[item.word.key, default: 0] < Self.maxAgain {
            // Once more at the end of this session, as the word is now.
            againCount[item.word.key, default: 0] += 1
            var again = item
            if let w = store.word(item.word.key) {
                var rng = SystemRandomNumberGenerator()
                again = PracticeRules.item(w, all: store.words, now: Int(Date.now.timeIntervalSince1970), random: &rng)
                again.heard = clips.canPlay(again.context)
            }
            queue.append(again)
        }
        advance()
    }

    private func know(_ item: PracticeRules.Item) {
        clips.stop()
        store.know(item)
        results[item.word.key] = true
        advance()
    }

    private func advance() {
        if pos + 1 >= queue.count {
            store.flush()
            pos = queue.count
            done = true
        } else {
            pos += 1
            cardShown()
        }
    }

    private func end() {
        clips.stop()
        store.flush()
        if results.isEmpty { dismiss() } else { done = true }
    }
}

/// One card: where the word is from, the word and how it sounds, the episode's sentence if it was saved from one, and
/// the meaning once turned. Stamps show which way a drag will count.
private struct WordFace: View {
    let item: PracticeRules.Item
    let flipped: Bool
    let drag: CGFloat
    let threshold: CGFloat
    @Environment(ClipPlayer.self) private var clips

    var body: some View {
        let word = item.word
        VStack(spacing: 16) {
            if !source.isEmpty {
                Text(source).font(Theme.text(13, .semibold)).foregroundStyle(Theme.inkSubtle).lineLimit(1)
                    .padding(.horizontal, 70)
            }
            VStack(spacing: 8) {
                Text(word.text).font(Theme.display(40, .heavy)).tracking(-1).foregroundStyle(Theme.ink)
                    .multilineTextAlignment(.center).lineLimit(3).minimumScaleFactor(0.5)
                HStack(spacing: 8) {
                    if !word.ipa.isEmpty {
                        Text(word.ipa).font(Theme.text(16)).foregroundStyle(Theme.inkSubtle)
                            .accessibilityLabel(L("Pronunciation %@", word.ipa))
                    }
                    RoundButton(symbol: "speaker.wave.2.fill", label: "Say the word", size: 36) { clips.say(word.text) }
                }
            }
            .frame(maxHeight: .infinity)
            if item.context.fromEpisode {
                SentenceBand(word: word, context: item.context, fill: Color(uiColor: .systemGroupedBackground))
            }
            VStack(spacing: 4) {
                if flipped {
                    Text(word.firstMeaning.isEmpty ? L("No meaning saved") : word.firstMeaning)
                        .font(Theme.text(20, .bold)).foregroundStyle(Theme.ink)
                    if !word.otherMeanings.isEmpty {
                        Text(word.otherMeanings).font(Theme.text(14)).foregroundStyle(Theme.inkSubtle).lineLimit(3)
                    }
                    if !word.note.isEmpty {
                        Text(word.note).font(Theme.text(14)).foregroundStyle(Theme.inkMuted).lineLimit(2)
                    }
                } else {
                    Text("Tap the card to see the meaning").font(Theme.text(15)).foregroundStyle(Theme.inkSubtle)
                }
            }
            .multilineTextAlignment(.center)
            .frame(maxWidth: .infinity, minHeight: 64)
            .padding(.top, 14)
            .overlay(alignment: .top) { Rectangle().fill(Theme.hairline).frame(height: 0.5) }
            .transition(.opacity)
        }
        .padding(22)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background {
            // The shadow on the card's shape only, not on every line of text in it.
            RoundedRectangle(cornerRadius: 30, style: .continuous).fill(Theme.surfaceCard)
                .shadow(color: .black.opacity(0.08), radius: 15, y: 10)
        }
        .overlay(alignment: .topLeading) {
            Stamp(text: "GOT IT", color: Theme.success, angle: -10).opacity(Double(max(0, min(1, drag / threshold))))
                .padding(20)
        }
        .overlay(alignment: .topTrailing) {
            Stamp(text: "AGAIN", color: Theme.error, angle: 10).opacity(Double(max(0, min(1, -drag / threshold))))
                .padding(20)
        }
        .contentShape(RoundedRectangle(cornerRadius: 30, style: .continuous))
    }

    /// The show it was heard on (the episode is under the sentence), else when it was saved.
    private var source: String {
        if item.context.fromEpisode, let s = item.context.source, !s.isEmpty, s != "podcast", s != item.context.title { return s }
        if item.context.fromEpisode { return "" }
        if item.word.addedAt > 0 {
            return L("saved on %@", Date(timeIntervalSince1970: TimeInterval(item.word.addedAt))
                .formatted(Date.FormatStyle(locale: AppLanguage.locale).day().month(.abbreviated))).capFirst
        }
        return ""
    }
}

private struct Stamp: View {
    let text: String
    let color: Color
    let angle: Double

    var body: some View {
        Text(L(text)).font(Theme.text(16, .heavy)).tracking(0.5).foregroundStyle(color)
            .padding(.horizontal, 12).padding(.vertical, 6)
            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(color, lineWidth: 2.5))
            .rotationEffect(.degrees(angle))
            .accessibilityHidden(true)
    }
}

/// The end of a practice: how many were known, how many come back soon.
private struct DoneCard: View {
    let knew: Int
    let again: Int
    let more: Bool
    var practiseMore: () -> Void
    var close: () -> Void

    var body: some View {
        VStack(spacing: 12) {
            Image(systemName: "checkmark").font(.system(size: 26, weight: .bold)).foregroundStyle(Theme.success)
                .frame(width: 64, height: 64).background(Theme.success.opacity(0.15), in: Circle())
            Text("Done for now").font(Theme.display(26, .heavy)).tracking(-0.5).foregroundStyle(Theme.ink)
            Text(again == 0 ? L(knew, "You knew %lld word.", "You knew all %lld words.")
                            : L("You knew %lld. %lld will come back soon.", knew, again))
                .font(Theme.text(16)).foregroundStyle(Theme.inkMuted).multilineTextAlignment(.center)
            HStack(spacing: 10) {
                if more {
                    Button("Practise more", action: practiseMore).buttonStyle(.eks(.secondary))
                }
                Button("Back to Words", action: close).buttonStyle(.eks(.primary))
            }
            .padding(.top, 8)
        }
        .padding(.horizontal, 24).padding(.vertical, 32)
        .frame(maxWidth: .infinity)
        .background(Theme.surfaceCard, in: RoundedRectangle(cornerRadius: 30, style: .continuous))
    }
}
