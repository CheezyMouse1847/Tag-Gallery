import Foundation

struct TagData: Codable, Hashable {
    var name: String
    var kind: String?
}

struct PostData: Codable, Identifiable, Hashable {
    var uid: String
    var source: String
    var sourceLabel: String?
    var postId: String?
    var fileUrl: String?
    var previewUrl: String?
    var mediaType: String?
    var rating: String?
    var width: Int?
    var height: Int?
    var score: Int?
    var tags: [TagData]?

    var id: String { uid }

    enum CodingKeys: String, CodingKey {
        case uid, source, rating, width, height, score, tags
        case sourceLabel = "source_label"
        case postId = "id"
        case fileUrl = "file_url"
        case previewUrl = "preview_url"
        case mediaType = "media_type"
    }
}

struct SearchResponse: Decodable {
    var items: [PostData]
    var hasMore: Bool?
    var tookMs: Int?
    var notes: [String]?

    enum CodingKeys: String, CodingKey {
        case items, notes
        case hasMore = "has_more"
        case tookMs = "took_ms"
    }
}

struct SourceInfoData: Decodable {
    var id: String
    var label: String
    var enabled: Bool?
}
