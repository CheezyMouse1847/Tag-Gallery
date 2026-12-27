import AVFoundation
import AVKit
import Foundation
import SwiftUI

// Widok Biblioteki (pliki pobrane na serwerze PC) i Pobrań (jobów serwera).
// Dostępne tylko, gdy skonfigurowano adres serwera — w trybie standalone
// (puste serverURL) telefon nie ma dostępu do biblioteki PC.

// MARK: - Modele API serwera

/// Element biblioteki serwera — odpowiednik `DownloadedItem` (src/model.rs)
/// rozszerzony o pole `hidden` doklejane przez handler `/api/library`.
struct LibItem: Codable, Identifiable, Hashable {
    var uid: String
    var source: String
    var sourceLabel: String          // source_label
    var postId: String               // post_id
    var filename: String
    var bytes: UInt64
    var mediaType: String            // media_type: "image" | "gif" | "video"
    var fileExt: String              // file_ext
    var width: Int?
    var height: Int?
    var durationMs: UInt64?          // duration_ms
    var postUrl: String              // post_url
    var fileUrl: String              // file_url
    var previewUrl: String?          // preview_url
    var downloadedAt: String         // downloaded_at (ISO-8601 jako tekst)
    var rating: String               // "safe" | "questionable" | "explicit" | "unknown"
    var tags: [TagData]
    var md5: String?
    var hidden: Bool?                // dokładane przez handler library_list

    var id: String { uid }

    var isVideo: Bool { mediaType.lowercased() == "video" }
    var isHidden: Bool { hidden ?? false }

    enum CodingKeys: String, CodingKey {
        case uid, source, filename, bytes, width, height, rating, tags, md5, hidden
        case sourceLabel = "source_label"
        case postId = "post_id"
        case mediaType = "media_type"
        case fileExt = "file_ext"
        case durationMs = "duration_ms"
        case postUrl = "post_url"
        case fileUrl = "file_url"
        case previewUrl = "preview_url"
        case downloadedAt = "downloaded_at"
    }
}

/// Zadanie pobierania serwera — odpowiednik `Job` (src/model.rs:593).
/// Statusy serwera (JobStatus, serde lowercase): "queued", "running",
/// "done", "failed", "canceled".
struct LibJob: Codable, Identifiable, Hashable {
    var id: String
    var uid: String
    var source: String
    var status: String               // queued | running | done | failed | canceled
    var bytes: UInt64?
    var totalBytes: UInt64?          // total_bytes
    var estimatedBytes: UInt64?      // estimated_bytes
    var filename: String?
    var error: String?
    var createdAt: String?           // created_at
    var finishedAt: String?          // finished_at
    var previewUrl: String?          // preview_url
    var mediaType: String?           // media_type

    enum CodingKeys: String, CodingKey {
        case id, uid, source, status, bytes, filename, error
        case totalBytes = "total_bytes"
        case estimatedBytes = "estimated_bytes"
        case createdAt = "created_at"
        case finishedAt = "finished_at"
        case previewUrl = "preview_url"
        case mediaType = "media_type"
    }

    /// Etykieta statusu po polsku (obsługuje też warianty "downloading"/"cancelled").
    var statusLabel: String { LibraryDownloads.statusLabel(status) }

    var canCancel: Bool {
        let s = status.lowercased()
        return s == "queued" || s == "running" || s == "downloading"
    }

    var canRetry: Bool {
        let s = status.lowercased()
        return s == "failed" || s == "canceled" || s == "cancelled"
    }

    /// Postęp 0...1, gdy znany jest rozmiar docelowy; inaczej nil.
    var fractionDone: Double? {
        guard let total = totalBytes ?? estimatedBytes, total > 0, let done = bytes else { return nil }
        return min(1, Double(done) / Double(total))
    }
}

// MARK: - Klient API biblioteki / pobrań

enum LibraryDownloadsError: LocalizedError {
    case noServer
    case http(Int)
    case badResponse

    var errorDescription: String? {
        switch self {
        case .noServer:
            return "Nie ustawiono adresu serwera. Dodaj go w Ustawieniach."
        case .http(let code):
            return "Serwer zwrócił błąd (HTTP \(code)). Sprawdź adres serwera i token."
        case .badResponse:
            return "Nieprawidłowa odpowiedź serwera."
        }
    }
}

private struct LibraryResponseData: Decodable {
    var items: [LibItem]
    var totalBytes: UInt64?

    enum CodingKeys: String, CodingKey {
        case items
        case totalBytes = "total_bytes"
    }
}

private struct JobsResponseData: Decodable {
    var jobs: [LibJob]
}

/// Operacje sieciowe biblioteki/pobrań. Wszystkie funkcje oznaczone
/// `@MainActor` odczytują `APIClient.shared` (serverURL/token), zgodnie
/// z wzorcem z APIClient.swift; wywołania z widoków używają `await`.
enum LibraryDownloads {

    // MARK: Base URL i budowanie adresów

    /// Bazowy URL serwera z `APIClient.shared.serverURL` (po przycięciu).
    @MainActor
    static var baseURL: URL? {
        let s = trimmedServerURL
        guard !s.isEmpty else { return nil }
        return URL(string: s.contains("://") ? s : "http://\(s)")
    }

    @MainActor
    private static var trimmedServerURL: String {
        APIClient.shared.serverURL.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    @MainActor
    private static var apiToken: String {
        APIClient.shared.token.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// URL endpointu API (bez tokenu — token idzie nagłówkiem dla żądań JSON).
    /// `path` może być typu "api/library" albo "/api/library"; opcjonalne
    /// segmenty ścieżki (uid/id) należy przekazać przez `pathSegments`.
    @MainActor
    static func apiURL(_ path: String, queryItems: [URLQueryItem] = []) -> URL? {
        let segments = path.split(separator: "/", omittingEmptySubsequences: true).map(String.init)
        return apiURL(pathSegments: segments, queryItems: queryItems)
    }

    @MainActor
    static func apiURL(pathSegments: [String], queryItems: [URLQueryItem] = []) -> URL? {
        guard let base = baseURL else { return nil }
        var url = base
        for segment in pathSegments where !segment.isEmpty {
            url = url.appendingPathComponent(segment)
        }
        guard !queryItems.isEmpty else { return url }
        var comps = URLComponents(url: url, resolvingAgainstBaseURL: false)
        comps?.queryItems = queryItems
        return comps?.url ?? url
    }

    /// URL pliku z katalogu pobrań serwera (`/api/files/{filename}`).
    /// Token (gdy niepusty) doklejany w query `?token=` — wymagany dla
    /// AsyncImage/VideoPlayer, które nie ustawiają nagłówków.
    /// `thumb=1` tylko dla wideo (poster JPEG generuje serwer przez ffmpeg).
    @MainActor
    static func fileURL(filename: String, thumb: Bool = false) -> URL? {
        guard !filename.isEmpty else { return nil }
        var query: [URLQueryItem] = []
        if thumb { query.append(URLQueryItem(name: "thumb", value: "1")) }
        let token = apiToken
        if !token.isEmpty { query.append(URLQueryItem(name: "token", value: token)) }
        return apiURL(pathSegments: ["api", "files", filename], queryItems: query)
    }

    /// Miniaturka kafelka: wideo → poster `?thumb=1`, obrazy/GIF-y → plik.
    @MainActor
    static func thumbURL(for item: LibItem) -> URL? {
        fileURL(filename: item.filename, thumb: item.isVideo)
    }

    /// Pełny plik (duży obraz / strumień wideo).
    @MainActor
    static func fullURL(for item: LibItem) -> URL? {
        fileURL(filename: item.filename, thumb: false)
    }

    /// Rozwiązuje `preview_url` joba: absolutny URL bez zmian, ścieżka
    /// względna (`/api/files/...`) dokładana do bazy serwera.
    @MainActor
    static func resolveURL(_ string: String?) -> URL? {
        guard let raw = string?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty else { return nil }
        if let url = URL(string: raw), url.scheme != nil { return url }
        guard let base = baseURL else { return URL(string: raw) }
        let cleaned = raw.hasPrefix("/") ? String(raw.dropFirst()) : raw
        return cleaned
            .split(separator: "/", omittingEmptySubsequences: true)
            .reduce(base) { $0.appendingPathComponent(String($1)) }
    }

    /// Żądanie JSON z tokenem w nagłówku `Authorization: Bearer` (gdy ustawiony).
    @MainActor
    private static func makeRequest(url: URL, method: String, body: Data? = nil, timeout: TimeInterval = 30) -> URLRequest {
        var req = URLRequest(url: url, timeoutInterval: timeout)
        req.httpMethod = method
        let token = apiToken
        if !token.isEmpty {
            req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        }
        if let body {
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            req.httpBody = body
        }
        return req
    }

    // MARK: Pobieranie posta na serwer (przycisk w detalu posta)

    /// Kolejkuje pobranie posta na serwerze PC (`POST /api/download`).
    /// Ciało żądania to goły obiekt `Post` (handler przyjmuje `Json<Post>`),
    /// budowany ręcznie przez JSONSerialization. Zwraca true przy 200/202.
    @MainActor
    static func download(post: PostData) async -> Bool {
        guard let url = apiURL("api/download") else { return false }
        let ext = fileExt(from: post.fileUrl)
        var item: [String: Any] = [
            "uid": post.uid,
            "source": post.source,
            "source_label": post.sourceLabel ?? post.source,
            "id": post.postId ?? "",
            "post_url": "",
            "file_url": post.fileUrl ?? "",
            "preview_url": post.previewUrl ?? post.fileUrl ?? "",
            "media_type": normalizedMediaType(post.mediaType, ext: ext),
            "file_ext": ext,
            "width": post.width ?? 0,
            "height": post.height ?? 0,
            "rating": normalizedRating(post.rating),
            "tags": (post.tags ?? []).map { tag -> [String: Any] in
                ["name": tag.name, "kind": tag.kind ?? "general"]
            },
        ]
        if let score = post.score { item["score"] = score }
        guard let body = try? JSONSerialization.data(withJSONObject: item) else { return false }
        let req = makeRequest(url: url, method: "POST", body: body)
        do {
            let (_, resp) = try await URLSession.shared.data(for: req)
            let code = (resp as? HTTPURLResponse)?.statusCode ?? -1
            return code == 200 || code == 202
        } catch {
            return false
        }
    }

    /// Rozszerzenie pliku z URL (bez kropki, małe litery), ignoruje query/fragment.
    static func fileExt(from urlString: String?) -> String {
        guard let urlString, !urlString.isEmpty else { return "" }
        var s = urlString
        if let cut = s.firstIndex(of: "#") { s = String(s[..<cut]) }
        if let cut = s.firstIndex(of: "?") { s = String(s[..<cut]) }
        let last = s.split(separator: "/").last.map(String.init) ?? s
        guard let dot = last.lastIndex(of: "."), dot != last.startIndex else { return "" }
        let ext = last[last.index(after: dot)...].lowercased()
        return ext.count <= 6 ? ext : ""
    }

    /// Normalizacja typu mediów do enumów serwera: image | gif | video.
    static func normalizedMediaType(_ raw: String?, ext: String) -> String {
        let mt = (raw ?? "").lowercased()
        if ["image", "gif", "video"].contains(mt) { return mt }
        if ext == "gif" { return "gif" }
        if ["mp4", "webm", "mov", "m4v", "mkv", "avi", "ogv"].contains(ext) { return "video" }
        return "image"
    }

    /// Normalizacja oceny do enumów serwera: safe | questionable | explicit | unknown.
    static func normalizedRating(_ raw: String?) -> String {
        switch (raw ?? "").lowercased() {
        case "s", "g", "general", "safe": return "safe"
        case "q", "sensitive", "questionable": return "questionable"
        case "e", "explicit": return "explicit"
        case "unknown": return "unknown"
        default: return "safe"
        }
    }

    // MARK: Biblioteka

    /// `GET /api/library` → elementy + łączny rozmiar.
    @MainActor
    static func fetchLibrary() async throws -> (items: [LibItem], totalBytes: UInt64) {
        guard let url = apiURL("api/library") else { throw LibraryDownloadsError.noServer }
        let (data, resp) = try await URLSession.shared.data(for: makeRequest(url: url, method: "GET"))
        guard (resp as? HTTPURLResponse)?.statusCode == 200 else {
            throw LibraryDownloadsError.http((resp as? HTTPURLResponse)?.statusCode ?? -1)
        }
        guard let decoded = try? JSONDecoder().decode(LibraryResponseData.self, from: data) else {
            throw LibraryDownloadsError.badResponse
        }
        let total = decoded.totalBytes ?? decoded.items.reduce(UInt64(0)) { $0 + $1.bytes }
        return (decoded.items, total)
    }

    /// `PUT /api/library/{uid}/hidden` — ukryj/odkryj element. True przy 200.
    @MainActor
    static func setHidden(uid: String, hidden: Bool) async -> Bool {
        guard let url = apiURL(pathSegments: ["api", "library", uid, "hidden"]) else { return false }
        guard let body = try? JSONSerialization.data(withJSONObject: ["hidden": hidden]) else { return false }
        do {
            let (_, resp) = try await URLSession.shared.data(for: makeRequest(url: url, method: "PUT", body: body))
            return (resp as? HTTPURLResponse)?.statusCode == 200
        } catch {
            return false
        }
    }

    /// `DELETE /api/library/{uid}` — usuwa plik z biblioteki. True przy 200.
    @MainActor
    static func deleteItem(uid: String) async -> Bool {
        guard let url = apiURL(pathSegments: ["api", "library", uid]) else { return false }
        do {
            let (_, resp) = try await URLSession.shared.data(for: makeRequest(url: url, method: "DELETE"))
            return (resp as? HTTPURLResponse)?.statusCode == 200
        } catch {
            return false
        }
    }

    // MARK: Pobrania (joby)

    /// `GET /api/jobs`.
    @MainActor
    static func fetchJobs() async throws -> [LibJob] {
        guard let url = apiURL("api/jobs") else { throw LibraryDownloadsError.noServer }
        let (data, resp) = try await URLSession.shared.data(for: makeRequest(url: url, method: "GET"))
        guard (resp as? HTTPURLResponse)?.statusCode == 200 else {
            throw LibraryDownloadsError.http((resp as? HTTPURLResponse)?.statusCode ?? -1)
        }
        guard let decoded = try? JSONDecoder().decode(JobsResponseData.self, from: data) else {
            throw LibraryDownloadsError.badResponse
        }
        return decoded.jobs
    }

    /// `POST /api/jobs/{id}/cancel`. True przy 200.
    @MainActor
    static func cancelJob(id: String) async -> Bool {
        await postJobAction(id: id, action: "cancel")
    }

    /// `POST /api/jobs/{id}/retry`. True przy 200.
    @MainActor
    static func retryJob(id: String) async -> Bool {
        await postJobAction(id: id, action: "retry")
    }

    @MainActor
    private static func postJobAction(id: String, action: String) async -> Bool {
        guard let url = apiURL(pathSegments: ["api", "jobs", id, action]) else { return false }
        do {
            let (_, resp) = try await URLSession.shared.data(for: makeRequest(url: url, method: "POST"))
            return (resp as? HTTPURLResponse)?.statusCode == 200
        } catch {
            return false
        }
    }

    // MARK: Pomocnicze (czyste, bez izolacji)

    /// Etykieta statusu joba po polsku. Serwer wysyła: queued, running,
    /// done, failed, canceled; obsługujemy też warianty downloading/cancelled.
    static func statusLabel(_ status: String) -> String {
        switch status.lowercased() {
        case "queued": return "W kolejce"
        case "running", "downloading": return "Pobieranie"
        case "done": return "Gotowe"
        case "failed": return "Błąd"
        case "canceled", "cancelled": return "Anulowane"
        default: return status
        }
    }

    static func formatBytes(_ bytes: UInt64) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .file)
    }
}

// MARK: - Widok główny

struct LibraryDownloadsView: View {
    @ObservedObject private var client = APIClient.shared
    @State private var segment = 0 // 0 = Biblioteka, 1 = Pobierania
    @State private var items: [LibItem] = []
    @State private var jobs: [LibJob] = []
    @State private var totalBytes: UInt64 = 0
    @State private var loading = false
    @State private var loadedOnce = false
    @State private var statusText: String?

    private let columns = [GridItem(.flexible(), spacing: 10), GridItem(.flexible(), spacing: 10)]

    private var hasServer: Bool {
        let s = client.serverURL.trimmingCharacters(in: .whitespacesAndNewlines)
        return !s.isEmpty && URL(string: s) != nil
    }

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                Picker("Widok", selection: $segment) {
                    Text("Biblioteka").tag(0)
                    Text("Pobierania").tag(1)
                }
                .pickerStyle(.segmented)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)

                content
            }
            .navigationTitle("Biblioteka i Pobrania")
            .navigationDestination(for: LibItem.self) { item in
                LibItemDetailView(item: item) {
                    Task { await load() }
                }
            }
            .task { await load() }
            .onChange(of: client.serverURL) { _, _ in
                Task { await load() }
            }
            .onChange(of: client.token) { _, _ in
                Task { await load() }
            }
            .onChange(of: segment) { _, _ in
                Task { await load() }
            }
        }
    }

    @ViewBuilder
    private var content: some View {
        if !hasServer {
            ContentUnavailableView(
                "Brak serwera",
                systemImage: "server.rack",
                description: Text("Ustaw adres serwera PC w Ustawieniach. W trybie standalone telefon pobiera wyniki bezpośrednio ze źródeł i nie ma dostępu do biblioteki plików z komputera.")
            )
            .frame(maxHeight: .infinity)
        } else if loading && !loadedOnce {
            ProgressView("Wczytywanie…")
                .frame(maxHeight: .infinity)
        } else if segment == 0 {
            libraryContent
        } else {
            jobsContent
        }
    }

    // MARK: Biblioteka — siatka kafelków

    @ViewBuilder
    private var libraryContent: some View {
        if let statusText, items.isEmpty {
            errorView(statusText)
        } else if items.isEmpty {
            ContentUnavailableView(
                "Biblioteka jest pusta",
                systemImage: "folder",
                description: Text("Pobierz post na serwer PC, a plik trafi tutaj. Pociągnij w dół, aby odświeżyć.")
            )
            .frame(maxHeight: .infinity)
        } else {
            VStack(spacing: 0) {
                if let statusText {
                    Text(statusText)
                        .font(.footnote).foregroundStyle(.orange)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 12)
                }
                ScrollView {
                    LazyVGrid(columns: columns, spacing: 10) {
                        ForEach(items) { item in
                            NavigationLink(value: item) {
                                LibTileView(item: item)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(10)
                    Text("Łącznie: \(items.count) plików · \(LibraryDownloads.formatBytes(totalBytes))")
                        .font(.footnote).foregroundStyle(.secondary)
                        .padding(.bottom, 16)
                }
                .refreshable { await load() }
            }
        }
    }

    // MARK: Pobrania — lista jobów

    @ViewBuilder
    private var jobsContent: some View {
        if let statusText, jobs.isEmpty {
            errorView(statusText)
        } else if jobs.isEmpty {
            ContentUnavailableView(
                "Brak pobrań",
                systemImage: "arrow.down.circle",
                description: Text("Nie ma żadnych zadań pobierania na serwerze. Pociągnij w dół, aby odświeżyć.")
            )
            .frame(maxHeight: .infinity)
        } else {
            VStack(spacing: 0) {
                if let statusText {
                    Text(statusText)
                        .font(.footnote).foregroundStyle(.orange)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 12)
                }
                List(jobs) { job in
                    LibJobRowView(job: job) {
                        Task { await load() }
                    }
                }
                .listStyle(.plain)
                .refreshable { await load() }
            }
        }
    }

    private func errorView(_ message: String) -> some View {
        VStack(spacing: 12) {
            Image(systemName: "wifi.exclamationmark")
                .font(.largeTitle)
                .foregroundStyle(.secondary)
            Text(message)
                .multilineTextAlignment(.center)
                .foregroundStyle(.secondary)
                .padding(.horizontal, 24)
            Button("Ponów") { Task { await load() } }
                .buttonStyle(.borderedProminent)
                .frame(minHeight: 44)
        }
        .frame(maxHeight: .infinity)
    }

    // MARK: Ładowanie

    private func load() async {
        guard hasServer else { return }
        loading = true
        defer { loading = false }
        do {
            let library = try await LibraryDownloads.fetchLibrary()
            let fetchedJobs = try await LibraryDownloads.fetchJobs()
            items = library.items
            totalBytes = library.totalBytes
            jobs = fetchedJobs
            statusText = nil
            loadedOnce = true
            let nonEmpty = segment == 0 ? !items.isEmpty : !jobs.isEmpty
            if nonEmpty {
                await MainActor.run { DualSenseBridge.shared.pulse(kind: .selection) }
            }
        } catch let error as LibraryDownloadsError {
            statusText = error.errorDescription ?? "Nie udało się wczytać danych z serwera."
            loadedOnce = true
        } catch {
            statusText = "Nie udało się połączyć z serwerem. Sprawdź, czy komputer jest włączony i w tej samej sieci."
            loadedOnce = true
        }
    }
}

// MARK: - Kafelek biblioteki

private struct LibTileView: View {
    var item: LibItem

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            AsyncImage(url: LibraryDownloads.thumbURL(for: item)) { phase in
                switch phase {
                case .success(let image):
                    image.resizable().scaledToFill()
                case .failure:
                    ZStack {
                        Color.gray.opacity(0.3)
                        Image(systemName: item.isVideo ? "film" : "photo")
                            .foregroundStyle(.secondary)
                    }
                default:
                    ZStack {
                        Color.gray.opacity(0.3)
                        ProgressView()
                    }
                }
            }
            .frame(height: 150)
            .clipped()
            .overlay(alignment: .topTrailing) {
                if item.isVideo {
                    Image(systemName: "play.circle.fill")
                        .foregroundStyle(.white)
                        .shadow(radius: 2)
                        .padding(6)
                }
            }

            Text(item.filename)
                .font(.caption)
                .lineLimit(1)
                .truncationMode(.middle)
            HStack(spacing: 4) {
                Text(item.sourceLabel)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                if item.isHidden {
                    Image(systemName: "eye.slash.fill")
                        .font(.caption2)
                        .foregroundStyle(.orange)
                }
                Spacer()
                Text(LibraryDownloads.formatBytes(item.bytes))
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
        }
        .opacity(item.isHidden ? 0.55 : 1)
    }
}

// MARK: - Detal elementu biblioteki

private struct LibItemDetailView: View {
    var item: LibItem
    var onChanged: () -> Void

    @State private var currentHidden: Bool
    @State private var showDeleteConfirm = false
    @State private var busy = false
    @State private var errorText: String?
    @State private var player: AVPlayer?
    @Environment(\.dismiss) private var dismiss

    init(item: LibItem, onChanged: @escaping () -> Void) {
        self.item = item
        self.onChanged = onChanged
        _currentHidden = State(initialValue: item.isHidden)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                mediaView

                VStack(alignment: .leading, spacing: 6) {
                    row("Plik", item.filename)
                    row("Źródło", item.sourceLabel)
                    row("Rozmiar", LibraryDownloads.formatBytes(item.bytes))
                    if let w = item.width, let h = item.height, w > 0, h > 0 {
                        row("Wymiary", "\(w)×\(h)")
                    }
                    if !item.downloadedAt.isEmpty {
                        row("Pobrano", item.downloadedAt)
                    }
                    row("Typ", item.mediaType)
                    row("Ocena", item.rating)
                    if currentHidden {
                        row("Stan", "Ukryty")
                    }
                    if let ext = item.fileExt.isEmpty ? nil : item.fileExt {
                        row("Rozszerzenie", ext)
                    }
                }
                .font(.footnote)

                if !item.tags.isEmpty {
                    Text("Tagi").font(.headline)
                    let cols = [GridItem(.adaptive(minimum: 140), spacing: 6)]
                    LazyVGrid(columns: cols, alignment: .leading, spacing: 6) {
                        ForEach(item.tags, id: \.name) { tag in
                            Text(tag.name)
                                .font(.footnote)
                                .padding(.horizontal, 8)
                                .padding(.vertical, 5)
                                .background(Color.gray.opacity(0.25), in: RoundedRectangle(cornerRadius: 8))
                        }
                    }
                }

                if let errorText {
                    Text(errorText)
                        .font(.footnote).foregroundStyle(.red)
                }

                HStack(spacing: 10) {
                    if let url = LibraryDownloads.fullURL(for: item) {
                        ShareLink(item: url) {
                            Label("Udostępnij", systemImage: "square.and.arrow.up")
                        }
                        .buttonStyle(.bordered)
                        .disabled(busy)
                    }
                    Button {
                        Task { await toggleHidden() }
                    } label: {
                        Label(currentHidden ? "Odkryj" : "Ukryj",
                              systemImage: currentHidden ? "eye" : "eye.slash")
                    }
                    .buttonStyle(.bordered)
                    .disabled(busy)
                    Button(role: .destructive) {
                        showDeleteConfirm = true
                    } label: {
                        Label("Usuń", systemImage: "trash")
                    }
                    .buttonStyle(.bordered)
                    .disabled(busy)
                }
                if busy {
                    ProgressView()
                }
            }
            .padding()
        }
        .navigationTitle(item.sourceLabel)
        .navigationBarTitleDisplayMode(.inline)
        .task {
            if item.isVideo, player == nil, let url = LibraryDownloads.fullURL(for: item) {
                player = AVPlayer(url: url)
            }
        }
        .alert("Usunąć plik?", isPresented: $showDeleteConfirm) {
            Button("Usuń", role: .destructive) { Task { await deleteItem() } }
            Button("Anuluj", role: .cancel) {}
        } message: {
            Text("Plik „\(item.filename)” zostanie usunięty z biblioteki na komputerze. Tej operacji nie można cofnąć.")
        }
    }

    @ViewBuilder
    private var mediaView: some View {
        if item.isVideo {
            if let player {
                VideoPlayer(player: player)
                    .frame(height: 280)
                    .clipShape(RoundedRectangle(cornerRadius: 12))
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity)
                    .frame(height: 280)
            }
        } else {
            AsyncImage(url: LibraryDownloads.fullURL(for: item)) { phase in
                switch phase {
                case .success(let image):
                    image.resizable().scaledToFit()
                case .failure:
                    ZStack {
                        Color.gray.opacity(0.25)
                        Image(systemName: "photo")
                            .font(.largeTitle)
                            .foregroundStyle(.secondary)
                    }
                    .frame(height: 300)
                default:
                    ProgressView()
                        .frame(maxWidth: .infinity)
                        .frame(height: 300)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 12))
        }
    }

    private func row(_ label: String, _ value: String) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Text(label)
                .foregroundStyle(.secondary)
                .frame(width: 92, alignment: .leading)
            Text(value)
                .textSelection(.enabled)
            Spacer(minLength: 0)
        }
    }

    private func toggleHidden() async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        let target = !currentHidden
        if await LibraryDownloads.setHidden(uid: item.uid, hidden: target) {
            currentHidden = target
            errorText = nil
            onChanged()
        } else {
            errorText = "Nie udało się zmienić stanu ukrycia na serwerze."
        }
    }

    private func deleteItem() async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        if await LibraryDownloads.deleteItem(uid: item.uid) {
            errorText = nil
            onChanged()
            dismiss()
        } else {
            errorText = "Nie udało się usunąć pliku z biblioteki na serwerze."
        }
    }
}

// MARK: - Wiersz pobrania (job)

private struct LibJobRowView: View {
    var job: LibJob
    var onChanged: () -> Void

    @State private var busy = false

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            thumb
                .frame(width: 56, height: 56)
                .clipShape(RoundedRectangle(cornerRadius: 8))

            VStack(alignment: .leading, spacing: 3) {
                Text(job.filename ?? job.uid)
                    .font(.subheadline)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Text("\(job.statusLabel) · \(job.source)")
                    .font(.caption)
                    .foregroundStyle(.secondary)

                if let fraction = job.fractionDone, let total = job.totalBytes ?? job.estimatedBytes {
                    ProgressView(value: fraction)
                    Text(progressText(total: total))
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                } else if let done = job.bytes, done > 0 {
                    Text(LibraryDownloads.formatBytes(done))
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }

                if let error = job.error, !error.isEmpty {
                    Text(error)
                        .font(.caption2)
                        .foregroundStyle(.red)
                        .lineLimit(3)
                }

                if job.canCancel || job.canRetry {
                    HStack(spacing: 8) {
                        if job.canCancel {
                            Button("Anuluj") { Task { await cancel() } }
                                .buttonStyle(.bordered)
                                .controlSize(.small)
                                .disabled(busy)
                        }
                        if job.canRetry {
                            Button("Ponów") { Task { await retry() } }
                                .buttonStyle(.bordered)
                                .controlSize(.small)
                                .disabled(busy)
                        }
                        if busy { ProgressView() }
                    }
                    .padding(.top, 2)
                }
            }
        }
        .padding(.vertical, 4)
    }

    @ViewBuilder
    private var thumb: some View {
        AsyncImage(url: LibraryDownloads.resolveURL(job.previewUrl)) { phase in
            switch phase {
            case .success(let image):
                image.resizable().scaledToFill()
            case .failure:
                placeholder
            default:
                placeholder
            }
        }
    }

    private var placeholder: some View {
        ZStack {
            Color.gray.opacity(0.3)
            Image(systemName: job.mediaType?.lowercased() == "video" ? "film" : "photo")
                .foregroundStyle(.secondary)
        }
    }

    private func progressText(total: UInt64) -> String {
        let done = job.bytes ?? 0
        let percent = total > 0 ? Int(Double(done) / Double(total) * 100) : 0
        return "\(LibraryDownloads.formatBytes(done)) / \(LibraryDownloads.formatBytes(total)) (\(percent)%)"
    }

    private func cancel() async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        _ = await LibraryDownloads.cancelJob(id: job.id)
        onChanged()
    }

    private func retry() async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        _ = await LibraryDownloads.retryJob(id: job.id)
        onChanged()
    }
}
