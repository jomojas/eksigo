import AuthenticationServices
import CryptoKit
import Foundation
import Network
import SwiftUI
import UIKit

/// The learner's own ChatGPT plan, used from this phone (DESIGN.md section 6): OpenAI's *Sign in with ChatGPT* with plan
/// usage, for open-source apps that run on the user's own device. The same as on the computer
/// (desktop/src-tauri/src/ai.rs), but a connection of its own: every device signs in by itself and its tokens never
/// leave it. OpenAI's page comes in the system's browser sheet and sends its answer to 127.0.0.1, where the app
/// itself listens; Eksigo's server has no part in it.
@Observable
final class ChatGPT {
    enum Problem: Error, Equatable {
        /// Connect (again).
        case notConnected
        /// The plan's limit, or the one set for Eksigo, is used up.
        case limit
        case failed(String)

        /// In English; translated where it is shown.
        var message: String {
            switch self {
            case .notConnected: "Connect ChatGPT again."
            case .limit: "ChatGPT's limit is used up for now."
            case .failed(let m): m
            }
        }
    }

    /// What is remembered besides the tokens.
    private struct Saved: Codable {
        /// This install, for OpenAI: stable and opaque.
        var host = "urn:uuid:" + UUID().uuidString.lowercased()
        /// OpenAI's registration of this install, kept after disconnecting.
        var client: String?
        var subject: String?
        var email: String?
        /// The model in use, until it goes away.
        var model: String?
        /// Models that refused the reasoning setting.
        var noReasoning: [String] = []
    }

    private struct Tokens: Codable {
        var access: String
        var refresh: String?
        var expiresAt: Date
    }

    private(set) var connected = false
    var email: String? { saved.email }

    private var saved: Saved {
        didSet { UserDefaults.standard.set(try? JSONEncoder().encode(saved), forKey: Self.key) }
    }
    @ObservationIgnored private var tokens: Tokens?
    @ObservationIgnored private var refreshing: Task<String, Error>?

    private static let key = "chatgpt"
    private static let service = "com.eksigo.app.chatgpt"
    private static let issuer = "https://auth.openai.com"
    private static let resource = "https://api.openai.com/v1"
    private static let scopes = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct"
    private static let planScope = "chatgpt.tokens.use.direct"
    /// Where our own answer to the browser sends it, which closes the sheet.
    private static let scheme = "eksigo-chatgpt"
    private static let noPlan = "ChatGPT didn't let Eksigo use this account. Free ChatGPT accounts don't work: it needs ChatGPT Plus or Pro."

    init() {
        saved = UserDefaults.standard.data(forKey: Self.key).flatMap { try? JSONDecoder().decode(Saved.self, from: $0) } ?? Saved()
        // Written once, so the ID stays the same from the first launch on.
        UserDefaults.standard.set(try? JSONEncoder().encode(saved), forKey: Self.key)
        loadTokens()
        #if DEBUG
        if UserDefaults.standard.bool(forKey: "sample"), !UserDefaults.standard.bool(forKey: "noTalks") { connected = true }
        #endif
    }

    #if DEBUG
    init(connectedForTests: Bool) {
        saved = Saved()
        connected = connectedForTests
    }
    #endif

    /// Also when the phone wasn't unlocked yet at launch.
    func loadTokens() {
        // After the app was deleted and installed again the Keychain still has the old ones, but not whose they are.
        guard tokens == nil, saved.subject != nil else { return }
        tokens = Keychain.read(Self.service).flatMap { try? JSONDecoder().decode(Tokens.self, from: Data($0.utf8)) }
        if tokens != nil { connected = true }
    }

    private func keep(_ t: Tokens?) {
        tokens = t
        connected = t != nil
        Keychain.write(Self.service, t.flatMap { try? JSONEncoder().encode($0) }.map { String(decoding: $0, as: UTF8.self) })
    }

    // MARK: Connecting

    func connect(using session: WebAuthenticationSession) async throws {
        let config = try await discovery()
        let state = Self.random(24), nonce = Self.random(24), verifier = Self.random(48)
        let callback = Callback(state: state, goTo: "\(Self.scheme)://done")
        let port = try await callback.start()
        defer { callback.stop() }
        let redirect = "http://127.0.0.1:\(port)/auth/callback"
        var url = URLComponents(url: config.authorization, resolvingAgainstBaseURL: false)!
        url.queryItems = [
            .init(name: "client_id", value: saved.client ?? "dynamic_agent_client"), .init(name: "response_type", value: "code"),
            .init(name: "redirect_uri", value: redirect), .init(name: "scope", value: Self.scopes),
            .init(name: "resource", value: Self.resource), .init(name: "state", value: state), .init(name: "nonce", value: nonce),
            .init(name: "code_challenge_method", value: "S256"),
            .init(name: "code_challenge", value: Data(SHA256.hash(data: Data(verifier.utf8))).base64URL),
            .init(name: "ext_agent_host_id", value: saved.host),
        ] + (saved.client == nil ? [.init(name: "agent_name_hint", value: "Eksigo")] : [])
        // Looking for a sign-in code in another app shouldn't put this one to sleep at once.
        let awake = Awake("Connecting ChatGPT")
        defer { awake.end() }
        do {
            _ = try await session.authenticate(using: url.url!, callbackURLScheme: Self.scheme)
        } catch let e as ASWebAuthenticationSessionError where e.code == .canceledLogin {
            // Closed by hand after the answer had come: it counts.
            guard callback.answer != nil else { return }
        }
        guard let answer = callback.answer else { throw Problem.failed("ChatGPT didn't finish connecting. Try again.") }
        if let e = answer["error"] {
            if e == "access_denied" { return }
            throw Problem.failed("ChatGPT didn't finish connecting. Try again.")
        }
        let registeredBefore = saved.client != nil
        guard let code = answer["code"], let client = answer["client_id"] ?? saved.client, client != "dynamic_agent_client",
              client.count <= 200, client.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_" || $0 == "-") }) else {
            throw Problem.failed("ChatGPT didn't finish connecting. Try again.")
        }
        // Kept before the code is traded, so a retry doesn't register another app.
        saved.client = client
        let data: [String: Any]
        do {
            data = try await token(["grant_type": "authorization_code", "client_id": client, "code": code, "code_verifier": verifier,
                                    "redirect_uri": redirect, "resource": Self.resource], config)
        } catch let r as Refused {
            // A registration belongs to the account that made it: forgotten, so another account can be tried next.
            if r.code == "invalid_grant", !registeredBefore { saved.client = nil }
            throw Problem.failed(r.code == "invalid_grant" ? Self.noPlan : "ChatGPT didn't finish connecting. Try again.")
        }
        guard (data["scope"] as? String ?? "").split(separator: " ").contains(Substring(Self.planScope)) else { throw Problem.failed(Self.noPlan) }
        guard let id = (data["id_token"] as? String).flatMap({ Self.identity($0, client: client, nonce: nonce) }), let t = Self.tokens(data, old: nil) else {
            throw Problem.failed("ChatGPT didn't finish connecting. Try again.")
        }
        refreshing?.cancel()
        if saved.subject != id.subject { saved.model = nil }
        saved.subject = id.subject
        saved.email = id.email
        keep(t)
    }

    /// Ends the connection here, and at OpenAI when it can be reached.
    func disconnect() async {
        let (refresh, client) = (tokens?.refresh, saved.client)
        refreshing?.cancel()
        keep(nil)
        (saved.subject, saved.email, saved.model) = (nil, nil, nil)
        guard let refresh, let client, let revoke = try? await discovery().revocation else { return }
        _ = try? await URLSession.shared.data(for: Self.form(revoke, ["token": refresh, "token_type_hint": "refresh_token", "client_id": client]))
    }

    /// What the ID token says, checked: it came straight from OpenAI over TLS (OpenID Connect 3.1.3.7), so its
    /// signature isn't checked again here, but who it is from, whom it is for, the nonce and the expiry are.
    static func identity(_ token: String, client: String, nonce: String, now: Date = .now) -> (subject: String, email: String?)? {
        let parts = token.split(separator: ".")
        guard parts.count == 3, let data = Data(base64URL: String(parts[1])),
              let c = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else { return nil }
        let audience = (c["aud"] as? [String]) ?? (c["aud"] as? String).map { [$0] } ?? []
        guard c["iss"] as? String == issuer, audience.contains(client), c["nonce"] as? String == nonce,
              let expires = (c["exp"] as? NSNumber)?.doubleValue, expires > now.timeIntervalSince1970 - 300,
              let subject = c["sub"] as? String, !subject.isEmpty else { return nil }
        return (subject, c["email"] as? String)
    }

    private static func tokens(_ data: [String: Any], old: String?) -> Tokens? {
        guard let access = data["access_token"] as? String, !access.isEmpty, let life = (data["expires_in"] as? NSNumber)?.doubleValue, life > 0 else { return nil }
        let refresh = (data["refresh_token"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? old
        return Tokens(access: access, refresh: refresh, expiresAt: .now + life)
    }

    private static func random(_ bytes: Int) -> String {
        Data((0..<bytes).map { _ in UInt8.random(in: 0...255) }).base64URL
    }

    // MARK: Talking to OpenAI's sign-in

    private struct Discovery {
        let authorization, token: URL
        let revocation: URL?
    }

    @ObservationIgnored private var known: Discovery?

    private func discovery() async throws -> Discovery {
        if let known { return known }
        struct File: Decodable { let issuer, authorization_endpoint, token_endpoint: String; let revocation_endpoint: String? }
        var request = URLRequest(url: URL(string: Self.issuer + "/.well-known/openid-configuration")!)
        request.timeoutInterval = 15
        guard let (data, _) = try? await URLSession.shared.data(for: request) else { throw Self.offline }
        func ours(_ s: String?) -> URL? { s.flatMap { $0.hasPrefix(Self.issuer + "/") ? URL(string: $0) : nil } }
        guard let f = try? JSONDecoder().decode(File.self, from: data), f.issuer == Self.issuer,
              let a = ours(f.authorization_endpoint), let t = ours(f.token_endpoint) else { throw Self.offline }
        let d = Discovery(authorization: a, token: t, revocation: ours(f.revocation_endpoint))
        known = d
        return d
    }

    private static let offline = Problem.failed("Couldn't reach ChatGPT. Check the connection and try again.")

    /// The answer broke off: it may have counted towards the plan already.
    static let broke = Problem.failed("The connection to ChatGPT broke. Try again.")

    /// An error answer from OpenAI, by its code.
    private struct Refused: Error { let status: Int; let code: String }

    private static func form(_ url: URL, _ fields: [String: String]) -> URLRequest {
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 30
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        var c = URLComponents()
        c.queryItems = fields.map { .init(name: $0.key, value: $0.value) }
        request.httpBody = Data((c.percentEncodedQuery ?? "").replacing("+", with: "%2B").utf8)
        return request
    }

    private func token(_ fields: [String: String], _ d: Discovery) async throws -> [String: Any] {
        guard let (data, response) = try? await URLSession.shared.data(for: Self.form(d.token, fields)) else { throw Self.offline }
        let body = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard 200..<300 ~= status else { throw Refused(status: status, code: Self.errorCode(body)) }
        return body
    }

    /// The code in an error body: OAuth puts it in `error`, the API in `error.code`.
    static func errorCode(_ body: [String: Any]) -> String {
        var d = body
        while let inner = (d["error"] as? [String: Any]) ?? (d["detail"] as? [String: Any]) { d = inner }
        return (d["error"] as? String) ?? (d["code"] as? String) ?? "api_error"
    }

    private static let ended: Set<String> = ["invalid_grant", "invalid_refresh_token", "token_expired", "refresh_token_expired", "refresh_token_invalidated",
                                             "refresh_token_reused", "invalid_client"]

    /// The session of this token has ended, so the page offers to connect again. Not when another one began meanwhile.
    private func over(_ access: String) {
        if tokens?.access == access { keep(nil) }
    }

    /// A working access token. Refreshes are one at a time: each one replaces the refresh token.
    private func access(fresh: Bool = false) async throws -> String {
        loadTokens()
        guard let t = tokens else { throw Problem.notConnected }
        if !fresh, t.expiresAt > .now + 60 { return t.access }
        if let refreshing { return try await refreshing.value }
        guard let refresh = t.refresh, let client = saved.client else {
            over(t.access)
            throw Problem.notConnected
        }
        let subject = saved.subject
        let task = Task { () throws -> String in
            let data: [String: Any]
            do {
                data = try await token(["grant_type": "refresh_token", "client_id": client, "refresh_token": refresh, "resource": Self.resource], discovery())
            } catch let r as Refused where r.status == 401 || Self.ended.contains(r.code) {
                if saved.subject == subject, tokens?.refresh == refresh { keep(nil) }
                throw Problem.notConnected
            } catch is Refused {
                throw Self.offline
            }
            // Disconnected, or another account connected, meanwhile.
            guard saved.subject == subject, tokens?.refresh == refresh else { throw Problem.notConnected }
            guard let new = Self.tokens(data, old: refresh) else { throw Self.offline }
            keep(new)
            return new.access
        }
        refreshing = task
        defer { refreshing = nil }
        return try await task.value
    }

    // MARK: Asking

    /// Asks one question and gives the whole answer.
    func ask(_ instructions: String, _ question: String) async throws -> String {
        var fresh = false
        var newModel = false
        while true {
            let token = try await access(fresh: fresh)
            let model: String
            do { model = try await self.model(token) } catch Problem.notConnected {
                if !fresh { fresh = true; continue }
                over(token)
                throw Problem.notConnected
            }
            let reasoning = !saved.noReasoning.contains(model)
            var body: [String: Any] = ["model": model, "instructions": instructions, "input": [["role": "user", "content": question]], "store": false, "stream": true]
            if reasoning { body["reasoning"] = ["effort": "low"] }
            var request = URLRequest(url: URL(string: Self.resource + "/responses")!)
            request.httpMethod = "POST"
            request.timeoutInterval = 120
            request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.setValue("text/event-stream", forHTTPHeaderField: "Accept")
            request.httpBody = try JSONSerialization.data(withJSONObject: body)
            try Task.checkCancellation()  // deleted meanwhile
            guard let (bytes, response) = try? await URLSession.shared.bytes(for: request) else { throw Self.offline }
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            guard 200..<300 ~= status else {
                var data = Data()
                do { for try await b in bytes.prefix(64 * 1024) { data.append(b) } } catch {}
                let code = Self.errorCode((try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:])
                if status == 401, !fresh { fresh = true; continue }
                if status == 400, reasoning { saved.noReasoning.append(model); continue }
                if code == "model_not_found", !newModel { newModel = true; saved.model = nil; continue }
                let p = Self.problem(status, code)
                if p == .notConnected { over(token) }
                throw p
            }
            var answer = Events()
            do {
                for try await line in bytes.lines where !answer.done { try answer.take(line) }
            } catch let p as Problem {
                if p == .notConnected { over(token) }
                throw p
            } catch {
                throw Self.broke
            }
            guard answer.done else { throw Self.broke }
            return answer.text
        }
    }

    /// The Responses API's event stream: the text as it comes, until `response.completed`.
    struct Events {
        private(set) var text = ""
        private(set) var done = false

        mutating func take(_ line: String) throws {
            guard line.hasPrefix("data:"), let e = (try? JSONSerialization.jsonObject(with: Data(line.dropFirst(5).utf8))) as? [String: Any] else { return }
            switch e["type"] as? String {
            case "response.output_text.delta": text += e["delta"] as? String ?? ""
            case "response.completed": done = true
            case "error": throw ChatGPT.partway(ChatGPT.errorCode(e))
            case "response.failed": throw ChatGPT.partway(ChatGPT.errorCode(e["response"] as? [String: Any] ?? [:]))
            case "response.incomplete": throw ChatGPT.broke
            default: break
            }
        }
    }

    /// It failed after the answer had begun: unless it says why, the same as one that broke off.
    private static func partway(_ code: String) -> Problem {
        let p = problem(200, code)
        return p == busy ? broke : p
    }

    private static let busy = Problem.failed("ChatGPT is busy. Try again in a moment.")

    static func problem(_ status: Int, _ code: String) -> Problem {
        var c = Substring(code)
        for p in ["subscription_sharing_v2_", "subscription_sharing_"] where c.hasPrefix(p) { c = c.dropFirst(p.count) }
        if c == "usage_limit_exceeded" { return .limit }
        if c == "user_not_eligible" { return .failed(noPlan) }
        if ended.contains(code) || code == "invalid_token" || code == "invalid_api_key" || status == 401 { return .notConnected }
        return busy
    }

    /// A small model of the plan's, which answers sooner and uses less of the limit.
    private func model(_ token: String) async throws -> String {
        if let m = saved.model { return m }
        var request = URLRequest(url: URL(string: Self.resource + "/models")!)
        request.timeoutInterval = 20
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        guard let (data, response) = try? await URLSession.shared.data(for: request) else { throw Self.offline }
        let body = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard 200..<300 ~= status else { throw Self.problem(status, Self.errorCode(body)) }
        guard let m = Self.pick(body) else { throw Problem.failed(Self.noPlan) }
        saved.model = m
        return m
    }

    static func pick(_ body: [String: Any]) -> String? {
        let all = (body["models"] as? [[String: Any]] ?? []).filter { $0["visibility"] as? String == "list" }.compactMap { $0["slug"] as? String }
        return all.first { $0.contains("mini") } ?? all.first { $0.contains("nano") } ?? all.first
    }
}

/// Listens on 127.0.0.1 for OpenAI's answer, which the browser sheet brings, and sends the browser on to the app.
final class Callback {
    private let state: String
    private let goTo: String
    private var listener: NWListener?
    private var port: NWEndpoint.Port = .any
    private var watching: NSObjectProtocol?
    private(set) var answer: [String: String]?

    init(state: String, goTo: String) {
        self.state = state
        self.goTo = goTo
    }

    func start() async throws -> UInt16 {
        try await listen()
        // iOS can take the socket away while the app sleeps (the learner fetched a code from their mail): open the
        // same port again on the way back.
        watching = NotificationCenter.default.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.answer == nil else { return }
                Task { try? await self.listen() }
            }
        }
        return port.rawValue
    }

    func stop() {
        listener?.cancel()
        listener = nil
        if let watching { NotificationCenter.default.removeObserver(watching) }
        watching = nil
    }

    private func listen() async throws {
        listener?.cancel()
        let parameters = NWParameters.tcp
        parameters.allowLocalEndpointReuse = true
        parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: port)
        let l = try NWListener(using: parameters)
        listener = l
        l.newConnectionHandler = { [weak self] c in
            MainActor.assumeIsolated { self?.serve(c) }
        }
        try await withCheckedThrowingContinuation { (ready: CheckedContinuation<Void, Error>) in
            // Told once: later changes of state don't matter here.
            nonisolated(unsafe) var told = false
            l.stateUpdateHandler = { s in
                MainActor.assumeIsolated {
                    guard !told else { return }
                    switch s {
                    case .ready: told = true; ready.resume()
                    case .failed(let e): told = true; ready.resume(throwing: e)
                    case .cancelled: told = true; ready.resume(throwing: CancellationError())
                    default: break
                    }
                }
            }
            l.start(queue: .main)
        }
        if let p = l.port { port = p }
    }

    private func serve(_ c: NWConnection) {
        c.start(queue: .main)
        read(c, Data())
    }

    private func read(_ c: NWConnection, _ had: Data) {
        c.receive(minimumIncompleteLength: 1, maximumLength: 16 * 1024) { [weak self] data, _, ended, error in
            MainActor.assumeIsolated {
                guard let self else { return c.cancel() }
                let all = had + (data ?? Data())
                if let line = String(decoding: all, as: UTF8.self).split(separator: "\r\n", maxSplits: 1, omittingEmptySubsequences: false).first, all.contains(10) {
                    self.respond(c, Self.query(String(line)))
                } else if ended || error != nil || all.count > 16 * 1024 {
                    c.cancel()
                } else {
                    self.read(c, all)
                }
            }
        }
    }

    /// The fields of "GET /auth/callback?… HTTP/1.1"; nil for anything else.
    static func query(_ line: String) -> [String: String]? {
        let parts = line.split(separator: " ")
        guard parts.count >= 2, parts[0] == "GET", var url = URLComponents(string: String(parts[1])), url.path == "/auth/callback" else { return nil }
        // A plain + is a space here; a real one comes as %2B.
        url.percentEncodedQuery = url.percentEncodedQuery?.replacing("+", with: "%20")
        return Dictionary((url.queryItems ?? []).map { ($0.name, $0.value ?? "") }) { a, _ in a }
    }

    private func respond(_ c: NWConnection, _ q: [String: String]?) {
        let head: String
        if let q, q["state"] == state {
            if answer == nil { answer = q }
            head = "HTTP/1.1 302 Found\r\nLocation: \(goTo)"
        } else {
            head = "HTTP/1.1 404 Not Found"
        }
        c.send(content: Data("\(head)\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".utf8), completion: .contentProcessed { _ in c.cancel() })
    }
}

/// Keeps the app awake for the half minute iOS gives it after it is left.
final class Awake {
    private var id = UIBackgroundTaskIdentifier.invalid

    init(_ name: String) {
        id = UIApplication.shared.beginBackgroundTask(withName: name) { [weak self] in
            MainActor.assumeIsolated { self?.end() }
        }
    }

    func end() {
        guard id != .invalid else { return }
        UIApplication.shared.endBackgroundTask(id)
        id = .invalid
    }
}

extension Data {
    nonisolated init?(base64URL s: String) {
        let plain = s.replacing("-", with: "+").replacing("_", with: "/")
        self.init(base64Encoded: plain + String(repeating: "=", count: (4 - plain.count % 4) % 4))
    }
}
