import SwiftUI

/// The last seven days of practice on every device, and the streak.
struct WeekBlock: View {
    @Environment(RecordStore.self) private var store
    var body: some View {
        let byDay = Stats.secondsByDay(store.days)
        let days = Stats.lastDays(byDay)
        let peak = max(days.map(\.1).max() ?? 0, 600)
        let streak = Stats.streak(byDay)
        Block("This week", trailing: {
            Text(L(streak, "%lld day streak", "%lld day streak")).font(Theme.text(15)).foregroundStyle(Theme.inkSubtle)
        }) {
            VStack(spacing: 8) {
                HStack(alignment: .bottom, spacing: 8) {
                    ForEach(Array(days.enumerated()), id: \.offset) { i, d in
                        RoundedRectangle(cornerRadius: 3)
                            .fill(d.1 == 0 ? Theme.surface3 : i == days.count - 1 ? Theme.warm : Theme.warm.opacity(0.55))
                            .frame(height: max(4, 72 * CGFloat(d.1) / CGFloat(peak)))
                            .frame(maxWidth: .infinity)
                    }
                }
                .frame(height: 72, alignment: .bottom)
                HStack(spacing: 8) {
                    ForEach(Array(days.enumerated()), id: \.offset) { i, d in
                        Text(d.0.formatted(Date.FormatStyle(locale: AppLanguage.locale).weekday(.narrow))).font(Theme.mono(11))
                            .foregroundStyle(i == days.count - 1 ? Theme.ink : Theme.inkSubtle).frame(maxWidth: .infinity)
                    }
                }
            }
            .card(padding: 16)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(L("This week: %@", days.map { "\($0.0.formatted(Date.FormatStyle(locale: AppLanguage.locale).weekday(.wide))) \(Stats.duration($0.1))" }.joined(separator: ", ")))
        }
    }
}

/// "1 day", "3 days", "2 mo".
func intervalText(_ seconds: Int) -> String {
    let days = Double(seconds) / 86400
    if days < 1 { return L("%lld min", max(1, seconds / 60)) }
    if days < 30 { let d = Int(days.rounded()); return L(d, "%lld day", "%lld days") }
    if days < 365 { return L("%lld mo", Int((days / 30).rounded())) }
    return L("%lld yr", Int((days / 365).rounded()))
}

/// The meaning: the first line large, the rest under it.
struct MeaningBlock: View {
    let word: Word
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(word.firstMeaning.isEmpty ? L("No meaning saved") : word.firstMeaning).font(Theme.text(17)).foregroundStyle(Theme.ink)
            if !word.otherMeanings.isEmpty {
                Text(word.otherMeanings).font(Theme.text(14)).lineSpacing(2).foregroundStyle(Theme.inkSubtle)
            }
        }
    }
}

extension Array {
    subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil }
}

extension Word.Level {
    /// Each level's colour: grey, orange, green, the accent.
    var color: Color {
        switch self {
        case .new: Color(uiColor: .systemGray)
        case .learning: Color(uiColor: .systemOrange)
        case .familiar: Color(uiColor: .systemGreen)
        case .known: Theme.primary
        }
    }
}

