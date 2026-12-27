import Foundation

/// Klient tego samego HTTP API co wersja webowa/desktopowa Tag Gallery.
/// Gdy serwer jest nieosiągalny (domyślnie przy pierwszym uruchomieniu),
/// zwraca dane demonstracyjne picsum.photos — identycznie jak demo na GitHub Pages.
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
    @Published private(set) var isDemo = false

    init() {
        let d = UserDefaults.standard
        serverURL = d.string(forKey: "serverURL") ?? ""
        token = d.string(forKey: "token") ?? ""
        incognito = d.bool(forKey: "incognito")
        aiFilter = d.string(forKey: "aiFilter") ?? "all"
    }

    private var base: URL? {
        let s = serverURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !s.isEmpty, let u = URL(string: s) else { return nil }
        return u
    }

    func search(query: String, page: Int) async throws -> SearchResponse {
        guard let base else {
            isDemo = true
            return demoSearch(query: query, page: page)
        }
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
            guard (resp as? HTTPURLResponse)?.statusCode == 200 else {
                isDemo = true
                return demoSearch(query: query, page: page)
            }
            isDemo = false
            return try JSONDecoder().decode(SearchResponse.self, from: data)
        } catch {
            isDemo = true
            return demoSearch(query: query, page: page)
        }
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
