import Foundation

/// Klient Tag Gallery: opcjonalny serwer PC (pełne API) albo tryb standalone —
/// bezpośrednie pobieranie ze źródeł booru na telefonie (jak wersja webowa),
/// ze słownikiem PL->EN wbudowanym w aplikację. Serwer ma pierwszeństwo,
/// gdy jest skonfigurowany i osiągalny.
@MainActor
final class APIClient: ObservableObject {
    static let shared = APIClient()

    @Published var serverURL: String {
        didSet { UserDefaults.standard.set(serverURL, forKey: "serverURL") }
    }
    @Published var token: String {
        didSet { UserDefaults.standard.set(token, forKey: "token") }
    }
    @Published var incognito: Bool {
        didSet { UserDefaults.standard.set(incognito, forKey: "incognito") }
    }
    /// "all" | "noai" | "onlyai"
    @Published var aiFilter: String {
        didSet { UserDefaults.standard.set(aiFilter, forKey: "aiFilter") }
    }
    init() {
        let d = UserDefaults.standard
        serverURL = d.string(forKey: "serverURL") ?? ""
        token = d.string(forKey: "token") ?? ""
        incognito = d.bool(forKey: "incognito")
        aiFilter = d.string(forKey: "aiFilter") ?? "all"
        // Brak zapisanego serwera: spróbuj znaleźć go w LAN (Bonjour + health).
        if serverURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            LanDiscovery.shared.start { url in
                Task { @MainActor in
                    if self.serverURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        self.serverURL = url
                    }
                }
            }
        }
    }

    /// Ponowne wykrywanie serwera w LAN (np. przycisk w Ustawieniach).
    /// Czyści bieżące discovery i szuka od nowa; nadpisuje `serverURL`
    /// tylko, gdy znaleziony serwer odpowiada na `/api/health` (200) —
    /// gwarantuje to `LanDiscovery`.
    public func rediscoverServer() {
        LanDiscovery.shared.stop()
        LanDiscovery.shared.start { url in
            Task { @MainActor in
                self.serverURL = url
            }
        }
    }

    private var base: URL? {
        let s = serverURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !s.isEmpty else { return nil }
        return URL(string: s.contains("://") ? s : "http://\(s)")
    }

    func search(query: String, page: Int) async throws -> SearchResponse {
        if let base {
            var comps = URLComponents(url: base.appendingPathComponent("api/search"), resolvingAgainstBaseURL: false)!
            var items: [URLQueryItem] = [
                URLQueryItem(name: "q", value: query),
                URLQueryItem(name: "limit", value: "40"),
                URLQueryItem(name: "page", value: String(page)),
            ]
            if incognito { items.append(URLQueryItem(name: "rating", value: "safe")) }
            if aiFilter != "all" { items.append(URLQueryItem(name: "ai", value: aiFilter)) }
            comps.queryItems = items
            var req = URLRequest(url: comps.url!, timeoutInterval: 20)
            if !token.isEmpty { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
            do {
                let (data, resp) = try await URLSession.shared.data(for: req)
                if (resp as? HTTPURLResponse)?.statusCode == 200 {
                    return try JSONDecoder().decode(SearchResponse.self, from: data)
                }
            } catch {}
            // Serwer niedostępny: spadamy do trybu standalone (bezpośrednie źródła).
            var resp = await DirectSearch.run(query: query, page: page, incognito: incognito, aiFilter: aiFilter)
            resp.notes = ["Serwer niedostępny — pokazano wyniki bezpośrednie ze źródeł."] + (resp.notes ?? [])
            return resp
        }
        return await DirectSearch.run(query: query, page: page, incognito: incognito, aiFilter: aiFilter)
    }

    func setFavorite(_ post: PostData, on: Bool) async {
        guard let base else { return }
        let path = "api/favorites/\(post.uid)"
        var req = URLRequest(url: base.appendingPathComponent(path), timeoutInterval: 10)
        if !token.isEmpty { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        if on {
            req.httpMethod = "PUT"
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            req.httpBody = try? JSONEncoder().encode(["uid": post.uid])
        } else {
            req.httpMethod = "DELETE"
        }
        _ = try? await URLSession.shared.data(for: req)
    }
}
