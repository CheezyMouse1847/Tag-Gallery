import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// Tryb standalone: telefon pobiera wyniki bezposrednio ze zrodel booru
/// (jak wersja webowa na GitHub Pages), ze slownikiem PL->EN w aplikacji.
/// Rejestrator zapytan jest lustrem webowego resolveDirectTags (web/app.js):
/// najdlosza fraza do 6 slow po zlozeniu diakrytykow, wartosci '+' i spacje
/// rozdzielane na osobne tagi, stopwords pomijane, nieznane slowa z polskimi
/// znakami odrzucane z nota (nie ida jako tagi do booru).
enum DirectTags {
    private static let foldMap: [Character: Character] = [
        "ą": "a", "ć": "c", "ę": "e", "ł": "l", "ń": "n",
        "ó": "o", "ś": "s", "ź": "z", "ż": "z",
    ]
    private static let diacritics: Set<Character> = ["ą", "ć", "ę", "ł", "ń", "ó", "ś", "ź", "ż"]
    static let stopwords: Set<String> = [
        "z", "ze", "w", "na", "i", "do", "od", "po", "za", "przy", "nad", "pod", "przed",
        "miedzy", "sie", "nie", "jest", "to", "oraz", "lub", "albo",
        "the", "a", "an", "in", "on", "at", "of", "with", "by", "and", "or", "is", "are",
    ]

    static func fold(_ s: String) -> String {
        String(s.lowercased().map { foldMap[$0] ?? $0 })
    }

    static let foldedDict: [String: String] = {
        var m: [String: String] = [:]
        for k in DirectDictionary.entries.keys.sorted() {
            let fk = fold(k)
            if m[fk] == nil { m[fk] = DirectDictionary.entries[k] }
        }
        return m
    }()

    static func resolve(_ q: String) -> (tags: [String], notes: [String]) {
        let dict = foldedDict
        let words = q.lowercased().split(whereSeparator: { $0.isWhitespace }).map(String.init)
        var out: [String] = []
        var notes: [String] = []
        var i = 0
        while i < words.count {
            let w = words[i]
            let negated = w.hasPrefix("-") && w.count > 1
            let first = negated ? String(w.dropFirst()) : w
            var hit: String? = nil
            var hitLen = 0
            let maxLen = min(6, words.count - i)
            if maxLen >= 1 {
                for len in stride(from: maxLen, through: 1, by: -1) {
                    let rest = Array(words[(i + 1)..<(i + len)])
                    let phrase = ([first] + rest).map { fold($0) }.joined(separator: " ")
                    if let v = dict[phrase] { hit = v; hitLen = len; break }
                }
            }
            if let hit {
                for part in hit.split(whereSeparator: { $0.isWhitespace || $0 == "+" }).map(String.init) {
                    out.append(negated ? "-\(part)" : part)
                }
                i += hitLen
                continue
            }
            if stopwords.contains(fold(first)) { i += 1; continue }
            if first.contains(where: { diacritics.contains($0) }) {
                notes.append("Nie rozpoznano słowa „\(first)” — pominięto. Spróbuj wpisać angielski tag.")
                i += 1
                continue
            }
            out.append(negated ? "-\(first)" : first)
            i += 1
        }
        return (out, notes)
    }
}

enum DirectProvider: CaseIterable {
    case danbooru, e621, gelbooru, rule34, safebooru, konachan, yandere

    var id: String {
        switch self {
        case .danbooru: return "danbooru"
        case .e621: return "e621"
        case .gelbooru: return "gelbooru"
        case .rule34: return "rule34"
        case .safebooru: return "safebooru"
        case .konachan: return "konachan"
        case .yandere: return "yandere"
        }
    }

    var label: String {
        switch self {
        case .danbooru: return "Danbooru"
        case .e621: return "e621"
        case .gelbooru: return "Gelbooru"
        case .rule34: return "Rule34"
        case .safebooru: return "Safebooru"
        case .konachan: return "Konachan"
        case .yandere: return "Yandere"
        }
    }

    func makeURL(tags: String, page: Int, per: Int) -> URL? {
        var comps = URLComponents()
        var items: [URLQueryItem] = []
        if !tags.isEmpty { items.append(URLQueryItem(name: "tags", value: tags)) }
        switch self {
        case .danbooru:
            comps.host = "danbooru.donmai.us"; comps.path = "/posts.json"
            items.append(contentsOf: [URLQueryItem(name: "limit", value: String(per)), URLQueryItem(name: "page", value: String(page))])
        case .e621:
            comps.host = "e621.net"; comps.path = "/posts.json"
            items.append(contentsOf: [URLQueryItem(name: "limit", value: String(per)), URLQueryItem(name: "page", value: String(page))])
        case .gelbooru, .rule34, .safebooru:
            comps.host = self == .gelbooru ? "gelbooru.com" : (self == .rule34 ? "api.rule34.xxx" : "safebooru.org")
            comps.path = "/index.php"
            items = [
                URLQueryItem(name: "page", value: "dapi"), URLQueryItem(name: "s", value: "post"),
                URLQueryItem(name: "q", value: "index"), URLQueryItem(name: "json", value: "1"),
                URLQueryItem(name: "limit", value: String(per)), URLQueryItem(name: "pid", value: String(max(0, page - 1))),
            ] + items
        case .konachan:
            comps.host = "konachan.com"; comps.path = "/post.json"
            items.append(contentsOf: [URLQueryItem(name: "limit", value: String(per)), URLQueryItem(name: "page", value: String(page))])
        case .yandere:
            comps.host = "yande.re"; comps.path = "/post.json"
            items.append(contentsOf: [URLQueryItem(name: "limit", value: String(per)), URLQueryItem(name: "page", value: String(page))])
        }
        comps.scheme = "https"
        comps.queryItems = items
        return comps.url
    }
}

enum DirectParse {
    static let aiTags: Set<String> = [
        "ai_generated", "ai_generated_art", "ai_generated_artwork", "ai_generated_image",
        "ai_generated_content", "ai_art", "ai_created", "generated_by_ai", "midjourney",
        "stable_diffusion", "stablediffusion", "novelai", "novel_ai", "dalle", "dalle_2", "dalle_3",
    ]

    private static func obj(_ data: Data) -> Any? {
        try? JSONSerialization.jsonObject(with: data)
    }
    private static func s(_ d: [String: Any], _ k: String) -> String? {
        if let v = d[k] as? String { return v }
        if let n = d[k] as? NSNumber { return n.stringValue }
        return nil
    }
    private static func i(_ d: [String: Any], _ k: String) -> Int? {
        if let n = d[k] as? NSNumber { return n.intValue }
        if let str = d[k] as? String { return Int(str) }
        return nil
    }
    private static func mediaType(_ url: String?) -> String {
        guard let url, let ext = url.split(separator: "?").first?.split(separator: ".").last.map(String.init) else { return "image" }
        return ["mp4", "webm", "mov", "m4v"].contains(ext.lowercased()) ? "video" : "image"
    }
    static func normalizeRating(_ raw: String?) -> String {
        switch raw?.lowercased() {
        case "g", "s", "safe", "general", "0": return "safe"
        case "q", "questionable", "1": return "questionable"
        case "e", "explicit", "2": return "explicit"
        default: return "safe"
        }
    }
    private static func tagsFromString(_ str: String?, kind: String) -> [TagData] {
        (str ?? "").split(whereSeparator: { $0.isWhitespace }).map { TagData(name: String($0), kind: kind) }
    }
    private static func makePost(source: DirectProvider, id: Int, file: String?, preview: String?, rating: String?, width: Int?, height: Int?, score: Int?, tags: [TagData]) -> PostData {
        PostData(
            uid: "\(source.id):\(id)", source: source.id, sourceLabel: source.label,
            postId: String(id), fileUrl: file, previewUrl: preview ?? file,
            mediaType: mediaType(file), rating: rating, width: width, height: height,
            score: score, tags: tags
        )
    }

    static func parseDanbooru(_ data: Data) -> [PostData] {
        guard let arr = obj(data) as? [[String: Any]] else { return [] }
        return arr.map { p in
            var tags: [TagData] = []
            for (field, kind) in [("tag_string_general", "general"), ("tag_string_character", "character"), ("tag_string_copyright", "copyright"), ("tag_string_artist", "artist")] {
                tags += tagsFromString(s(p, field), kind: kind)
            }
            let file = s(p, "file_url") ?? s(p, "large_file_url")
            return makePost(source: .danbooru, id: i(p, "id") ?? 0, file: file,
                            preview: s(p, "preview_url") ?? file, rating: normalizeRating(s(p, "rating")),
                            width: i(p, "image_width"), height: i(p, "image_height"), score: i(p, "score"), tags: tags)
        }
    }

    static func parseE621(_ data: Data) -> [PostData] {
        guard let root = obj(data) as? [String: Any], let arr = root["posts"] as? [[String: Any]] else { return [] }
        return arr.map { p in
            let file = p["file"] as? [String: Any]
            let preview = p["preview"] as? [String: Any]
            var tags: [TagData] = []
            if let byKind = p["tags"] as? [String: Any] {
                for kind in ["general", "species", "character", "copyright", "artist", "invalid", "lore", "meta"] {
                    if let list = byKind[kind] as? [String] {
                        tags += list.map { TagData(name: $0, kind: kind) }
                    }
                }
            }
            let fileURL = file?["url"] as? String
            return makePost(source: .e621, id: i(p, "id") ?? 0, file: fileURL,
                            preview: (preview?["url"] as? String) ?? fileURL, rating: normalizeRating(s(p, "rating")),
                            width: (file?["width"] as? NSNumber)?.intValue, height: (file?["height"] as? NSNumber)?.intValue,
                            score: ((p["score"] as? [String: Any])?["total"] as? NSNumber)?.intValue, tags: tags)
        }
    }

    static func parseGel(_ data: Data, source: DirectProvider) -> [PostData] {
        let arr: [[String: Any]]
        if let a = obj(data) as? [[String: Any]] { arr = a }
        else if let root = obj(data) as? [String: Any], let a = root["post"] as? [[String: Any]] { arr = a }
        else { return [] }
        return arr.compactMap { p -> PostData? in
            guard let file = s(p, "file_url"), !file.isEmpty else { return nil }
            return makePost(source: source, id: i(p, "id") ?? 0, file: file,
                            preview: s(p, "preview_url") ?? s(p, "sample_url") ?? file,
                            rating: normalizeRating(s(p, "rating")),
                            width: i(p, "width"), height: i(p, "height"), score: i(p, "score"),
                            tags: tagsFromString(s(p, "tags"), kind: "general"))
        }
    }

    static func parseMoe(_ data: Data, source: DirectProvider) -> [PostData] {
        guard let arr = obj(data) as? [[String: Any]] else { return [] }
        return arr.map { p in
            let file = s(p, "file_url")
            return makePost(source: source, id: i(p, "id") ?? 0, file: file,
                            preview: s(p, "preview_url") ?? s(p, "sample_url") ?? file,
                            rating: normalizeRating(s(p, "rating")),
                            width: i(p, "width"), height: i(p, "height"), score: i(p, "score"),
                            tags: tagsFromString(s(p, "tags"), kind: "general"))
        }
    }

    static func parse(_ source: DirectProvider, _ data: Data) -> [PostData] {
        switch source {
        case .danbooru: return parseDanbooru(data)
        case .e621: return parseE621(data)
        case .gelbooru, .rule34, .safebooru: return parseGel(data, source: source)
        case .konachan, .yandere: return parseMoe(data, source: source)
        }
    }
}

enum DirectSearch {
    private static let userAgent = "TagGalleryiOS/1.0 (Tag Gallery standalone; +https://github.com/CheezyMouse1847/Tag-Gallery)"
    private static let per = 20

    private static func fetchData(_ url: URL) async -> Data? {
        await withCheckedContinuation { cont in
            var req = URLRequest(url: url, timeoutInterval: 20)
            req.setValue(userAgent, forHTTPHeaderField: "User-Agent")
            let task = URLSession.shared.dataTask(with: req) { data, resp, _ in
                if let http = resp as? HTTPURLResponse, http.statusCode == 200, let data {
                    cont.resume(returning: data)
                } else {
                    cont.resume(returning: nil)
                }
            }
            task.resume()
        }
    }

    static func run(query: String, page: Int, incognito: Bool, aiFilter: String) async -> SearchResponse {
        let resolved = DirectTags.resolve(query)
        let tagStr = resolved.tags.joined(separator: " ")
        var byProvider: [DirectProvider: [PostData]] = [:]
        var preCounts: [DirectProvider: Int] = [:]
        await withTaskGroup(of: (DirectProvider, [PostData]).self) { group in
            for provider in DirectProvider.allCases {
                group.addTask {
                    guard let url = provider.makeURL(tags: tagStr, page: page, per: per),
                          let data = await fetchData(url) else { return (provider, []) }
                    return (provider, DirectParse.parse(provider, data))
                }
            }
            for await (provider, posts) in group {
                byProvider[provider] = posts
                preCounts[provider] = posts.count
            }
        }
        var notes = resolved.notes
        if byProvider.values.allSatisfy({ $0.isEmpty }) {
            notes.append("Brak połączenia ze źródłami booru — sprawdź sieć albo dodaj adres serwera PC w Ustawieniach.")
            return SearchResponse(items: [], hasMore: false, tookMs: nil, notes: notes)
        }
        var merged: [PostData] = []
        let maxLen = byProvider.values.map(\.count).max() ?? 0
        for idx in 0..<maxLen {
            for provider in DirectProvider.allCases {
                if let arr = byProvider[provider], idx < arr.count { merged.append(arr[idx]) }
            }
        }
        let filtered = merged.filter { post in
            if incognito && post.rating != "safe" { return false }
            let isAI = (post.tags ?? []).contains { DirectParse.aiTags.contains($0.name) }
            if aiFilter == "noai" && isAI { return false }
            if aiFilter == "onlyai" && !isAI { return false }
            return true
        }
        let hasMore = preCounts.values.contains { $0 >= per }
        return SearchResponse(items: filtered, hasMore: hasMore, tookMs: nil, notes: notes.isEmpty ? nil : notes)
    }
}
