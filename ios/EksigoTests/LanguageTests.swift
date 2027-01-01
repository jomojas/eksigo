import Foundation
import Testing
@testable import Eksigo

/// The language picked in Settings is used at once, for texts in code as well as SwiftUI's own.
@MainActor @Suite(.serialized)
struct LanguageTests {
    @Test func chineseIsUsedOncePicked() {
        defer { AppLanguage.chosen = .system }
        AppLanguage.chosen = .chinese
        #expect(L("Review") == "复习")
        #expect(L(3, "%lld word", "%lld words") == "3 个单词")
        #expect(Stats.duration(200 * 60) == "3 小时 20 分")
        // A show's name has no translation and stays as it is.
        #expect(L("The Daily") == "The Daily")
    }

    @Test func englishStaysEnglishOnAChinesePhone() {
        defer { AppLanguage.chosen = .system }
        AppLanguage.chosen = .english
        #expect(L("Review") == "Review")
        #expect(L(1, "%lld word", "%lld words") == "1 word")
        #expect(L(2, "%lld word", "%lld words") == "2 words")
    }

    /// What the code asks for has a translation in every language.
    @Test func realTalkSpeaksEveryLanguage() {
        defer { AppLanguage.chosen = .system }
        for lang in [AppLanguage.chinese, .japanese, .korean, .french, .spanish] {
            AppLanguage.chosen = lang
            for p in [ChatGPT.Problem.notConnected, .limit, ChatGPT.problem(500, ""), ChatGPT.problem(403, "user_not_eligible")] {
                #expect(L(p.message) != p.message)
            }
            let n = L("Reviewed so far: %lld of %lld sentences", 3, 40)
            #expect(n.contains("3") && n.contains("40"))
        }
    }
}
