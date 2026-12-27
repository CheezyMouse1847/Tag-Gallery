import SwiftUI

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

    var body: some View {
        if ageAccepted {
            MainTabsView()
        } else {
            AgeGateView { ageAccepted = true }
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
      }
    }
}

struct MainTabsView: View {
    @StateObject private var favorites = FavoritesStore()
    @State private var tab = 0

    var body: some View {
        TabView(selection: $tab) {
            SearchView(favorites: favorites)
                .tabItem { Label("Szukaj", systemImage: "magnifyingglass") }.tag(0)
            FavoritesView(favorites: favorites)
                .tabItem { Label("Ulubione", systemImage: "heart") }.tag(1)
                .onReceive(NotificationCenter.default.publisher(for: Notification.Name("TagGalleryOpenTag"))) { _ in tab = 0 }
            SettingsView()
                .tabItem { Label("Ustawienia", systemImage: "gearshape") }.tag(2)
        }
        .preferredColorScheme(.dark)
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
                .padding(12)

                if !searchNotes.isEmpty {
                    Text(searchNotes.joined(separator: " "))
                        .font(.footnote).foregroundStyle(.orange)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 12)
                }

                if loading && posts.isEmpty {
                    ProgressView("Wczytywanie…").frame(maxHeight: .infinity)
                } else if posts.isEmpty && searchedOnce {
                    ContentUnavailableView("Brak wyników", systemImage: "magnifyingglass", description: Text("Spróbuj innych słów albo poluzuj filtry w Ustawieniach."))
                } else {
                    ScrollView {
                        LazyVGrid(columns: columns, spacing: 8) {
                            ForEach(posts) { post in
                                NavigationLink(value: post) {
                                    PostTile(post: post, isFavorite: favorites.contains(post))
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
            searchedOnce = true
        } catch {
            searchedOnce = true
        }
    }
}

private extension View {
    /// Liquid Glass (iOS 26+) z fallbackiem do ultraThinMaterial na starszych systemach.
    @ViewBuilder
    func liquidTileBackground() -> some View {
        if #available(iOS 26.0, *) {
            self.glassEffect(.regular, in: RoundedRectangle(cornerRadius: 10))
        } else {
            self.background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 10))
        }
    }
}

struct PostTile: View {
    var post: PostData
    var isFavorite: Bool

    var body: some View {
        ZStack(alignment: .bottomLeading) {
            AsyncImage(url: URL(string: post.previewUrl ?? post.fileUrl ?? "")) { image in
                image.resizable().scaledToFill()
            } placeholder: {
                Color.gray.opacity(0.3)
            }
            .frame(height: 160)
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
        .clipShape(RoundedRectangle(cornerRadius: 10))
    }
}

struct PostDetailView: View {
    var post: PostData
    @ObservedObject var favorites: FavoritesStore
    var onTagTap: (String) -> Void
    @Environment(\.openURL) private var openURL
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                AsyncImage(url: URL(string: post.fileUrl ?? post.previewUrl ?? "")) { image in
                    image.resizable().scaledToFit()
                } placeholder: {
                    ProgressView().frame(height: 300)
                }
                .clipShape(RoundedRectangle(cornerRadius: 12))

                ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) {
                    Button {
                        favorites.toggle(post)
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
                    }
                }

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
                                    PostTile(post: post, isFavorite: true)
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
    @FocusState private var fieldFocused: Bool

    var body: some View {
        NavigationStack {
            Form {
                Section("Serwer Tag Gallery") {
                    TextField("Adres, np. http://192.168.1.50:3037", text: $client.serverURL).focused($fieldFocused)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                    SecureField("Token (jeśli serwer go wymaga)", text: $client.token).focused($fieldFocused)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                    Text("Pusty adres = tryb standalone: telefon pobiera wyniki bezpośrednio ze źródeł booru (słownik PL→EN wbudowany). Serwer PC jest opcjonalny — daje Pornhub, bibliotekę plików i synchronizację ulubionych (adres LAN serwera, np. tag-gallery serve --host 0.0.0.0 --token …).")
                        .font(.footnote).foregroundStyle(.secondary)
                }
                Section("Filtry") {
                    Toggle("Tryb incognito (tylko safe)", isOn: $client.incognito)
                    Picker("Treści AI", selection: $client.aiFilter) {
                        Text("Wszystkie").tag("all")
                        Text("Bez AI").tag("noai")
                        Text("Tylko AI").tag("onlyai")
                    }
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
