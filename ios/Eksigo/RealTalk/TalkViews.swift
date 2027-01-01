import AuthenticationServices
import SwiftUI

/// The Real Talk tab (DESIGN.md section 2, "Real Talk on the iPhone"): record a conversation, and the ones there are.
struct RealTalkView: View {
    @Environment(TalkStore.self) private var talks
    @Environment(\.openURL) private var openURL
    @State private var starting = false
    @State private var problem: String?
    @State private var noMicrophone = false
    /// The conversation swiped to delete.
    @State private var deleting: String?
    #if DEBUG
    @State private var sampleOpen = UserDefaults.standard.string(forKey: "openTalk")
    #endif

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                if talks.supported == false {
                    VStack(alignment: .leading, spacing: 8) {
                        let old = if #available(iOS 26, *) { false } else { true }
                        Text(L(old ? "Real Talk needs iOS 26" : "Real Talk doesn't work on this iPhone")).font(Theme.display(20)).foregroundStyle(Theme.ink)
                        Text(L(old ? "From iOS 26 on, the iPhone can turn speech into text by itself. Update in the iPhone's Settings › General › Software Update."
                            : "It can't turn English speech into text by itself, which Real Talk needs."))
                            .font(Theme.text(15)).lineSpacing(3).foregroundStyle(Theme.inkSubtle)
                    }
                    .card(padding: 18)
                } else {
                    record
                    if !talks.chatGPT.connected { ConnectChatGPT() }
                }
                if talks.talks.isEmpty {
                    if talks.supported != false { how }
                } else {
                    Block("Your conversations") {
                        RowGroup {
                            ForEach(talks.talks.filter { $0.state != .recording }) { t in
                                Swipeable(actions: [SwipeAction(title: "Delete", symbol: "trash", background: Theme.error) { deleting = t.id }]) {
                                    TalkRow(talk: t)
                                }
                            }
                        }
                    }
                }
            }
            .padding(.horizontal, 16).padding(.top, 4).padding(.bottom, 24)
        }
        .canvas()
        #if DEBUG
        .navigationDestination(item: $sampleOpen) { TalkView(id: $0) }
        #endif
        .navigationTitle("Real Talk")
        .toolbarTitleDisplayMode(.inlineLarge)
        .confirm("Delete this conversation?", isPresented: .init(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), "Delete",
                 message: "Words you added are kept.") { [deleting] in
            if let deleting { talks.delete(deleting) }
        }
        .alert("The microphone is off", isPresented: $noMicrophone) {
            Button("Cancel", role: .cancel) {}
            Button("Settings") { openURL(URL(string: UIApplication.openSettingsURLString)!) }
        } message: {
            Text("Allow it for Eksigo in Settings.")
        }
    }

    private var record: some View {
        VStack(spacing: 14) {
            Button {
                starting = true
                Task {
                    problem = nil
                    do { try await talks.record() } catch TalkRecorder.Refusal.microphone { noMicrophone = true } catch {
                        problem = "The recording couldn't start. Check that no other app is using the microphone."
                    }
                    starting = false
                }
            } label: {
                VStack(spacing: 12) {
                    Image(systemName: "mic.fill").font(.system(size: 34, weight: .semibold)).foregroundStyle(.white)
                        .frame(width: 88, height: 88).background(Theme.primary, in: Circle())
                    Text("Record a conversation").font(Theme.text(18, .semibold)).foregroundStyle(Theme.ink)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(starting)
            .sensoryFeedback(.start, trigger: talks.recorder.id) { $1 != nil }
            Text("Put the phone near you and talk. It keeps listening with the screen off. Let the other person know you're recording.")
                .font(Theme.text(14)).lineSpacing(2).foregroundStyle(Theme.inkSubtle).multilineTextAlignment(.center)
            if let problem { Text(L(problem)).font(Theme.text(14)).foregroundStyle(Theme.error).multilineTextAlignment(.center) }
        }
        .frame(maxWidth: .infinity)
        .card(padding: 20)
    }

    private var how: some View {
        Block("How it works") {
            VStack(alignment: .leading, spacing: 16) {
                step("waveform", "Talk as you normally would", "With a friend, a colleague, or by yourself. Calls can't be recorded: iOS keeps the microphone for the call.")
                step("text.alignleft", "It becomes an article", "Everything you said in English, sentence by sentence. The sound is turned into text on this phone, then deleted.")
                step("checkmark.bubble", "Every sentence is reviewed", "While you're still talking. The most helpful corrections come first: what was wrong, and how a native speaker would say it.")
            }
            .card(padding: 18)
        }
    }

    private func step(_ symbol: String, _ title: String, _ text: String) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: symbol).font(.system(size: 17, weight: .semibold)).foregroundStyle(Theme.primary).frame(width: 26, height: 22)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(L(title)).font(Theme.text(16, .semibold)).foregroundStyle(Theme.ink)
                Text(L(text)).font(Theme.text(14)).lineSpacing(2).foregroundStyle(Theme.inkSubtle)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// What ChatGPT is for, what it gets, and the button that agrees to it: nothing is sent before.
struct ConnectChatGPT: View {
    @Environment(TalkStore.self) private var talks
    @Environment(\.webAuthenticationSession) private var session
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Have every sentence reviewed").font(Theme.text(17, .semibold)).foregroundStyle(Theme.ink)
            Text("Connect your own ChatGPT Plus or Pro. The text of your conversations is then sent to OpenAI, the company behind ChatGPT, which reviews it. The sound never leaves this phone.")
                .font(Theme.text(15)).lineSpacing(3).foregroundStyle(Theme.inkSubtle)
            Button {
                busy = true
                Task {
                    problem = nil
                    do {
                        try await talks.chatGPT.connect(using: session)
                        if talks.chatGPT.connected { talks.go(again: true) }
                    } catch let p as ChatGPT.Problem { problem = p.message } catch {
                        problem = "ChatGPT didn't finish connecting. Try again."
                    }
                    busy = false
                }
            } label: {
                if busy { ProgressView().tint(.white) } else { Text("Continue with ChatGPT") }
            }
            .buttonStyle(.eks(.primary, block: true))
            .disabled(busy)
            if let problem { Text(L(problem)).font(Theme.text(14)).foregroundStyle(Theme.error) }
            Text("This phone needs its own connection, also when the computer has one.").font(Theme.text(13)).foregroundStyle(Theme.inkSubtle)
        }
        .card(padding: 18)
    }
}

private struct TalkRow: View {
    let talk: Talk
    @Environment(TalkStore.self) private var talks

    var body: some View {
        NavigationLink(value: Route.talk(talk.id)) {
            Row(title: talk.title, subtitle: "\(talk.when) · \(state)", chevron: true, leading: { EmptyView() }, trailing: {
                if talks.busy(talk.id) { ProgressView().controlSize(.small) }
            })
        }
        .buttonStyle(.plain)
    }

    private var state: String {
        switch talk.state {
        case .recording, .writing: L(talk.problem == nil ? "Becoming text…" : "Held up: open it to see why")
        case .asking: L(talk.problem == nil && talks.chatGPT.connected ? "Reviewing…" : "Waiting for ChatGPT")
        case .done: L(talk.lines.count, "%lld sentence", "%lld sentences")
        case .short: L("Too little English")
        }
    }
}

extension Talk {
    var when: String {
        startedAt.formatted(Date.FormatStyle(locale: AppLanguage.locale).day().month(.abbreviated).hour().minute())
    }
}

/// While it records, over everything: the time, how loud it is, Pause and Done.
struct RecordingView: View {
    @Environment(TalkStore.self) private var talks
    @State private var discarding = false
    @State private var levels: [Double] = Array(repeating: 0, count: 32)
    @Environment(\.accessibilityReduceMotion) private var still

    var body: some View {
        let r = talks.recorder
        VStack(spacing: 0) {
            HStack {
                Button("Discard") { discarding = true }.font(Theme.text(17)).foregroundStyle(Theme.error).frame(minHeight: 44)
                Spacer()
            }
            Spacer()
            HStack(spacing: 8) {
                Circle().fill(r.paused ? Theme.inkTertiary : Theme.error).frame(width: 10, height: 10)
                Text(L(r.interrupted ? "Paused: another app has the microphone" : r.paused ? "Paused" : "Listening")).font(Theme.text(17, .medium)).foregroundStyle(Theme.inkSubtle)
            }
            .accessibilityElement(children: .combine)
            Text(Stats.clock(r.seconds)).font(Theme.mono(64, .semibold)).foregroundStyle(Theme.ink).padding(.top, 6)
                .lineLimit(1).minimumScaleFactor(0.5)
            HStack(spacing: 4) {
                ForEach(levels.indices, id: \.self) { i in
                    Capsule().fill(r.paused ? Theme.surface3 : Theme.primary).frame(width: 4, height: 6 + 66 * levels[i])
                }
            }
            .frame(height: 76).padding(.top, 20)
            .animation(still ? nil : .linear(duration: 0.1), value: levels)
            .accessibilityHidden(true)
            if r.silent, !r.paused {
                Text("Nothing comes from the microphone. Is it covered, or used by another app?").font(Theme.text(15)).foregroundStyle(Theme.error)
                    .multilineTextAlignment(.center).padding(.top, 16)
            }
            Spacer()
            if let t = talks.current, !t.lines.isEmpty {
                Text("Sentences: \(t.lines.count) · reviewed: \(t.reviewedCount)").font(Theme.text(15, .medium)).foregroundStyle(Theme.inkSubtle)
                    .monospacedDigit().padding(.bottom, 10)
            }
            Text("You can lock the phone: it keeps listening. It stops by itself after 3 hours.").font(Theme.text(14)).foregroundStyle(Theme.inkSubtle)
                .multilineTextAlignment(.center).padding(.bottom, 20)
            HStack(spacing: 12) {
                Button(L(r.paused ? "Resume" : "Pause")) {
                    if r.paused { Task { await r.resume() } } else { r.pause() }
                }
                    .buttonStyle(.eks(.secondary, block: true, height: 56))
                Button("Done") { talks.stop() }.buttonStyle(.eks(.primary, block: true, height: 56))
            }
        }
        .padding(.horizontal, 24).padding(.bottom, 16)
        .canvas()
        .onChange(of: r.seconds) { levels = levels.dropFirst() + [r.level] }
        .confirm("Discard this recording?", isPresented: $discarding, "Discard", message: "Its sound and text are deleted.") { talks.discard() }
    }
}

/// One conversation: how it went, what to say better with the most helpful first, and, folded up, everything the learner
/// said in the order they said it.
struct TalkView: View {
    let id: String
    @Environment(TalkStore.self) private var talks
    @Environment(RecordStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var deleting = false
    @State private var all = false
    @State private var unfolded = false
    /// So many corrections are shown at first, so what comes after them is in reach.
    private static let shown = 20

    var body: some View {
        if let t = talks.talk(id) {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 22) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(t.title).font(Theme.display(28)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                        Text("\(t.when) · \(Stats.length(t.seconds))").font(Theme.text(14)).foregroundStyle(Theme.inkSubtle)
                    }
                    TalkProgress(talk: t)
                    if let f = t.feedback { summary(f, t) }
                    let toLearn = t.toLearn
                    if !toLearn.isEmpty {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("What to say better").font(Theme.display(22)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                            Text("Most helpful first").font(Theme.text(14)).foregroundStyle(Theme.inkSubtle)
                        }
                        ForEach(all ? toLearn : Array(toLearn.prefix(Self.shown))) { l in
                            SentenceReview(line: l, saved: saved(l)) { save(l, t) }
                        }
                        if !all, toLearn.count > Self.shown {
                            Button("Show all \(toLearn.count)") { all = true }.buttonStyle(.eks(.secondary, small: true))
                        }
                    }
                    if let f = t.feedback, !f.habits.isEmpty { habits(f.habits) }
                    if !t.lines.isEmpty { everything(t) }
                    if t.state != .writing {
                        Note("The sound was deleted once it was text. The text stays on this phone.")
                    }
                }
                .padding(.horizontal, 16).padding(.top, 4).padding(.bottom, 24)
            }
            .canvas()
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Delete", systemImage: "trash") { deleting = true }
                }
            }
            .confirm("Delete this conversation?", isPresented: $deleting, "Delete", message: "Words you added are kept.") {
                dismiss()
                talks.delete(id)
            }
        } else {
            Color.clear.canvas()
        }
    }

    /// Folded up: to read it again, or to look up what was said when.
    private func everything(_ t: Talk) -> some View {
        LazyVStack(alignment: .leading, spacing: 14) {
            Button { unfolded.toggle() } label: {
                HStack(spacing: 8) {
                    Text("Everything you said").font(Theme.display(22)).foregroundStyle(Theme.ink)
                    Text("\(t.lines.count)").font(Theme.text(15)).foregroundStyle(Theme.inkSubtle)
                    Spacer()
                    Image(systemName: "chevron.down").font(.system(size: 15, weight: .semibold)).foregroundStyle(Theme.inkSubtle)
                        .rotationEffect(.degrees(unfolded ? 180 : 0))
                }
                .frame(minHeight: 44).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(.isHeader)
            .accessibilityValue(L(unfolded ? "Open" : "Closed"))
            if unfolded {
                ForEach(t.lines) { l in
                    HStack(alignment: .firstTextBaseline, spacing: 10) {
                        Text(Stats.clock(l.at)).font(Theme.mono(13, .regular)).foregroundStyle(Theme.inkSubtle).frame(minWidth: 46, alignment: .leading)
                        Text(SentenceReview.said(l.said)).font(Theme.text(16)).lineSpacing(3).foregroundStyle(Theme.ink).textSelection(.enabled)
                        if l.saidWell {
                            Spacer(minLength: 0)
                            Image(systemName: "checkmark").font(.system(size: 12, weight: .semibold)).foregroundStyle(Theme.success).accessibilityLabel("Said well")
                        }
                    }
                }
            }
        }
    }

    private func summary(_ f: TalkFeedback, _ t: Talk) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(f.summary).font(Theme.text(16)).lineSpacing(3).foregroundStyle(Theme.ink)
            if !f.focus.isEmpty { part("The one thing to work on", f.focus) }
            if !f.sinceLast.isEmpty { part("Since last time", f.sinceLast) }
            let wrong = t.lines.count { !$0.mistakes.isEmpty }
            Text("\(L(t.lines.count, "%lld sentence", "%lld sentences")) · \(L("%lld said well", t.lines.count(where: \.saidWell))) · \(L("%lld with mistakes", wrong))")
                .font(Theme.text(13, .medium)).foregroundStyle(Theme.inkSubtle)
        }
        .textSelection(.enabled)
        .card(padding: 18)
    }

    private func part(_ title: String, _ text: String) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Eyebrow(title)
            Text(text).font(Theme.text(15)).lineSpacing(3).foregroundStyle(Theme.ink)
        }
    }

    private func habits(_ habits: [TalkFeedback.Habit]) -> some View {
        Block("Your habits") {
            RowGroup {
                ForEach(habits, id: \.word) { h in
                    VStack(alignment: .leading, spacing: 5) {
                        Text("“\(h.word)”").font(Theme.text(17, .semibold)).foregroundStyle(Theme.ink)
                            + Text("  " + L(h.opener ? "to start a sentence, %lld times" : "%lld times", h.count)).font(Theme.text(14)).foregroundStyle(Theme.inkSubtle)
                        if !h.alternatives.isEmpty {
                            Text(h.alternatives.joined(separator: " · ")).font(Theme.text(15, .medium)).foregroundStyle(Theme.primary)
                        }
                        if !h.note.isEmpty { Text(h.note).font(Theme.text(14)).lineSpacing(2).foregroundStyle(Theme.inkSubtle) }
                    }
                    .padding(16).frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
    }

    private func saved(_ l: SaidLine) -> Bool {
        store.word(Word.key(l.phrase))?.contexts.contains { $0.sentence == l.better.unmarked } ?? false
    }

    private func save(_ l: SaidLine, _ t: Talk) {
        store.saveSaid(l, of: t)
    }
}

/// What is being done with a conversation, or why it waits.
private struct TalkProgress: View {
    let talk: Talk
    @Environment(TalkStore.self) private var talks

    var body: some View {
        switch talk.state {
        case .recording, .done: EmptyView()
        case .short: Note("You said too little in English to review.")
        case .writing, .asking:
            if let problem = talk.problem, talk.state == .writing || talks.chatGPT.connected {
                VStack(alignment: .leading, spacing: 12) {
                    Text(L(problem)).font(Theme.text(15)).foregroundStyle(Theme.ink)
                    if problem == ChatGPT.Problem.limit.message {
                        Text("The text is kept. The review carries on here when the limit is back.").font(Theme.text(14)).foregroundStyle(Theme.inkSubtle)
                    }
                    Button("Try again") { talks.go(again: true) }.buttonStyle(.eks(.secondary, small: true))
                }
                .card(padding: 16)
            } else if talk.state == .asking, !talks.chatGPT.connected {
                ConnectChatGPT()
            } else {
                VStack(alignment: .leading, spacing: 10) {
                    Text(text).font(Theme.text(15)).foregroundStyle(Theme.inkSubtle)
                    Track(value: done)
                }
                .card(padding: 16)
            }
        }
    }

    private var text: String {
        if talk.state == .writing { return L("Turning what you said into text…") }
        return talk.reviewedCount == 0 ? L("ChatGPT is reviewing every sentence…")
            : L("Reviewed so far: %lld of %lld sentences", talk.reviewedCount, talk.lines.count)
    }

    private var done: Double {
        if talk.state == .writing { return min(1, (talk.heardTo ?? 0) / max(1, talk.seconds)) }
        return Double(talk.reviewedCount) / Double(max(1, talk.lines.count))
    }
}

/// One sentence to learn from, and under it what the AI says about it.
struct SentenceReview: View {
    let line: SaidLine
    var saved = false
    var save: () -> Void = {}

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text(Stats.clock(line.at)).font(Theme.mono(13, .regular)).foregroundStyle(Theme.inkSubtle)
                Text(Self.said(line.said)).font(Theme.text(18)).lineSpacing(4).foregroundStyle(Theme.ink)
            }
            review
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .textSelection(.enabled)
    }

    private var review: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !line.better.isEmpty {
                Text(Self.better(line.better)).font(Theme.text(17)).lineSpacing(3)
            }
            ForEach(Array(line.mistakes.enumerated()), id: \.offset) { _, m in
                Text(Self.mistake(m)).font(Theme.text(14)).lineSpacing(2).foregroundStyle(Theme.inkSubtle)
            }
            if !line.note.isEmpty { Text(line.note).font(Theme.text(14)).lineSpacing(2).foregroundStyle(Theme.inkSubtle) }
            if !line.phrase.isEmpty {
                Button(action: save) {
                    Label { Text(line.phrase).lineLimit(1) } icon: { Image(systemName: saved ? "checkmark" : "plus") }
                        .font(Theme.text(14, .semibold))
                        .foregroundStyle(saved ? Theme.inkSubtle : Theme.primary)
                        .padding(.horizontal, 12).frame(height: 32)
                        .background(saved ? Theme.surface2 : Theme.primarySoft, in: Capsule())
                        .frame(minHeight: 44).contentShape(Rectangle())
                }
                .buttonStyle(.plain).padding(.vertical, -4)
                .disabled(saved)
                .sensoryFeedback(.success, trigger: saved) { $1 }
                .accessibilityLabel(L(saved ? "%@ is in Words" : "Add %@ to Words", line.phrase))
            }
        }
        .padding(.leading, 14)
        .overlay(alignment: .leading) { Capsule().fill(Theme.primary.opacity(0.35)).frame(width: 3) }
    }

    static func said(_ text: String) -> AttributedString {
        text.marks.reduce(into: AttributedString()) { out, part in
            var a = AttributedString(part.0)
            if part.1 {
                a.backgroundColor = Theme.errorFill
                a.underlineStyle = Text.LineStyle(pattern: .solid, color: Theme.error)
            }
            out += a
        }
    }

    private static func better(_ text: String) -> AttributedString {
        text.marks.reduce(into: AttributedString()) { out, part in
            var a = AttributedString(part.0)
            a.foregroundColor = part.1 ? Theme.primary : Theme.ink
            if part.1 { a.font = Theme.text(17, .semibold) }
            out += a
        }
    }

    private static func mistake(_ m: SaidLine.Mistake) -> AttributedString {
        var wrong = AttributedString(m.wrong)
        wrong.strikethroughStyle = .single
        guard !m.right.isEmpty else { return wrong + AttributedString(m.why.isEmpty ? "" : "  " + m.why) }
        var right = AttributedString(m.right)
        right.font = Theme.text(14, .semibold)
        right.foregroundColor = Theme.ink
        return wrong + AttributedString(" → ") + right + AttributedString(m.why.isEmpty ? "" : "  " + m.why)
    }
}

extension RecordStore {
    /// Adds the words of a better sentence worth learning to Words, with that sentence as their example, the AI's
    /// meaning (there is no dictionary on the phone), and what was wrong as the explanation.
    func saveSaid(_ l: SaidLine, of t: Talk) {
        let now = Int(Date.now.timeIntervalSince1970)
        let context: [String: Any] = ["title": "Real Talk", "source": "Real Talk", "idx": l.id, "sentence": l.better.unmarked, "typed": "",
                                      "startMs": 0, "endMs": 0, "sentenceStartMs": 0, "sentenceEndMs": 0, "addedAt": now, "fromAi": true]
        let key = Word.key(l.phrase)
        guard !key.isEmpty else { return }
        if json("word", key) != nil {
            update("word", key) { word in
                if (word["meaning"] as? String ?? "").isEmpty { word["meaning"] = l.meaning ?? "" }
                var all = word["contexts"] as? [[String: Any]] ?? []
                guard !all.contains(where: { $0["sentence"] as? String == l.better.unmarked }) else { return }
                all.append(context)
                word["contexts"] = all
            }
            return
        }
        let why = (l.mistakes.map(\.why) + [l.note]).filter { !$0.isEmpty }.joined(separator: " ")
        put("word", key, ["text": l.phrase, "headword": "", "ipa": "", "meaning": l.meaning ?? "", "note": "", "explanation": why, "card": NSNull(),
                          "dueAt": NSNull(), "level": "new", "addedAt": now, "contexts": [context]])
    }
}
