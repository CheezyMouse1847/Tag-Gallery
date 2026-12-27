import Foundation

private func demoHash(_ s: String) -> Int {
    var h = 2166136261
    for b in s.utf8 {
        h ^= Int(b)
        h = h &* 16777619
    }
    return abs(h)
}

/// Dane demonstracyjne picsum.photos (jak demo na GitHub Pages) — używane,
/// gdy nie ustawiono adresu serwera albo serwer nie odpowiada.
func demoSearch(query: String, page: Int) -> SearchResponse {
    let sources: [(String, String)] = [
        ("rule34", "Rule34"), ("gelbooru", "Gelbooru"), ("e621", "e621"),
        ("danbooru", "Danbooru"), ("safebooru", "Safebooru (SFW)"),
        ("konachan", "Konachan"), ("yandere", "Yandere"),
        ("reddit", "Reddit"), ("pornhub", "Pornhub"),
    ]
    let words = query.split(separator: " ").map(String.init)
    var items: [PostData] = []
    for i in 0..<40 {
        let seed = "\(query)|\(page)|\(i)"
        let picId = demoHash(seed) % 1000
        let (sid, label) = sources[i % sources.count]
        var tags = words.prefix(2).map { TagData(name: $0, kind: "general") }
        tags.append(TagData(name: "landscape", kind: "general"))
        if i % 7 == 3 { tags.append(TagData(name: "ai_generated", kind: "meta")) }
        let rating = i % 10 <= 5 || i % 10 == 9 ? "safe" : (i % 10 <= 7 ? "questionable" : "explicit")
        items.append(PostData(
            uid: "\(sid):\(100000 + demoHash(seed) % 899999)",
            source: sid, sourceLabel: label,
            postId: String(100000 + demoHash(seed) % 899999),
            fileUrl: "https://picsum.photos/id/\(picId)/1200/900",
            previewUrl: "https://picsum.photos/id/\(picId)/400/300",
            mediaType: "image", rating: rating,
            width: 1200, height: 900, score: demoHash(seed + "s") % 5000,
            tags: tags
        ))
    }
    return SearchResponse(items: items, hasMore: page < 3, tookMs: 42)
}
