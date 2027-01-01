import Foundation
import Testing
@testable import Eksigo

/// The work on a conversation: written down, reviewed, kept, carried on.
@MainActor
struct TalkStoreTests {
    private let dir = URL.temporaryDirectory.appending(path: "talks-" + UUID().uuidString, directoryHint: .isDirectory)

    /// Answers like ChatGPT, or with what `fails` says for each request in turn.
    private final class Fake {
        var asked: [String] = []
        var leavesOut: Set<Int> = []
        var fails: [Error?] = []
        func answer(_ feature: String, _ question: String) throws -> String {
            asked.append(feature)
            if !fails.isEmpty, let e = fails.removeFirst() { throw e }
            if feature == "real-talk-summary" { return #"{"title": "T", "summary": "S"}"# }
            let n = question.components(separatedBy: "The sentences to mark:\n")[1].split(separator: "\n").compactMap { Int($0.prefix { $0 != "." }) }
            return #"{"sentences": [\#(n.filter { !leavesOut.contains($0) }.map { #"{"n": \#($0)}"# }.joined(separator: ","))]}"#
        }
    }

    private func store(_ fake: Fake, said: String = Array(repeating: "We talked a lot.", count: 40).joined(separator: " "), connected: Bool = true) -> TalkStore {
        let gpt = ChatGPT(connectedForTests: connected)
        return TalkStore(chatGPT: gpt, dir: dir, waits: [0], ask: { f, q, _ in try fake.answer(f, q) }, write: { _, _ in
            said.split(separator: " ").enumerated().map { .init(text: String($1), start: Double($0) * 0.3, end: Double($0) * 0.3 + 0.2) }
        })
    }

    /// As the app leaves it when it is closed while it listens.
    private func recording(_ id: String = "a", at: Date = .now) throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try JSONEncoder().encode(Talk(id: id, startedAt: at)).write(to: dir.appending(path: id + ".json"))
        try Data("sound".utf8).write(to: dir.appending(path: id + ".caf"))
    }

    private func has(_ name: String) -> Bool { FileManager.default.fileExists(atPath: dir.appending(path: name).path) }

    private func settled(_ s: TalkStore) async {
        for _ in 0..<2000 {
            try? await Task.sleep(for: .milliseconds(2))
            if s.working == nil { break }
        }
    }

    @Test func aRecordingBecomesAReviewedArticle() async throws {
        try recording()
        let fake = Fake()
        let s = store(fake)
        var spoken = 0.0
        s.onSpoken = { spoken += $0 }
        s.go()
        await settled(s)
        let t = try #require(s.talk("a"))
        #expect(t.state == .done && t.lines.count == 40 && t.lines.allSatisfy(\.reviewed) && t.title == "T")
        #expect(fake.asked == ["real-talk-lines", "real-talk-lines", "real-talk-summary"])
        #expect(!has("a.caf") && spoken > 40 && spoken < 50)
        #expect(store(Fake()).talk("a") == t)
        s.delete("a")
        #expect(!has("a.json") && s.talks.isEmpty)
    }

    @Test func aLimitKeepsWhatWasDoneAndCarriesOn() async throws {
        try recording()
        let fake = Fake()
        fake.fails = [nil, ChatGPT.Problem.limit]
        let s = store(fake)
        s.go()
        await settled(s)
        #expect(s.talk("a")?.reviewedCount == 30 && s.talk("a")?.problem == ChatGPT.Problem.limit.message && fake.asked.count == 2)
        s.opened()
        await settled(s)
        #expect(s.talk("a")?.state == .done && fake.asked.count == 4)
    }

    @Test func aLostConnectionIsTriedAgain() async throws {
        try recording()
        let fake = Fake()
        fake.fails = [ChatGPT.Problem.failed("x")]
        let s = store(fake)
        s.go()
        await settled(s)
        #expect(s.talk("a")?.state == .done && fake.asked.count == 4)
    }

    @Test func oneLeftOutTwiceIsGivenUp() async throws {
        try recording()
        let fake = Fake()
        fake.leavesOut = [7, 35]
        let s = store(fake)
        s.go()
        await settled(s)
        #expect(s.talk("a")?.state == .done && s.talk("a")?.reviewedCount == 38 && s.talk("a")?.givenUp == [6, 34])
        #expect(fake.asked.count <= 5)
    }

    @Test func anUnreadableAnswerStopsAfterThree() async throws {
        try recording()
        let fake = Fake()
        fake.leavesOut = Set(1...40)
        let s = store(fake)
        s.go()
        await settled(s)
        #expect(s.talk("a")?.problem != nil && fake.asked.count == 3)
        // Opening the app doesn't ask again and again; the learner can.
        s.opened()
        await settled(s)
        #expect(fake.asked.count == 3)
        fake.leavesOut = []
        s.go(again: true)
        await settled(s)
        #expect(s.talk("a")?.state == .done)
    }

    @Test func withoutChatGPTTheTextWaits() async throws {
        try recording()
        let fake = Fake()
        let s = store(fake, connected: false)
        s.go()
        await settled(s)
        #expect(s.talk("a")?.state == .asking && s.talk("a")?.lines.count == 40 && fake.asked.isEmpty && !has("a.caf"))
    }

    @Test func tooLittleEnglishIsNotSent() async throws {
        try recording()
        let fake = Fake()
        let s = store(fake, said: "Yes, hello there.")
        s.go()
        await settled(s)
        #expect(s.talk("a")?.state == .short && fake.asked.isEmpty && !has("a.caf"))
    }

    @Test func aRecordingWithoutItsFileIsFoundAndOneWithoutSoundGoes() throws {
        try recording("a")
        try recording("b")
        try FileManager.default.removeItem(at: dir.appending(path: "a.json"))
        try FileManager.default.removeItem(at: dir.appending(path: "b.caf"))
        let s = store(Fake())
        #expect(s.talks.map(\.id) == ["a"] && s.talk("a")?.state == .writing && !has("b.json"))
    }
}

/// The connection to ChatGPT: what OpenAI sends back is checked.
@MainActor
struct ChatGPTTests {
    private func token(_ claims: [String: Any]) throws -> String {
        "h." + (try JSONSerialization.data(withJSONObject: claims)).base64URL + ".s"
    }

    @Test func anIdentityIsForUsAndNow() throws {
        let good: [String: Any] = ["iss": "https://auth.openai.com", "aud": ["c1"], "nonce": "n", "exp": Date.now.timeIntervalSince1970 + 60, "sub": "u", "email": "a@b.c"]
        #expect(ChatGPT.identity(try token(good), client: "c1", nonce: "n")?.email == "a@b.c")
        for (k, v) in ["iss": "https://evil.example", "aud": "other", "nonce": "m", "exp": 1000, "sub": ""] as [String: Any] {
            #expect(ChatGPT.identity(try token(good.merging([k: v]) { $1 }), client: "c1", nonce: "n") == nil, "\(k)")
        }
        #expect(ChatGPT.identity("nonsense", client: "c1", nonce: "n") == nil)
    }

    @Test func anAnswerIsReadAsItComes() throws {
        var e = ChatGPT.Events()
        for line in ["event: x", #"data: {"type": "response.output_text.delta", "delta": "He"}"#, #"data:{"type":"response.output_text.delta","delta":"llo"}"#, "data: [DONE]"] { try e.take(line) }
        #expect(e.text == "Hello" && !e.done)
        try e.take(#"data: {"type": "response.completed"}"#)
        #expect(e.done)
        #expect(throws: ChatGPT.Problem.limit) {
            try e.take(#"data: {"type": "response.failed", "response": {"error": {"code": "subscription_sharing_v2_usage_limit_exceeded"}}}"#)
        }
        #expect(ChatGPT.problem(401, "token_expired") == .notConnected)
    }

    @Test func aSmallModelIsPicked() {
        let models = { (m: [(String, String)]) in ["models": m.map { ["slug": $0.0, "visibility": $0.1] }] as [String: Any] }
        #expect(ChatGPT.pick(models([("big", "list"), ("x-mini-old", "hide"), ("x-mini", "list")])) == "x-mini")
        #expect(ChatGPT.pick(models([("big", "list")])) == "big")
        #expect(ChatGPT.pick([:]) == nil)
    }

    @Test func theBrowserBringsTheAnswerToThePhoneItself() async throws {
        let c = Callback(state: "s", goTo: "eksigo-chatgpt://done")
        let port = try await c.start()
        defer { c.stop() }
        func get(_ path: String) async throws -> HTTPURLResponse {
            try await URLSession.shared.data(from: URL(string: "http://127.0.0.1:\(port)\(path)")!, delegate: StayHere()).1 as! HTTPURLResponse
        }
        #expect(try await get("/favicon.ico").statusCode == 404)
        #expect(try await get("/auth/callback?code=x&state=wrong").statusCode == 404)
        #expect(c.answer == nil)
        let r = try await get("/auth/callback?code=a%2Bb&state=s&client_id=c1")
        #expect(r.statusCode == 302 && r.value(forHTTPHeaderField: "Location") == "eksigo-chatgpt://done")
        #expect(c.answer == ["code": "a+b", "state": "s", "client_id": "c1"])
    }
}

/// Shows a redirect instead of following it.
nonisolated private final class StayHere: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
                    completionHandler: @escaping @Sendable (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}
