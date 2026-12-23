import Foundation

/// The Firestore project behind my-hub, where the phone files the Reels it was handed, over the REST API: no SDK, a
/// job that runs a few seconds an hour has no use for a socket held open.
enum Firestore {
    /// Not a secret — an anonymous session can read nothing without the rules allowing it, and
    /// the rules gate on being signed in. The API key is the part that is worth keeping out of
    /// a public repo, so it lives in the Keychain.
    static let projectID = "auto-mail-bot-3b170"

    static var documents: URL {
        URL(string: "https://firestore.googleapis.com/v1/projects/\(projectID)"
            + "/databases/(default)/documents")!
    }

    /// The Firebase Web API key, from the login Keychain:
    ///
    ///     security add-generic-password -s com.mr.fleet -a firebase-api-key -w <key>
    ///
    /// Same reasoning as every other secret this job reads: it runs from a LaunchAgent,
    /// which inherits almost no environment, so an exported variable works under `swift run`
    /// and silently stops working after a login. The environment is still honoured as an
    /// override, because it is the only thing a one-off `swift run` can set.
    static let apiKey: String? = {
        if let env = ProcessInfo.processInfo.environment["REELS_FIREBASE_API_KEY"],
           !env.isEmpty {
            return env
        }
        guard let key = keychain("firebase-api-key") else {
            NSLog("reels-check: no firebase-api-key in the Keychain, the saved Reels cannot be read")
            return nil
        }
        return key
    }()

    /// The owner account this Mac signs in as, when there is one.
    ///
    /// A Firebase web API key is not a secret — Google ships it in every web and mobile client
    /// and says so — so rules that only ask for *somebody* signed in are rules that let anyone
    /// who has seen the key read everything. The account is what makes them mean "him".
    ///
    /// Nil until the credentials are in the Keychain, and the sign-in falls back to anonymous
    /// then, so this Mac keeps working through the half of the migration where the rules have
    /// not been tightened yet.
    static var owner: (email: String, password: String)? {
        guard let email = keychain("firebase-owner-email"),
              let password = keychain("firebase-owner") else { return nil }
        return (email, password)
    }

    /// One login-Keychain item, by account name under the `com.mr.fleet` service (Fleet's, the app gone since; the todo and mail scripts read it too).
    static func keychain(_ account: String) -> String? {
        output(of: "/usr/bin/security", ["find-generic-password", "-s", "com.mr.fleet", "-a", account, "-w"])
    }

    /// What a command prints, trimmed. Nil when it fails or prints nothing.
    static func output(of executable: String, _ arguments: [String]) -> String? {
        let task = Process()
        task.executableURL = URL(fileURLWithPath: executable)
        task.arguments = arguments
        let pipe = Pipe()
        task.standardOutput = pipe
        task.standardError = FileHandle.nullDevice
        guard (try? task.run()) != nil else { return nil }
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        task.waitUntilExit()
        guard task.terminationStatus == 0 else { return nil }
        let value = String(data: data, encoding: .utf8)?
            .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return value.isEmpty ? nil : value
    }

    enum Failure: LocalizedError {
        case noKey
        case http(status: Int, body: String)
        case budget

        var errorDescription: String? {
            switch self {
            case .noKey:
                return "No Firebase key in the Keychain"
            case .budget:
                return "This Mac's share of the day's reads is spent, back at 09:00"
            case .http(429, _):
                return "daily read quota exhausted, resets at 09:00"
            case .http(let status, let body):
                return "HTTP \(status): \(body.prefix(200))"
            }
        }
    }

    /// One whole collection, small enough that paging and server-side filtering would both be
    /// more machinery than the data deserves: `mail` holds a dozen documents and `todos` a
    /// couple of dozen. Everything is filtered on this side, which also sidesteps needing a
    /// composite index for every ordering wanted.
    static func collection(_ name: String, pageSize: Int = 300) async throws -> [Document] {
        guard spent() < dailyReads else { throw Failure.budget }
        // One read before one per document: see `Stamp`.
        let live = await Stamps.shared.current()
        if let kept = kept(name), stands(keptCount(name), against: live?.sure == true ? live?.counts[name] ?? 0 : nil) {
            try? FileManager.default.setAttributes([.modificationDate: Date()],
                                                   ofItemAtPath: store.appending(path: name + ".json").path)
            return kept
        }
        var request = URLRequest(url: Firestore.documents
            .appending(path: name)
            .appending(queryItems: [URLQueryItem(name: "pageSize", value: String(pageSize))]))
        request.setValue("Bearer \(try await FirestoreAuth.shared.token())",
                         forHTTPHeaderField: "Authorization")
        let page = try await send(request)
        let documents = try JSONDecoder().decode(Page.self, from: page).documents
        room()
        try? page.write(to: store.appending(path: name + ".json"), options: .atomic)
        // The count as it stood before the read: a write that lands during it is read again.
        if let live {
            try? String(live.counts[name] ?? 0)
                .write(to: store.appending(path: name + ".count"), atomically: true, encoding: .utf8)
        }
        // A read is billed a document, and an empty answer one.
        spend(max(1, documents.count))
        return documents
    }

    // MARK: - The stamp

    /// `settings/stamp`: a count per collection, and every writer adds one to it with each
    /// write — `patch`, `create` and `delete` below, my-hub's engines, the todo skill, and the
    /// phone from the release that sets `phone`. One document then says whether a kept copy
    /// still stands, where reading the collection again says it at a read per document.
    struct Stamp {
        let counts: [String: Int]
        /// Whether every writer counts. The phone is the last to learn, and until a release of
        /// it has written once, a count that has not moved proves nothing.
        let sure: Bool

        init(_ doc: Document?) {
            counts = (doc?.fields ?? [:]).compactMapValues { $0.integerValue.flatMap(Int.init) }
            sure = doc?.bool("phone") ?? false
        }
    }

    /// How long a kept copy may stand on the count alone. A writer that does not count (the
    /// Toudou widget, a script run by hand) is seen at the next read, and this is how far off
    /// that read can be.
    static let uncounted: TimeInterval = 6 * 3600

    /// Whether a copy read when the count was `kept.count` still stands now that it is `live`:
    /// nil for a count that could not be read, or that not every writer keeps.
    static func stands(_ kept: (count: Int, read: Date)?, against live: Int?, now: Date = Date()) -> Bool {
        guard let kept, let live else { return false }
        return kept.count == live && now.timeIntervalSince(kept.read) < uncounted
    }

    /// The count a kept copy was read under, and when: the file is written by a read of
    /// Firestore and by nothing else.
    static func keptCount(_ name: String) -> (count: Int, read: Date)? {
        let file = store.appending(path: name + ".count")
        guard let count = (try? String(contentsOf: file, encoding: .utf8)).flatMap(Int.init),
              let read = (try? FileManager.default.attributesOfItem(atPath: file.path))?[.modificationDate] as? Date
        else { return nil }
        return (count, read)
    }

    static func readStamp() async -> Stamp? {
        guard spent() < dailyReads, let token = try? await FirestoreAuth.shared.token() else { return nil }
        var request = URLRequest(url: documents.appending(path: "settings/stamp"))
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        do {
            let doc = try await send(request, decoding: Document.self)
            spend(1)
            return Stamp(doc)
        } catch Failure.http(status: 404, body: _) {
            spend(1)
            return Stamp(nil)
        } catch {
            return nil
        }
    }

    /// One more write in a collection, said where every reader looks first.
    private static func count(_ collection: String) {
        // This Mac's own copy does not hold the write either, whatever becomes of the count.
        try? FileManager.default.removeItem(at: store.appending(path: collection + ".count"))
        Task {
            do {
                var request = URLRequest(url: URL(string: documents.absoluteString + ":commit")!)
                request.httpMethod = "POST"
                request.setValue("Bearer \(try await FirestoreAuth.shared.token())",
                                 forHTTPHeaderField: "Authorization")
                request.setValue("application/json", forHTTPHeaderField: "Content-Type")
                // The mask names `fleet` alone, so the other counts are left as they are.
                request.httpBody = try JSONSerialization.data(withJSONObject: ["writes": [[
                    "update": ["name": "projects/\(projectID)/databases/(default)/documents/settings/stamp",
                               "fields": ["fleet": ["booleanValue": true]]],
                    "updateMask": ["fieldPaths": ["fleet"]],
                    "updateTransforms": [["fieldPath": collection, "increment": ["integerValue": "1"]]],
                ]]])
                _ = try await send(request)
            } catch {
                NSLog("reels-check: \(collection) written and not counted — \(error.localizedDescription)")
            }
        }
    }

    // MARK: - The day's reads

    /// What this Mac lets itself read in one of Firestore's days, in documents, of the 50k the
    /// project is given. The rest is the phone's: on 2026-10-12 this Mac had spent all of it
    /// before 16:00 — some sixty loads of four whole collections, half of them renders and
    /// benches — and nothing anywhere could read a todo until the day turned.
    static let dailyReads = 35_000

    /// Where the last read of each collection is kept, and the day's count beside them.
    static let store = URL(fileURLWithPath: NSHomeDirectory()).appending(path: ".local/state/reels-check")

    /// The last read of a collection.
    static func kept(_ name: String) -> [Document]? {
        guard let page = try? Data(contentsOf: store.appending(path: name + ".json")) else { return nil }
        return (try? JSONDecoder().decode(Page.self, from: page))?.documents
    }

    /// Firestore's day, which turns at midnight in California — 09:00 in Paris.
    static func quotaDay(_ now: Date = Date()) -> String {
        let day = DateFormatter()
        day.locale = Locale(identifier: "en_US_POSIX")
        day.timeZone = TimeZone(identifier: "America/Los_Angeles")
        day.dateFormat = "yyyy-MM-dd"
        return day.string(from: now)
    }

    /// Documents read so far in Firestore's day, by this job.
    static func spent(_ now: Date = Date()) -> Int {
        let parts = (try? String(contentsOf: store.appending(path: "reads"), encoding: .utf8))?
            .split(whereSeparator: \.isWhitespace) ?? []
        return parts.count == 2 && parts[0] == quotaDay(now) ? Int(parts[1]) ?? 0 : 0
    }

    // ponytail: read, add, write. Two processes reading in the same instant lose one of the
    // two counts; a lock, the day more than the app and the Reels job read.
    static func spend(_ documents: Int, _ now: Date = Date()) {
        room()
        try? "\(quotaDay(now)) \(spent(now) + documents)"
            .write(to: store.appending(path: "reads"), atomically: true, encoding: .utf8)
    }

    /// The mail and the todos in the clear: nobody else's to read.
    private static func room() {
        try? FileManager.default.createDirectory(at: store, withIntermediateDirectories: true,
                                                 attributes: [.posixPermissions: 0o700])
    }

    /// Change some fields of one document, leaving the rest alone.
    ///
    /// The mask is not optional in practice: without it a PATCH *replaces* the document, so
    /// marking a todo done would take its name and its creation date down with it.
    static func patch(_ path: String, fields: [String: Any]) async throws {
        var url = Firestore.documents.appending(path: path)
        url.append(queryItems: fields.keys.map {
            URLQueryItem(name: "updateMask.fieldPaths", value: $0)
        })
        var request = URLRequest(url: url)
        request.httpMethod = "PATCH"
        request.setValue("Bearer \(try await FirestoreAuth.shared.token())",
                         forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: ["fields": fields])
        _ = try await send(request)
        count(String(path.prefix { $0 != "/" }))
    }

    /// Firestore's wire form for a timestamp. The phone writes a server timestamp, which over
    /// REST would need a commit with a field transform; the clock on this Mac is close enough
    /// for a field that only ever decides whether two weeks have passed.
    static func timestamp(_ date: Date) -> [String: Any] {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return ["timestampValue": formatter.string(from: date)]
    }

    /// One place where a non-2xx becomes an error. `URLSession` hands back a 403 as a perfectly
    /// good response with the refusal in the body, and decoding that fails further along with a
    /// complaint about a missing key — which says nothing about the permission actually denied.
    static func send(_ request: URLRequest) async throws -> Data {
        let (data, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard (200 ..< 300).contains(status) else {
            throw Failure.http(status: status, body: String(data: data, encoding: .utf8) ?? "")
        }
        return data
    }

    static func send<T: Decodable>(_ request: URLRequest, decoding: T.Type) async throws -> T {
        try JSONDecoder().decode(T.self, from: try await send(request))
    }

    // MARK: - Firestore's document shape

    struct Page: Decodable {
        let documents: [Document]

        // Absent, not empty, when the collection has nothing in it.
        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            documents = try container.decodeIfPresent([Document].self, forKey: .documents) ?? []
        }

        enum CodingKeys: String, CodingKey { case documents }
    }

    /// A document with its fields left in Firestore's typed-value form, unwrapped on demand by
    /// the accessors below — there are four scalar types between the two collections and a
    /// `Codable` model per shape would cost more than it explains.
    struct Document: Decodable {
        let name: String
        let fields: [String: Value]

        struct Value: Decodable {
            let stringValue: String?
            let integerValue: String?
            let doubleValue: Double?
            let timestampValue: String?
            let booleanValue: Bool?
        }

        /// Last path component of the resource name — the document id.
        var id: String { String(name.split(separator: "/").last ?? "") }

        func string(_ key: String) -> String { fields[key]?.stringValue ?? "" }
        func double(_ key: String) -> Double? { fields[key]?.doubleValue }
        func bool(_ key: String) -> Bool { fields[key]?.booleanValue ?? false }
        func int(_ key: String, default fallback: Int = 0) -> Int {
            fields[key]?.integerValue.flatMap(Int.init) ?? fallback
        }

        func date(_ key: String) -> Date? { fields[key]?.timestampValue.flatMap(Firestore.date) }
    }

    static func date(_ text: String) -> Date? {
        // Firestore prints fractional seconds only when it has them, and
        // `ISO8601DateFormatter` refuses whichever of the two shapes it was not told to
        // expect — so both are tried rather than assumed.
        let withFraction = ISO8601DateFormatter()
        withFraction.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return withFraction.date(from: text) ?? ISO8601DateFormatter().date(from: text)
    }
}

/// The stamp, read once for the three or four collections a load asks about together.
actor Stamps {
    static let shared = Stamps()

    private var last: (at: Date, read: Task<Firestore.Stamp?, Never>)?

    func current() async -> Firestore.Stamp? {
        if let last, Date().timeIntervalSince(last.at) < 30 { return await last.read.value }
        let read = Task { await Firestore.readStamp() }
        last = (Date(), read)
        return await read.value
    }
}

/// Anonymous sign-in, by hand.
///
/// The project's rules gate every collection on `request.auth != null` and nothing more, so an
/// anonymous session is the whole key — the same one the phone signs in with silently on
/// launch.
///
/// The refresh token is kept, and that is the point of this actor: signing up again on every
/// run would work, and would quietly grow a list of hundreds of one-shot anonymous users in
/// the project's Auth tab. One user, refreshed.
actor FirestoreAuth {
    static let shared = FirestoreAuth()

    private var idToken: String?
    private var expiresAt = Date.distantPast

    private static let refreshKey = "firestore.refreshToken"
    private static let ownerKey = "firestore.refreshTokenIsOwner"

    private struct Session {
        let id: String
        let refresh: String
        let lifetime: TimeInterval
    }

    func token() async throws -> String {
        // A minute of margin: a token that expires between this check and the request that uses
        // it is a 401.
        if let token = idToken, expiresAt.timeIntervalSinceNow > 60 { return token }

        if let stored = UserDefaults.standard.string(forKey: Self.refreshKey),
           storedIsOwner == (Firestore.owner != nil),
           let session = try? await refresh(stored) {
            keep(session)
            return session.id
        }
        // The owner account if this Mac has its credentials, an anonymous one otherwise. The
        // fallback is what lets the migration happen in two steps: every client can be moved
        // to the account while the rules still accept anybody, and the rules tightened after.
        let session: Session
        if let owner = Firestore.owner {
            session = try await signIn(owner)
        } else {
            session = try await signUpAnonymously()
        }
        keep(session)
        return session.id
    }

    private func keep(_ session: Session) {
        idToken = session.id
        expiresAt = Date().addingTimeInterval(session.lifetime)
        UserDefaults.standard.set(session.refresh, forKey: Self.refreshKey)
        UserDefaults.standard.set(Firestore.owner != nil, forKey: Self.ownerKey)
    }

    /// Whether the token we are holding belongs to the owner account or to an anonymous one.
    /// Kept because the two are indistinguishable from the refresh token alone, and a Mac that
    /// has just been given credentials must stop resuming the anonymous session it had.
    private var storedIsOwner: Bool { UserDefaults.standard.bool(forKey: Self.ownerKey) }

    private func key() throws -> String {
        guard let key = Firestore.apiKey else { throw Firestore.Failure.noKey }
        return key
    }

    private struct SignUpResponse: Decodable {
        let idToken: String
        let refreshToken: String
        let expiresIn: String
    }

    /// Signing in as the one account the rules name. Same endpoint shape as the anonymous
    /// sign-up, one verb along.
    private func signIn(_ owner: (email: String, password: String)) async throws -> Session {
        var request = URLRequest(url: URL(string:
            "https://identitytoolkit.googleapis.com/v1/accounts:signInWithPassword?key="
            + (try key()))!)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: [
            "email": owner.email, "password": owner.password, "returnSecureToken": true,
        ])
        let body = try await Firestore.send(request, decoding: SignUpResponse.self)
        return Session(id: body.idToken,
                       refresh: body.refreshToken,
                       lifetime: TimeInterval(body.expiresIn) ?? 3600)
    }

    private func signUpAnonymously() async throws -> Session {
        var request = URLRequest(url: URL(string:
            "https://identitytoolkit.googleapis.com/v1/accounts:signUp?key=\(try key())")!)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: ["returnSecureToken": true])
        let body = try await Firestore.send(request, decoding: SignUpResponse.self)
        return Session(id: body.idToken,
                       refresh: body.refreshToken,
                       lifetime: TimeInterval(body.expiresIn) ?? 3600)
    }

    private struct RefreshResponse: Decodable {
        let id_token: String
        let refresh_token: String
        let expires_in: String
    }

    private func refresh(_ refreshToken: String) async throws -> Session {
        var request = URLRequest(url: URL(string:
            "https://securetoken.googleapis.com/v1/token?key=\(try key())")!)
        request.httpMethod = "POST"
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        request.httpBody = "grant_type=refresh_token&refresh_token=\(refreshToken)"
            .data(using: .utf8)
        let body = try await Firestore.send(request, decoding: RefreshResponse.self)
        return Session(id: body.id_token,
                       refresh: body.refresh_token,
                       lifetime: TimeInterval(body.expires_in) ?? 3600)
    }
}
