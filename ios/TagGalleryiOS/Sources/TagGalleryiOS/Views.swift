import SwiftUI
import UIKit
import Photos
import AVKit
import LocalAuthentication

@MainActor
final class FavoritesStore: ObservableObject {
    @Published private(set) var posts: [PostData] = [] {
        didSet { persist() }
    }

    init() {
        if let data = UserDefaults.standard.data(forKey: "favorites"),
           let decoded = try? JSONDecoder().decode([PostData].self, from: data) {
            posts = decoded
        }
    }

    func contains(_ post: PostData) -> Bool { posts.contains { $0.uid == post.uid } }

    func toggle(_ post: PostData) {
        if let i = posts.firstIndex(where: { $0.uid == post.uid }) {
            posts.remove(at: i)
            Task { await APIClient.shared.setFavorite(post, on: false) }
        } else {
            posts.insert(post, at: 0)
            Task { await APIClient.shared.setFavorite(post, on: true) }
        }
    }

    private func persist() {
        if let data = try? JSONEncoder().encode(posts) {
            UserDefaults.standard.set(data, forKey: "favorites")
        }
    }
}

struct RootView: View {
    @AppStorage("ageAccepted") private var ageAccepted = false
    @AppStorage("faceIDLock") private var faceIDLock = false
    // Wartość początkowa liczona raz przy starcie: włączenie przełącznika
    // w Ustawieniach w trakcie sesji NIE wyrzuca od razu do blokady.
    @State private var unlocked: Bool = !UserDefaults.standard.bool(forKey: "faceIDLock")
    @AppStorage("tg_ios_autolock_min") private var autolockMin = 0
    @Environment(\.scenePhase) private var scenePhase
    @State private var backgroundedAt: Date?
    @State private var showFaceIDPrompt = false

    var body: some View {
        ZStack {
            Group {
                if ageAccepted {
                    if faceIDLock && !unlocked {
                        LockView { unlocked = true }
                    } else {
                        MainTabsView()
                    }
                } else {
                    AgeGateView { ageAccepted = true }
                }
            }
            .task { DualSenseBridge.shared.start() }
        .onAppear {
            if ageAccepted, UserDefaults.standard.object(forKey: "faceIDLock") == nil, UserDefaults.standard.object(forKey: "tg_faceid_onboarded") == nil {
                showFaceIDPrompt = true
            }
        }
        .onChange(of: ageAccepted) { _, _ in
            if ageAccepted, UserDefaults.standard.object(forKey: "faceIDLock") == nil, UserDefaults.standard.object(forKey: "tg_faceid_onboarded") == nil {
                showFaceIDPrompt = true
            }
        }

            // Rozmycie w przełączniku aplikacji: podgląd tylko dla nas.
            if scenePhase != .active {
                Color.black.ignoresSafeArea()
                VStack(spacing: 8) {
                    Image(systemName: "lock.fill").font(.largeTitle)
                    Text("Tag Gallery").font(.headline)
                }
            }
        }
        .onChange(of: scenePhase) { _, phase in
            if phase == .background || phase == .inactive {
                backgroundedAt = Date()
            } else if phase == .active {
                if faceIDLock, autolockMin > 0, let bg = backgroundedAt,
                   Date().timeIntervalSince(bg) > TimeInterval(autolockMin * 60) {
                    unlocked = false
                }
                backgroundedAt = nil
            }
        }
        .alert("Blokada Face ID", isPresented: $showFaceIDPrompt) {
            Button("Włącz") {
                faceIDLock = true
                UserDefaults.standard.set(true, forKey: "tg_faceid_onboarded")
            }
            Button("Pomiń", role: .cancel) {
                UserDefaults.standard.set(true, forKey: "tg_faceid_onboarded")
            }
        } message: {
            Text("Od następnego uruchomienia aplikacja będzie wymagała Face ID lub kodu blokady. Zmienisz to w Ustawienia → Prywatność.")
        }
    }
}

struct LockView: View {
    var onUnlock: () -> Void
    @State private var authenticating = false

    var body: some View {
        VStack(spacing: 16) {
            Image(systemName: "faceid")
                .font(.system(size: 56))
            Text("Tag Gallery jest zablokowana")
                .font(.title3.bold())
            Button("Odblokuj") { authenticate() }
                .buttonStyle(.borderedProminent).frame(minHeight: 44)
                .disabled(authenticating)
        }
        .padding(28)
        .task { authenticate() }
    }

    private func authenticate() {
        guard !authenticating else { return }
        let context = LAContext()
        var error: NSError?
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &error) else {
            // Brak Face ID/Touch ID i brak kodu blokady — nie blokujemy użytkownika.
            onUnlock()
            return
        }
        authenticating = true
        context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: "Odblokuj Tag Gallery") { success, _ in
            DispatchQueue.main.async {
                authenticating = false
                if success { onUnlock() }
            }
        }
    }
}

struct AgeGateView: View {
    var onAccept: () -> Void
    @State private var declined = false

    var body: some View {
      ScrollView {
        VStack(spacing: 16) {
            Text("18+").font(.headline).padding(.horizontal, 10).padding(.vertical, 4)
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color.red, lineWidth: 2))
            Text("Treści dla dorosłych").font(.title2.bold())
            Text("Ta aplikacja wyszukuje i porządkuje treści z zewnętrznych serwisów. Wchodząc, potwierdzasz ukończone 18 lat.")
                .multilineTextAlignment(.center).foregroundStyle(.secondary)
            Button("Mam ukończone 18 lat — wejdź") { onAccept() }
                .buttonStyle(.borderedProminent).frame(minHeight: 44)
            Button("Nie mam 18 lat") { declined = true }
                .buttonStyle(.bordered).frame(minHeight: 44)
            if declined {
                Text("Ta aplikacja jest przeznaczona wyłącznie dla osób pełnoletnich.")
                    .foregroundStyle(.red).font(.footnote)
            }
        }
        .padding(28)
        .liquidGlass(cornerRadius: 24)
        .padding(.horizontal, 16)
      }
    }
}

struct MainTabsView: View {
    @StateObject private var favorites = FavoritesStore()
    @State private var tab = 0
    @AppStorage("tg_ios_ai_name") private var aiNameStored = ""
    private var aiTabName: String {
        let t = aiNameStored.trimmingCharacters(in: .whitespacesAndNewlines)
        return t.isEmpty ? "AI" : String(t.prefix(24))
    }

    var body: some View {
        TabView(selection: $tab) {
            SearchView(favorites: favorites)
                .tabItem { Label("Szukaj", systemImage: "magnifyingglass") }.tag(0)
            FavoritesView(favorites: favorites)
                .tabItem { Label("Ulubione", systemImage: "heart") }.tag(1)
                .onReceive(NotificationCenter.default.publisher(for: Notification.Name("TagGalleryOpenTag"))) { _ in tab = 0 }
            ZuzaChatView()
                .tabItem { Label(aiTabName, systemImage: "bubble.left.and.bubble.right") }.tag(2)
            LibraryDownloadsView()
                .tabItem { Label("Biblioteka", systemImage: "folder") }.tag(3)
            MeasureView()
                .tabItem { Label("Miara", systemImage: "ruler") }.tag(4)
            SettingsView()
                .tabItem { Label("Ustawienia", systemImage: "gearshape") }.tag(5)
        }
        .preferredColorScheme(.dark)
        .sensoryFeedback(.selection, trigger: tab)
    }
}

struct SearchView: View {
    @ObservedObject var favorites: FavoritesStore
    @StateObject private var client = APIClient.shared
    @State private var query = ""
    @State private var posts: [PostData] = []
    @State private var page = 1
    @State private var hasMore = false
    @State private var loading = false
    @State private var searchedOnce = false
    @State private var searchNotes: [String] = []
    @ObservedObject private var gamification = GamificationStore.shared
    @State private var showStory = false
    @State private var storyPosts: [PostData] = []
    @State private var storyStartIndex = 0
    @FocusState private var searchFocused: Bool

    private let columns = [GridItem(.adaptive(minimum: 170), spacing: 8)]

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                HStack(spacing: 8) {
                    TextField("Tagi PL/EN…", text: $query).frame(minHeight: 44).focused($searchFocused)
                        .textFieldStyle(.roundedBorder)
                        .submitLabel(.search)
                        .onSubmit { Task { await runSearch(reset: true) } }
                    Button("Szukaj") { Task { await runSearch(reset: true) } }
                        .buttonStyle(.borderedProminent).frame(minHeight: 44)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .liquidGlass(cornerRadius: 16)
                .padding(.horizontal, 12)
                .padding(.top, 8)
                .padding(.bottom, 4)

                if !searchNotes.isEmpty {
                    Text(searchNotes.joined(separator: " "))
                        .font(.footnote).foregroundStyle(.orange)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 12)
                }

                HStack(spacing: 12) {
                    Text("🔥 \(Int(gamification.heatDisplay))%")
                        .font(.footnote.bold())
                        .foregroundStyle(.orange)
                    Spacer()
                    Button("▶ Story") {
                        guard !posts.isEmpty else { return }
                        storyPosts = posts
                        storyStartIndex = 0
                        showStory = true
                    }
                    .buttonStyle(.bordered)
                    .disabled(posts.isEmpty)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 4)

                CreatorCardView(onSearch: { tags in
                    query = tags
                    Task { await runSearch(reset: true) }
                }, onPlaySequence: { steps in
                    guard let first = steps.first else { return }
                    query = first
                    Task {
                        await runSearch(reset: true)
                        storyPosts = posts
                        storyStartIndex = 0
                        showStory = true
                    }
                })
                .padding(.horizontal, 12)

                if loading && posts.isEmpty {
                    ProgressView("Wczytywanie…").frame(maxHeight: .infinity)
                } else if posts.isEmpty && searchedOnce {
                    ContentUnavailableView("Brak wyników", systemImage: "magnifyingglass", description: Text("Spróbuj innych słów albo poluzuj filtry w Ustawieniach."))
                } else {
                    ScrollView {
                        LazyVGrid(columns: columns, spacing: 8) {
                            ForEach(posts) { post in
                                NavigationLink(value: post) {
                                    PostTile(post: post, isFavorite: favorites.contains(post), onToggleFavorite: { favorites.toggle(post) })
                                }
                                .buttonStyle(.plain)
                            }
                        }
                        .padding(8)
                        if hasMore {
                            Button("Pokaż więcej") { Task { await runSearch(reset: false) } }
                                .padding()
                        }
                    }
                }
            }
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Toggle("Incognito (tylko safe)", isOn: $client.incognito)
                        Section("Treści AI") {
                            Button { client.aiFilter = "all" } label: { Label("Wszystkie", systemImage: client.aiFilter == "all" ? "checkmark.circle.fill" : "circle") }
                            Button { client.aiFilter = "noai" } label: { Label("Bez AI", systemImage: client.aiFilter == "noai" ? "checkmark.circle.fill" : "circle") }
                            Button { client.aiFilter = "onlyai" } label: { Label("Tylko AI", systemImage: client.aiFilter == "onlyai" ? "checkmark.circle.fill" : "circle") }
                        }
                    } label: {
                        Label("Filtry", systemImage: "line.3.horizontal.decrease.circle")
                    }
                }
            }
            .toolbar {
                ToolbarItemGroup(placement: .keyboard) {
                    Spacer()
                    Button("Gotowe") { searchFocused = false }
                }
            }
            .navigationTitle("Tag Gallery")
            .navigationDestination(for: PostData.self) { post in
                PostDetailView(post: post, favorites: favorites, onTagTap: { tag in
                    query = query.isEmpty ? tag : "\(query) \(tag)"
                    Task { await runSearch(reset: true) }
                })
            }
            .onReceive(NotificationCenter.default.publisher(for: Notification.Name("TagGalleryOpenTag"))) { note in
                if let tag = note.object as? String {
                    query = tag
                    Task { await runSearch(reset: true) }
                }
            }
            .task { if !searchedOnce { await runSearch(reset: true) } }
            .fullScreenCover(isPresented: $showStory) {
                StoryView(
                    posts: storyPosts,
                    startIndex: storyStartIndex,
                    onClose: { showStory = false },
                    onFavorite: { post in favorites.toggle(post) },
                    onSequenceEnd: {
                        let idx = GamificationStore.shared.sequenceIndex
                        let steps = GamificationStore.shared.sequenceSteps
                        guard idx >= 0, idx < steps.count else { return }
                        query = steps[idx]
                        Task {
                            await runSearch(reset: true)
                            storyPosts = posts
                        }
                    }
                )
            }
        }
    }

    private func runSearch(reset: Bool) async {
        if loading { return }
        loading = true
        defer { loading = false }
        if reset { page = 1 }
        do {
            let resp = try await client.search(query: query, page: page)
            if reset {
                posts = resp.items
            } else {
                let known = Set(posts.map(\.uid))
                posts += resp.items.filter { !known.contains($0.uid) }
                page += 1
            }
            hasMore = resp.hasMore ?? false
            searchNotes = resp.notes ?? []
            if reset { GamificationStore.shared.bumpHeat(3) }
            if let first = resp.items.first { DualSenseBridge.shared.pulseForSource(first.source) }
            searchedOnce = true
        } catch {
            searchedOnce = true
        }
    }
}

private extension View {
    /// Liquid Glass (iOS 26+) z fallbackiem do ultraThinMaterial na starszych systemach.
    @ViewBuilder
    func liquidGlass(cornerRadius: CGFloat = 10) -> some View {
        if #available(iOS 26.0, *) {
            self.glassEffect(.regular.tint(Color.white.opacity(0.08)), in: RoundedRectangle(cornerRadius: cornerRadius))
        } else {
            // Fallback < iOS 26: material + swiatlo krawedzi (imitacja szkla).
            self.background(
                ZStack {
                    RoundedRectangle(cornerRadius: cornerRadius).fill(.ultraThinMaterial)
                    RoundedRectangle(cornerRadius: cornerRadius)
                        .strokeBorder(
                            LinearGradient(
                                colors: [Color.white.opacity(0.45), Color.white.opacity(0.08)],
                                startPoint: .topLeading, endPoint: .bottomTrailing
                            ),
                            lineWidth: 1
                        )
                    RoundedRectangle(cornerRadius: cornerRadius)
                        .fill(LinearGradient(colors: [Color.white.opacity(0.16), Color.clear], startPoint: .top, endPoint: .center))
                }
            )
        }
    }

    @ViewBuilder
    func liquidTileBackground() -> some View {
        if #available(iOS 26.0, *) {
            self.glassEffect(.regular.tint(Color.pink.opacity(0.16)).interactive(), in: RoundedRectangle(cornerRadius: 10))
        } else {
            liquidGlass(cornerRadius: 10)
        }
    }
}

struct PostTile: View {
    var post: PostData
    var isFavorite: Bool
    var onToggleFavorite: (() -> Void)? = nil
    @Environment(\.openURL) private var openURL

    var body: some View {
        GeometryReader { geo in
        ZStack(alignment: .bottomLeading) {
            AsyncImage(url: URL(string: post.previewUrl ?? post.fileUrl ?? "")) { image in
                image.resizable().scaledToFill()
            } placeholder: {
                Color.gray.opacity(0.3)
            }
            .frame(width: geo.size.width, height: 160)
            .clipped()

            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 4) {
                    Text(post.sourceLabel ?? post.source).font(.caption2.bold())
                    if isFavorite { Image(systemName: "heart.fill").foregroundStyle(.red).font(.caption2) }
                    Spacer()
                    Text(post.rating ?? "").font(.caption2)
                }
                if let w = post.width, let h = post.height {
                    Text("\(w)×\(h)").font(.caption2).foregroundStyle(.secondary)
                }
            }
            .padding(6)
            .frame(maxWidth: .infinity, alignment: .leading)
            .liquidTileBackground()
        }
        .frame(width: geo.size.width, height: 160)
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .contextMenu {
            // Menu pokazujemy zawsze (kopiowanie/oryginał działają niezależnie);
            // pozycja ulubionych tylko, gdy wywołanie dostarczyło handler.
            if let onToggleFavorite {
                Button { onToggleFavorite() } label: {
                    Label(isFavorite ? "Usuń z ulubionych" : "Dodaj do ulubionych",
                          systemImage: isFavorite ? "heart.fill" : "heart")
                }
            }
            if let tags = post.tags, !tags.isEmpty {
                Button {
                    UIPasteboard.general.string = tags.map(\.name).joined(separator: " ")
                } label: {
                    Label("Kopiuj tagi", systemImage: "doc.on.doc")
                }
            }
            if let u = post.fileUrl, let url = URL(string: u) {
                Button { openURL(url) } label: {
                    Label("Otwórz oryginał", systemImage: "safari")
                }
            }
        }
        }
        .frame(height: 160)
    }
}

struct PostDetailView: View {
    var post: PostData
    @ObservedObject var favorites: FavoritesStore
    var onTagTap: (String) -> Void
    @Environment(\.openURL) private var openURL
    @Environment(\.dismiss) private var dismiss
    @State private var favoriteToggleCounter = 0
    @State private var savingPhoto = false
    @State private var photoMsg: String?
    @State private var player: AVPlayer?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                if isWebmPost {
                    VStack(alignment: .leading, spacing: 8) {
                        AsyncImage(url: URL(string: post.previewUrl ?? post.fileUrl ?? "")) { image in
                            image.resizable().scaledToFit()
                        } placeholder: {
                            ProgressView().frame(height: 240)
                        }
                        .clipShape(RoundedRectangle(cornerRadius: 12))
                        Label("Film w formacie WebM — odtwarzacz iOS go nie obsługuje. Otwórz oryginał w Safari (przycisk poniżej).", systemImage: "exclamationmark.triangle.fill")
                            .font(.footnote).foregroundStyle(.orange)
                    }
                } else if isVideoPost {
                    if let player {
                        VideoPlayer(player: player)
                            .frame(height: 300)
                            .clipShape(RoundedRectangle(cornerRadius: 12))
                    } else {
                        ProgressView().frame(height: 300)
                    }
                } else {
                    AsyncImage(url: URL(string: post.fileUrl ?? post.previewUrl ?? "")) { image in
                        image.resizable().scaledToFit()
                    } placeholder: {
                        ProgressView().frame(height: 300)
                    }
                    .clipShape(RoundedRectangle(cornerRadius: 12))
                }

                ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) {
                    Button {
                        favorites.toggle(post)
                        favoriteToggleCounter += 1
                        GamificationStore.shared.bumpHeat(4)
                        DualSenseBridge.shared.pulseFavorite()
                    } label: {
                        Label(favorites.contains(post) ? "W ulubionych" : "Dodaj do ulubionych",
                              systemImage: favorites.contains(post) ? "heart.fill" : "heart")
                    }
                    .buttonStyle(.bordered)

                    if let u = post.fileUrl, let url = URL(string: u) {
                        ShareLink(item: url) { Label("Udostępnij / pobierz", systemImage: "square.and.arrow.up") }
                            .buttonStyle(.bordered)
                        Button {
                            openURL(url)
                        } label: { Label("Oryginał", systemImage: "safari") }
                        .buttonStyle(.bordered)
                        if !APIClient.shared.serverURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                            Button {
                                Task { _ = await LibraryDownloads.download(post: post) }
                            } label: { Label("Pobierz na serwer", systemImage: "square.and.arrow.down") }
                            .buttonStyle(.bordered)
                        }
                    }
                }

                }
                // Zapis do biblioteki Zdjęć (PhotoSaver w NativeHelpers.swift).
                // Wymaga NSPhotoLibraryAddUsageDescription w Info.plist (dopisuje main-agent).
                if post.fileUrl != nil || post.previewUrl != nil {
                    Button {
                        Task { await saveToPhotos() }
                    } label: {
                        if savingPhoto {
                            HStack(spacing: 8) { ProgressView(); Text("Zapisywanie…") }
                        } else {
                            Label("Zapisz do Zdjęć", systemImage: "photo.badge.plus")
                        }
                    }
                    .buttonStyle(.bordered)
                    .disabled(savingPhoto)
                    .frame(minHeight: 44)
                }
                if let tags = post.tags, !tags.isEmpty {
                    Text("Tagi").font(.headline)
                    let cols = [GridItem(.adaptive(minimum: 150), spacing: 6)]
                    LazyVGrid(columns: cols, alignment: .leading, spacing: 6) {
                        ForEach(tags, id: \.name) { tag in
                            Button(tag.name) {
                                onTagTap(tag.name)
                                dismiss()
                            }
                            .buttonStyle(.bordered)
                            .frame(minHeight: 44)
                        }
                    }
                }

                Text("\(post.sourceLabel ?? post.source) · \(post.uid) · \(post.rating ?? "")\(post.score.map { " · score \($0)" } ?? "")")
                    .font(.footnote).foregroundStyle(.secondary)
            }
            .padding()
        }
        .navigationTitle(post.sourceLabel ?? post.source)
        .navigationBarTitleDisplayMode(.inline)
        .task {
            DualSenseBridge.shared.pulseForPost(post)
            GamificationStore.shared.bumpHeat(5)
            preparePlayerIfVideo()
        }
        .onDisappear { player?.pause() }
        .sensoryFeedback(.impact(weight: .medium), trigger: favoriteToggleCounter)
        .alert("Zdjęcia", isPresented: Binding(get: { photoMsg != nil }, set: { if !$0 { photoMsg = nil } })) {
            Button("OK", role: .cancel) { photoMsg = nil }
        } message: {
            Text(photoMsg ?? "")
        }
    }

    private var fileExtension: String {
        URL(string: post.fileUrl ?? "")?.pathExtension.lowercased() ?? ""
    }

    private var isVideoPost: Bool {
        ["mp4", "mov", "webm", "m4v"].contains(fileExtension)
            || (post.mediaType?.lowercased().contains("video") ?? false)
    }

    private var isWebmPost: Bool { fileExtension == "webm" }

    /// Zdalne http -> https (ATS blokuje czysty http do CDN-ów); adresy lokalne bez zmian.
    private func playableURL() -> URL? {
        guard let s = post.fileUrl ?? post.previewUrl, var comps = URLComponents(string: s) else { return nil }
        let host = (comps.host ?? "").lowercased()
        let isLocal = host == "localhost" || host.hasSuffix(".local")
            || host.hasPrefix("192.168.") || host.hasPrefix("10.")
            || (16...31).contains(where: { host.hasPrefix("172.\($0).") })
        if comps.scheme == "http", !isLocal { comps.scheme = "https" }
        return comps.url
    }

    private func preparePlayerIfVideo() {
        guard isVideoPost, !isWebmPost, player == nil, let url = playableURL() else { return }
        let p = AVPlayer(url: url)
        player = p
        p.play()
    }

    private func saveToPhotos() async {
        guard !savingPhoto else { return }
        savingPhoto = true
        defer { savingPhoto = false }
        guard let urlString = post.fileUrl ?? post.previewUrl, let url = URL(string: urlString) else {
            photoMsg = "Brak adresu pliku do zapisania."
            return
        }
        guard await PhotoSaver.requestAddOnly() else {
            photoMsg = "Brak uprawnień do dodawania do Zdjęć. Zezwól w Ustawieniach iOS → Prywatność i ochrona → Zdjęcia → Tag Gallery."
            return
        }
        let ext = url.pathExtension.lowercased()
        let isVideo = ["mp4", "mov", "webm", "m4v"].contains(ext)
            || (post.mediaType?.lowercased().contains("video") ?? false)
        do {
            if isVideo {
                if ext == "webm" {
                    photoMsg = "Format WebM nie jest obsługiwany przez Zdjęcia iOS — użyj przycisku „Pobierz na serwer”, aby zapisać plik na komputerze."
                    return
                }
                let (tempURL, _) = try await URLSession.shared.download(from: url)
                let fileExt = ["mp4", "mov", "m4v"].contains(ext) ? ext : "mp4"
                let dest = FileManager.default.temporaryDirectory
                    .appendingPathComponent("taggallery_\(post.uid.replacingOccurrences(of: "/", with: "_")).\(fileExt)")
                try? FileManager.default.removeItem(at: dest)
                try FileManager.default.copyItem(at: tempURL, to: dest)
                defer { try? FileManager.default.removeItem(at: dest) }
                let ok = await PhotoSaver.saveVideo(fileURL: dest)
                photoMsg = ok ? "Zapisano wideo do Zdjęć." : "Nie udało się zapisać wideo do Zdjęć."
            } else {
                let (data, _) = try await URLSession.shared.data(from: url)
                let ok = await PhotoSaver.saveImage(data)
                photoMsg = ok ? "Zapisano do Zdjęć." : "Nie udało się zapisać do Zdjęć."
            }
        } catch {
            photoMsg = "Błąd pobierania: \(error.localizedDescription)"
        }
    }
}

struct FavoritesView: View {
    @ObservedObject var favorites: FavoritesStore
    private let columns = [GridItem(.adaptive(minimum: 170), spacing: 8)]

    var body: some View {
        NavigationStack {
            Group {
                if favorites.posts.isEmpty {
                    ContentUnavailableView("Brak ulubionych", systemImage: "heart", description: Text("Serce na karcie posta zapisuje go tutaj."))
                } else {
                    ScrollView {
                        LazyVGrid(columns: columns, spacing: 8) {
                            ForEach(favorites.posts) { post in
                                NavigationLink(value: post) {
                                    PostTile(post: post, isFavorite: true, onToggleFavorite: { favorites.toggle(post) })
                                }
                                .buttonStyle(.plain)
                            }
                        }
                        .padding(8)
                    }
                }
            }
            .navigationTitle("Ulubione")
            .navigationDestination(for: PostData.self) { post in
                PostDetailView(post: post, favorites: favorites, onTagTap: { tag in
                    NotificationCenter.default.post(name: Notification.Name("TagGalleryOpenTag"), object: tag)
                })
            }
        }
    }
}

struct SettingsView: View {
    @StateObject private var client = APIClient.shared
    @StateObject private var bridge = DualSenseBridge.shared
    @ObservedObject private var gamification = GamificationStore.shared
    @FocusState private var fieldFocused: Bool
    @AppStorage("faceIDLock") private var faceLock = false
    @AppStorage("tg_ios_autolock_min") private var autolockMin = 0

    var body: some View {
        NavigationStack {
            Form {
                Section("Serwer Tag Gallery") {
                    TextField("Adres, np. http://192.168.1.50:3037", text: $client.serverURL).focused($fieldFocused)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                    SecureField("Token (jeśli serwer go wymaga)", text: $client.token).focused($fieldFocused)
                    Button("Wykryj serwer w LAN") { client.rediscoverServer() }
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                    Text("Pusty adres = tryb standalone: telefon pobiera wyniki bezpośrednio ze źródeł booru (słownik PL→EN wbudowany). Serwer PC jest opcjonalny — daje Pornhub, bibliotekę plików i synchronizację ulubionych (adres LAN serwera, np. tag-gallery serve --host 0.0.0.0 --token …).")
                        .font(.footnote).foregroundStyle(.secondary)
                }
                // Filtry (incognito + AI) mieszkają teraz w menu „Filtry” przy szukaniu.
                Section("Profil fetyszy") {
                    FetishProfileSectionView()
                }
                Section("Prywatność") {
                    Toggle("Blokada Face ID / kod blokady", isOn: $faceLock)
                    Toggle("Reżyser Zuzy w Story", isOn: $gamification.directorOn)
                    Picker("Autoblokada po powrocie (min)", selection: $autolockMin) {
                        Text("wył.").tag(0)
                        Text("1 min").tag(1)
                        Text("5 min").tag(5)
                        Text("15 min").tag(15)
                    }
                    Text("Blokada aktywuje się od następnego uruchomienia aplikacji.")
                        .font(.footnote).foregroundStyle(.secondary)
                }
                Section("DualSense") {
                    Toggle("Haptyka DualSense + telefon", isOn: $bridge.enabled)
                    Text(bridge.connectedName.map { "Podłączony: \($0)" } ?? "Brak pada — połącz DualSense przez Bluetooth w Ustawieniach iOS, po czym pojawi się tu automatycznie.")
                        .font(.footnote).foregroundStyle(.secondary)
                    Text("Przyciski pada (Cross/Kwadrat/R1 itd.) odpalają haptykę telefonu i kontrolera.")
                        .font(.footnote).foregroundStyle(.secondary)
                }
                Section("O aplikacji") {
                    Text("Tag Gallery iOS — standalone (bezpośrednie źródła: Danbooru, e621, Gelbooru, Rule34, Safebooru, Konachan, Yandere) albo klient serwera PC. Pobieranie plików odbywa się przez Udostępnij/Pobierz na karcie posta.")
                        .font(.footnote).foregroundStyle(.secondary)
                }
            }
            .toolbar {
                ToolbarItemGroup(placement: .keyboard) {
                    Spacer()
                    Button("Gotowe") { fieldFocused = false }
                }
            }
            .navigationTitle("Ustawienia")
        }
    }
}
