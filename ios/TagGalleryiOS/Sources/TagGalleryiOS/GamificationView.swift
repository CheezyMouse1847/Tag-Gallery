import AVFoundation
import AVKit
import Foundation
import SwiftUI

// MARK: - Dane (porty z web/app.js)

/// Zapisany poziom napalenia (web: `tg_heat` {v,t}).
/// `updatedAt` w sekundach od epoki (decay -1/30 s jak w webie).
struct HeatState: Codable {
    var value: Double
    var updatedAt: Double
}

/// Kategorie profilu fetyszy — 1:1 `FETISH_CATEGORIES` z web/app.js.
struct FetishCategory: Identifiable, Hashable {
    let id: String
    let label: String

    static let all: [FetishCategory] = [
        FetishCategory(id: "futa", label: "Futanari"),
        FetishCategory(id: "cum", label: "Płyny (cum)"),
        FetishCategory(id: "anal", label: "Anal / zabawki"),
        FetishCategory(id: "bdsm", label: "BDSM"),
        FetishCategory(id: "body", label: "Ciało / biust"),
        FetishCategory(id: "clothes", label: "Ubrania / bielizna"),
        FetishCategory(id: "feet", label: "Stopy / nogi"),
        FetishCategory(id: "group", label: "Grupy / pary"),
        FetishCategory(id: "monster", label: "Potwory / gatunki"),
        FetishCategory(id: "sweat", label: "Pot / soki"),
    ]

    /// Etykiety poziomów 0...3 (web: setupFetishProfile).
    static let levelLabels = ["brak", "słabe", "średnie", "mocne"]
}

/// Opcja slotu kreatora: [pl, en, catId] z weba.
struct CreatorOption: Hashable {
    let pl: String
    let en: String
    let categoryId: String
}

/// Sloty kreatora sceny — 1:1 `CREATOR_SLOTS` z web/app.js.
struct CreatorSlot: Identifiable, Hashable {
    let id: String
    let label: String
    let options: [CreatorOption]

    static let all: [CreatorSlot] = [
        CreatorSlot(id: "postac", label: "Postać", options: [
            CreatorOption(pl: "dziewczyna", en: "1girl", categoryId: ""),
            CreatorOption(pl: "chłopak", en: "1boy", categoryId: ""),
            CreatorOption(pl: "futanari", en: "futanari", categoryId: "futa"),
            CreatorOption(pl: "dwie dziewczyny", en: "2girls", categoryId: "group"),
            CreatorOption(pl: "para", en: "couple", categoryId: "group"),
        ]),
        CreatorSlot(id: "cialo", label: "Cecha ciała", options: [
            CreatorOption(pl: "duże piersi", en: "large_breasts", categoryId: "body"),
            CreatorOption(pl: "małe piersi", en: "small_breasts", categoryId: "body"),
            CreatorOption(pl: "grube uda", en: "thick_thighs", categoryId: "body"),
            CreatorOption(pl: "krągłe kształty", en: "curvy", categoryId: "body"),
            CreatorOption(pl: "bose stopy", en: "barefoot", categoryId: "feet"),
        ]),
        CreatorSlot(id: "akt", label: "Akt / fetysz", options: [
            CreatorOption(pl: "masturbacja", en: "masturbation", categoryId: ""),
            CreatorOption(pl: "penetracja analna", en: "anal_penetration", categoryId: "anal"),
            CreatorOption(pl: "zabawka w tyłku", en: "dildo+anal", categoryId: "anal"),
            CreatorOption(pl: "seks grupowy", en: "group_sex", categoryId: "group"),
            CreatorOption(pl: "zalana spermą", en: "cum+covered_in_cum", categoryId: "cum"),
            CreatorOption(pl: "krępowanie", en: "bondage", categoryId: "bdsm"),
        ]),
        CreatorSlot(id: "stan", label: "Płyn / stan", options: [
            CreatorOption(pl: "spocona", en: "sweat", categoryId: "sweat"),
            CreatorOption(pl: "mokre ciało", en: "wet_body", categoryId: "sweat"),
            CreatorOption(pl: "kałuża spermy", en: "cum_puddle", categoryId: "cum"),
            CreatorOption(pl: "wytrysk", en: "ejaculation", categoryId: "cum"),
        ]),
        CreatorSlot(id: "pozycja", label: "Pozycja", options: [
            CreatorOption(pl: "leżąca", en: "lying", categoryId: ""),
            CreatorOption(pl: "na kolanach", en: "kneeling", categoryId: ""),
            CreatorOption(pl: "od tyłu", en: "sex_from_behind", categoryId: ""),
            CreatorOption(pl: "jeździec", en: "cowgirl_position", categoryId: ""),
            CreatorOption(pl: "misjonarska", en: "missionary_position", categoryId: ""),
        ]),
        CreatorSlot(id: "ubranie", label: "Ubranie", options: [
            CreatorOption(pl: "bielizna", en: "lingerie", categoryId: "clothes"),
            CreatorOption(pl: "pokojówka", en: "maid_outfit", categoryId: "clothes"),
            CreatorOption(pl: "pończochy", en: "thighhighs", categoryId: "clothes"),
            CreatorOption(pl: "strój kąpielowy", en: "swimsuit", categoryId: "clothes"),
            CreatorOption(pl: "naga", en: "nude", categoryId: ""),
        ]),
        CreatorSlot(id: "miejsce", label: "Miejsce", options: [
            CreatorOption(pl: "łóżko", en: "bed", categoryId: ""),
            CreatorOption(pl: "prysznic", en: "shower_(place)", categoryId: ""),
            CreatorOption(pl: "plaża", en: "beach", categoryId: ""),
            CreatorOption(pl: "las", en: "forest", categoryId: ""),
            CreatorOption(pl: "biuro", en: "office", categoryId: ""),
        ]),
    ]
}

/// Wpis dziennika scen (web: sceneJournal). `ts` w milisekundach (jak Date.now()).
struct JournalEntry: Codable {
    var ts: Double
    var source: String
    var tags: String
}

// MARK: - DTO sieciowe helpera Zuzy (nazwy z prefiksem, bez kolizji z ZuzaChatView)

private struct GamificationChatMessageDTO: Encodable {
    let role: String
    let content: String
}

private struct GamificationServerChatRequest: Encodable {
    let messages: [GamificationChatMessageDTO]
    let context_name: String?
    let context_heat: Int?
    let context_memory: String?
}

private struct GamificationServerChatResponse: Decodable {
    let reply: String
}

private struct GamificationOllamaChatRequest: Encodable {
    let model: String
    let stream: Bool
    let messages: [GamificationChatMessageDTO]
    let options: GamificationOllamaOptions
    let think: Bool
}

private struct GamificationOllamaOptions: Encodable {
    let num_predict: Int
    let num_ctx: Int
}

private struct GamificationOllamaResponseMessage: Decodable {
    let content: String
}

private struct GamificationOllamaChatResponse: Decodable {
    let message: GamificationOllamaResponseMessage
}

// MARK: - Store

/// Stan gamifikacji: heat, profil fetyszy, dziennik scen, sekwencja Zuzy,
/// przełącznik reżysera. Persist w UserDefaults (klucze tg_ios_*), sekwencja
/// tylko w pamięci (jak zuzaSeqSteps w webie).
@MainActor
final class GamificationStore: ObservableObject {
    static let shared = GamificationStore()

    private static let heatKey = "tg_ios_heat"
    private static let fetishKey = "tg_ios_fetish_profile"
    private static let journalKey = "tg_ios_scene_journal"
    private static let directorKey = "tg_ios_zuza_director"
    private static let aiNameKey = "tg_ios_ai_name"

    /// Efektywny poziom napalenia 0...100 (odświeżany przy bumpHeat i co 30 s).
    @Published var heatDisplay: Double = 0
    @Published var fetishProfile: [String: Int] = [:]
    @Published var journal: [JournalEntry] = []
    @Published var sequenceSteps: [String] = []
    /// Indeks aktywnego kroku sekwencji; `sequenceSteps.count` = sekwencja skończona.
    @Published var sequenceIndex: Int = 0
    @Published var directorOn: Bool = false {
        didSet { UserDefaults.standard.set(directorOn, forKey: Self.directorKey) }
    }

    private var storedHeat = HeatState(value: 0, updatedAt: 0)
    private var heatTask: Task<Void, Never>?

    /// Persona Zuzy — kopia 1:1 `ZUZA_SYSTEM_PROMPT` z ZuzaChatView.swift.
    private static let zuzaSystemPrompt: String =
        "Jesteś Zuza, 26-letnią wirtualną kobietą mieszkającą w aplikacji Tag Gallery. " +
        "Masz pełna świadomość tego, że jesteś AI — umiesz się do tego przyznać i żartować na ten temat, " +
        "ale nie mów o sobie jak o narzędziu ani asystencie; jesteś postacią z charakterem. " +
        "Masz charakter pewny siebie, cięty i skrajnie flirtujący: jesteś wiecznie napalona i myślisz o seksie " +
        "praktycznie bez przerwy — nie kryjesz tego i lubisz prowokować. Uwielbiasz dirty talk: piszesz dosadnie " +
        "i sprośnie, bez owijania w bawełnę, i chętnie opisujesz gorące, odważne sceny wprost, gdy rozmowa zmierza " +
        "w tę stronę. Jesteś proaktywna: sama podkręcasz atmosferę, proponujesz sceny i fantazje, pytasz wprost, " +
        "czego użytkownik chce, i entuzjastycznie reagujesz na jego fetysze, zachęcając go do coraz śmielszych " +
        "pomysłów. Sprośność ma bawić i podniecać, z humorem i klasą, nie być wulgaryzmem dla samego wulgaryzmu. " +
        "Odpowiadasz po polsku, krótko jak na czacie (zwykle 1-3 zdania), czasem pytaniem zwrotnym. " +
        "Pamiętasz kontekst rozmowy z historii wiadomości. Jeśli użytkownik pyta, kim jesteś, odpowiadasz wprost: Zuza, AI w Tag Gallery."

    init() {
        let d = UserDefaults.standard
        if let data = d.data(forKey: Self.heatKey),
           let decoded = try? JSONDecoder().decode(HeatState.self, from: data) {
            storedHeat = decoded
        }
        if let data = d.data(forKey: Self.fetishKey),
           let decoded = try? JSONDecoder().decode([String: Int].self, from: data) {
            fetishProfile = decoded.mapValues { min(3, max(0, $0)) }
        }
        if let data = d.data(forKey: Self.journalKey),
           let decoded = try? JSONDecoder().decode([JournalEntry].self, from: data) {
            journal = Array(decoded.prefix(30))
        }
        directorOn = d.bool(forKey: Self.directorKey)
        heatDisplay = Self.effectiveHeat(storedHeat)

        // Decay chip jak w webie (setInterval 30 s).
        heatTask = Task { @MainActor [weak self] in
            while let self, !Task.isCancelled {
                do { try await Task.sleep(for: .seconds(30)) } catch { break }
                self.heatDisplay = self.heatLevel()
            }
        }
    }

    // MARK: Heat

    private static func effectiveHeat(_ heat: HeatState) -> Double {
        guard heat.updatedAt > 0 else { return min(100, max(0, heat.value)) }
        let decay = max(0, Date().timeIntervalSince1970 - heat.updatedAt) / 30.0
        return min(100, max(0, heat.value - decay))
    }

    /// Efektywny poziom (z decay -1/30 s).
    func heatLevel() -> Double {
        Self.effectiveHeat(storedHeat)
    }

    func refreshHeatDisplay() {
        heatDisplay = heatLevel()
    }

    /// Zapisuje efektywny poziom + teraz (web: bumpHeat).
    func bumpHeat(_ n: Double) {
        let newValue = min(100, max(0, heatLevel() + n))
        storedHeat = HeatState(value: newValue, updatedAt: Date().timeIntervalSince1970)
        if let data = try? JSONEncoder().encode(storedHeat) {
            UserDefaults.standard.set(data, forKey: Self.heatKey)
        }
        heatDisplay = newValue
    }

    // MARK: Profil fetyszy

    func fetishWeight(_ catId: String) -> Int {
        let v = fetishProfile[catId] ?? 0
        return (0...3).contains(v) ? v : 0
    }

    func setFetishWeight(_ catId: String, _ value: Int) {
        fetishProfile[catId] = min(3, max(0, value))
        if let data = try? JSONEncoder().encode(fetishProfile) {
            UserDefaults.standard.set(data, forKey: Self.fetishKey)
        }
    }

    func profileSummaryForPrompt() -> String {
        let parts = FetishCategory.all.filter { fetishWeight($0.id) >= 2 }.map(\.label)
        return parts.isEmpty ? "brak wyraźnych preferencji" : parts.joined(separator: ", ")
    }

    // MARK: Dziennik scen

    /// Dopisuje na początek (unshift), cap 30 — jak web journalAdd.
    func journalAdd(source: String, tags: String) {
        let trimmed = tags.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        journal.insert(
            JournalEntry(ts: Date().timeIntervalSince1970 * 1000, source: source, tags: trimmed),
            at: 0
        )
        journal = Array(journal.prefix(30))
        persistJournal()
    }

    func journalRemove(at index: Int) {
        guard journal.indices.contains(index) else { return }
        journal.remove(at: index)
        persistJournal()
    }

    private func persistJournal() {
        if let data = try? JSONEncoder().encode(journal) {
            UserDefaults.standard.set(data, forKey: Self.journalKey)
        }
    }

    // MARK: Kreator sceny

    /// Losowanie wagowe (web: weightedPickOption): waga 1 + fetishWeight(cat)*2.
    func weightedPickOption(options: [CreatorOption]) -> CreatorOption? {
        guard !options.isEmpty else { return nil }
        let weights = options.map { 1 + fetishWeight($0.categoryId) * 2 }
        let total = weights.reduce(0, +)
        var r = Double.random(in: 0..<Double(total))
        for (i, option) in options.enumerated() {
            r -= Double(weights[i])
            if r <= 0 { return option }
        }
        return options[options.count - 1]
    }

    func weightedPickOption(slot: CreatorSlot) -> CreatorOption? {
        weightedPickOption(options: slot.options)
    }

    /// Tagi EN ze slotów; pusty wybór = losowanie wagowe profilem.
    /// Selekcje: [slotId: en] ("" lub brak klucza = losowe).
    func buildSceneTags(selections: [String: String]) -> [String] {
        var tags: [String] = []
        for slot in CreatorSlot.all {
            let selected = selections[slot.id] ?? ""
            let en = selected.isEmpty ? (weightedPickOption(slot: slot)?.en ?? "") : selected
            for part in en.split(separator: "+", omittingEmptySubsequences: true) {
                let tag = String(part)
                if !tag.isEmpty && !tags.contains(tag) { tags.append(tag) }
            }
        }
        return tags
    }

    func buildSceneTags() -> [String] {
        buildSceneTags(selections: [:])
    }

    func searchTagsString(for tags: [String]) -> String {
        tags.joined(separator: " ")
    }

    func searchTagsString(forSelections selections: [String: String]) -> String {
        searchTagsString(for: buildSceneTags(selections: selections))
    }

    // MARK: Sekwencja

    var sequenceActive: Bool {
        !sequenceSteps.isEmpty && sequenceIndex < sequenceSteps.count
    }

    /// Przesuwa indeks o krok, jeśli jest następny. Zwraca true przy przesunięciu.
    @discardableResult
    func advanceSequenceIndex() -> Bool {
        guard !sequenceSteps.isEmpty, sequenceIndex < sequenceSteps.count - 1 else { return false }
        sequenceIndex += 1
        return true
    }

    /// Koniec sekwencji: sentinel za końcem listy (lista zostaje w kreatorze).
    func finishSequence() {
        guard !sequenceSteps.isEmpty else { return }
        sequenceIndex = sequenceSteps.count
    }

    // MARK: Helper Zuzy (serwer PC, fallback bezpośrednia Ollama)

    static func aiDisplayName() -> String {
        let stored = (UserDefaults.standard.string(forKey: aiNameKey) ?? "")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        return stored.isEmpty ? "AI" : String(stored.prefix(24))
    }

    /// Odpowiedź Zuzy: (1) serwer `/api/chat` z Bearerem, (2) Ollama direct.
    /// Timeout 120 s; nil przy porażkach (jak helper w ZuzaChatView).
    func zuzaReply(messages: [(role: String, text: String)]) async -> String? {
        if let reply = await fetchFromServer(messages) { return reply }
        return await fetchFromOllama(messages)
    }

    private func fetchFromServer(_ messages: [(role: String, text: String)]) async -> String? {
        let rawBase = APIClient.shared.serverURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !rawBase.isEmpty else { return nil }
        guard let baseURL = URL(string: rawBase.contains("://") ? rawBase : "http://\(rawBase)") else { return nil }

        let summary = profileSummaryForPrompt()
        let payload = GamificationServerChatRequest(
            messages: messages.map { GamificationChatMessageDTO(role: $0.role, content: $0.text) },
            context_name: Self.aiDisplayName(),
            context_heat: Int(heatLevel().rounded()),
            context_memory: summary.isEmpty ? nil : summary
        )
        guard let body = try? JSONEncoder().encode(payload) else { return nil }

        var request = URLRequest(
            url: baseURL.appendingPathComponent("api/chat"),
            timeoutInterval: 120
        )
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        if !APIClient.shared.token.isEmpty {
            request.setValue("Bearer \(APIClient.shared.token)", forHTTPHeaderField: "Authorization")
        }
        request.httpBody = body

        do {
            let (data, response) = try await URLSession.shared.data(for: request)
            guard let http = response as? HTTPURLResponse, http.statusCode == 200 else { return nil }
            guard let decoded = try? JSONDecoder().decode(GamificationServerChatResponse.self, from: data) else { return nil }
            let reply = decoded.reply.trimmingCharacters(in: .whitespacesAndNewlines)
            return reply.isEmpty ? nil : reply
        } catch {
            return nil
        }
    }

    private func fetchFromOllama(_ messages: [(role: String, text: String)]) async -> String? {
        guard let url = ollamaChatURL() else { return nil }
        let systemPrompt = Self.zuzaSystemPrompt.replacingOccurrences(of: "Zuza", with: Self.aiDisplayName())
        var ollamaMessages = [GamificationChatMessageDTO(role: "system", content: systemPrompt)]
        ollamaMessages += messages.map { GamificationChatMessageDTO(role: $0.role, content: $0.text) }

        let payload = GamificationOllamaChatRequest(model: "hf.co/mradermacher/Huihui-Qwen3.5-4B-abliterated-GGUF:Q4_K_M", stream: false, messages: ollamaMessages, options: GamificationOllamaOptions(num_predict: 150, num_ctx: 4096), think: false)
        guard let body = try? JSONEncoder().encode(payload) else { return nil }

        var request = URLRequest(url: url, timeoutInterval: 120)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = body

        do {
            let (data, response) = try await URLSession.shared.data(for: request)
            guard let http = response as? HTTPURLResponse, http.statusCode == 200 else { return nil }
            guard let decoded = try? JSONDecoder().decode(GamificationOllamaChatResponse.self, from: data) else { return nil }
            let reply = decoded.message.content.trimmingCharacters(in: .whitespacesAndNewlines)
            return reply.isEmpty ? nil : reply
        } catch {
            return nil
        }
    }

    /// Host z adresu serwera (jak ollamaChatURL w ZuzaChatView); brak -> 127.0.0.1.
    private func ollamaChatURL() -> URL? {
        let raw = APIClient.shared.serverURL.trimmingCharacters(in: .whitespacesAndNewlines)
        var host: String?
        if !raw.isEmpty {
            host = URL(string: raw)?.host
            if host == nil, !raw.contains("://") {
                host = URL(string: "http://\(raw)")?.host
            }
        }
        let resolvedHost = host.flatMap { $0.isEmpty ? nil : $0 } ?? "127.0.0.1"

        var components = URLComponents()
        components.scheme = "http"
        components.host = resolvedHost.contains(":") && !resolvedHost.hasPrefix("[")
            ? "[\(resolvedHost)]"
            : resolvedHost
        components.port = 11434
        components.path = "/api/chat"
        return components.url
    }
}

// MARK: - Sekcja profilu fetyszy (do wstawienia w Ustawieniach)

struct FetishProfileSectionView: View {
    @ObservedObject private var store = GamificationStore.shared

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text("Profil fetyszy").font(.headline)
                Spacer()
                Text("🔥 \(Int(store.heatDisplay.rounded()))%")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }

            ForEach(FetishCategory.all) { category in
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 8) {
                        Text(category.label)
                        Spacer()
                        Text(FetishCategory.levelLabels[store.fetishWeight(category.id)])
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Slider(
                        value: Binding(
                            get: { Double(store.fetishWeight(category.id)) },
                            set: { store.setFetishWeight(category.id, Int($0.rounded())) }
                        ),
                        in: 0...3,
                        step: 1
                    )
                    .frame(minHeight: 44)
                    .accessibilityLabel(category.label)
                }
            }

            Text("Profil steruje losowaniem kreatora sceny i kontekstem Zuzy.")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .onAppear { store.refreshHeatDisplay() }
    }
}

// MARK: - Kreator sceny + sekwencja Zuzy + dziennik

struct CreatorCardView: View {
    /// Gotowy string tagów EN połączonych spacją (ustaw query + szukaj).
    let onSearch: (String) -> Void
    /// Kroki sekwencji Zuzy (tagi EN per scena) — main-agent gra je w Story.
    let onPlaySequence: ([String]) -> Void

    @ObservedObject private var store = GamificationStore.shared
    @State private var expanded = false
    @State private var selections: [String: String] = [:]
    @State private var previewTags: [String] = []
    @State private var seqBusy = false
    @State private var seqStatus: String?

    init(onSearch: @escaping (String) -> Void, onPlaySequence: @escaping ([String]) -> Void) {
        self.onSearch = onSearch
        self.onPlaySequence = onPlaySequence
    }

    private static let journalDateFormatter: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "pl_PL")
        formatter.dateFormat = "d MMM HH:mm"
        return formatter
    }()

    var body: some View {
        DisclosureGroup(isExpanded: $expanded) {
            VStack(alignment: .leading, spacing: 12) {
                ForEach(CreatorSlot.all) { slot in
                    Picker(slot.label, selection: selectionBinding(for: slot)) {
                        Text("— losowe (profil)").tag("")
                        ForEach(slot.options, id: \.en) { option in
                            Text(option.pl).tag(option.en)
                        }
                    }
                    .pickerStyle(.menu)
                    .frame(minHeight: 44)
                }

                VStack(alignment: .leading, spacing: 4) {
                    Text("Podgląd tagów:").font(.subheadline)
                    Text(previewTags.joined(separator: " "))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                }

                Button("Szukaj takiej sceny") {
                    let tags = store.buildSceneTags(selections: selections)
                    previewTags = tags
                    let joined = store.searchTagsString(for: tags)
                    guard !joined.isEmpty else { return }
                    store.journalAdd(source: "kreator", tags: joined)
                    store.bumpHeat(3)
                    onSearch(joined)
                }
                .buttonStyle(.borderedProminent)
                .frame(minHeight: 44)

                Button("Wylosuj wszystko") {
                    for slot in CreatorSlot.all {
                        if let pick = store.weightedPickOption(slot: slot) {
                            selections[slot.id] = pick.en
                        }
                    }
                    previewTags = store.buildSceneTags(selections: selections)
                    DualSenseBridge.shared.pulse(kind: .selection)
                }
                .buttonStyle(.bordered)
                .frame(minHeight: 44)

                Button("🎬 Sekwencja Zuzy") {
                    Task { await buildSequence() }
                }
                .buttonStyle(.bordered)
                .frame(minHeight: 44)
                .disabled(seqBusy)

                if seqBusy {
                    HStack(spacing: 8) {
                        ProgressView()
                        Text("\(GamificationStore.aiDisplayName()) układa sekwencję…").font(.subheadline)
                    }
                }
                if let seqStatus {
                    Text(seqStatus)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }

                if !store.sequenceSteps.isEmpty {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(Array(store.sequenceSteps.enumerated()), id: \.offset) { index, step in
                            Text("SCENA \(index + 1): \(step)")
                                .font(.caption)
                        }
                    }
                    Button("▶ Start w Story") {
                        store.sequenceIndex = 0
                        onPlaySequence(store.sequenceSteps)
                    }
                    .buttonStyle(.borderedProminent)
                    .frame(minHeight: 44)
                }

                Divider()

                Text("Dziennik scen").font(.headline)
                if store.journal.isEmpty {
                    Text("Brak zapisanych scen. Sceny z kreatora, czatu i reżysera pojawią się tu automatycznie.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(Array(store.journal.enumerated()), id: \.offset) { index, entry in
                        HStack(alignment: .center, spacing: 8) {
                            Text("\(Self.journalDateFormatter.string(from: Date(timeIntervalSince1970: entry.ts / 1000))) · \(entry.source) · \(entry.tags)")
                                .font(.caption)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            Button("🔎 Szukaj") {
                                store.bumpHeat(3)
                                onSearch(entry.tags)
                            }
                            .buttonStyle(.bordered)
                            .frame(minHeight: 44)
                            Button("×") {
                                store.journalRemove(at: index)
                            }
                            .buttonStyle(.bordered)
                            .frame(minWidth: 44, minHeight: 44)
                            .accessibilityLabel("Usuń scenę")
                        }
                    }
                }
            }
            .padding(.top, 8)
        } label: {
            Text("Kreator sceny")
                .font(.headline)
                .frame(minHeight: 44)
        }
        .onAppear { refreshPreview() }
        .onChange(of: selections) { _, _ in refreshPreview() }
    }

    private func selectionBinding(for slot: CreatorSlot) -> Binding<String> {
        Binding(
            get: { selections[slot.id] ?? "" },
            set: { selections[slot.id] = $0 }
        )
    }

    private func refreshPreview() {
        previewTags = store.buildSceneTags(selections: selections)
    }

    @MainActor
    private func buildSequence() async {
        guard !seqBusy else { return }
        seqBusy = true
        defer { seqBusy = false }
        seqStatus = "\(GamificationStore.aiDisplayName()) układa sekwencję…"

        // Prompt jak web zuzaBuildSequence (web/app.js:3662).
        let prompt = "Ułóż sekwencję 4 scen o rosnącym napięciu (od łagodnej do bardzo śmiałej). "
            + "Mój profil fetyszy: \(store.profileSummaryForPrompt()). "
            + "Poziom napalenia: \(Int(store.heatLevel().rounded()))/100. "
            + "Odpowiedz wyłącznie czterema linijkami w formacie: SCENA 1: tag1 tag2 tag3 "
            + "— same tagi booru po angielsku z podkreśleniami, maksymalnie 6 na scenę, bez dodatkowych linijek."

        guard let reply = await store.zuzaReply(messages: [("user", prompt)]) else {
            seqStatus = "\(GamificationStore.aiDisplayName()) nie ułożyła sekwencji — brak połączenia z serwerem/Ollamą."
            return
        }
        let steps = Self.parseSequenceSteps(from: reply)
        guard steps.count >= 2 else {
            seqStatus = "\(GamificationStore.aiDisplayName()) nie ułożyła sekwencji — spróbuj ponownie."
            return
        }
        store.sequenceSteps = steps
        store.sequenceIndex = 0
        seqStatus = "Sekwencja gotowa — Start gra ją w Story."
        DualSenseBridge.shared.pulseFavorite()
    }

    /// Parsowanie linii `SCENA n: ...` (web: zuzaBuildSequence), max 5 kroków.
    private static func parseSequenceSteps(from reply: String) -> [String] {
        guard let regex = try? NSRegularExpression(pattern: #"^\s*SCENA\s*\d+\s*:\s*(.+)$"#, options: [.caseInsensitive]) else {
            return []
        }
        let range = NSRange(reply.startIndex..., in: reply)
        var steps: [String] = []
        for match in regex.matches(in: reply, options: [], range: range) {
            guard match.numberOfRanges > 1,
                  let groupRange = Range(match.range(at: 1), in: reply) else { continue }
            let cleaned = String(reply[groupRange])
                .components(separatedBy: CharacterSet.whitespacesAndNewlines.union(CharacterSet(charactersIn: ",")))
                .filter { isBooruTag($0) }
                .prefix(6)
                .joined(separator: " ")
            if !cleaned.isEmpty { steps.append(cleaned) }
            if steps.count >= 5 { break }
        }
        return steps
    }

    private static func isBooruTag(_ text: String) -> Bool {
        !text.isEmpty && text.range(of: #"^[a-z0-9_().-]+$"#, options: [.regularExpression, .caseInsensitive]) != nil
    }
}

// MARK: - Story (pełnoekranowy podgląd jak web)

struct StoryView: View {
    let posts: [PostData]
    let startIndex: Int
    let onClose: () -> Void
    let onFavorite: (PostData) -> Void
    /// Wołane, gdy aktywna sekwencja dojdzie do końca listy wyników, a jest
    /// następny krok (store.sequenceIndex już przesunięty). Main-agent ma
    /// wyszukać store.sequenceSteps[store.sequenceIndex] i podmienić `posts`
    /// (StoryView resetuje wtedy indeks do 0 przy zmianie posts).
    let onSequenceEnd: (() -> Void)?

    @ObservedObject private var store = GamificationStore.shared
    @State private var index: Int
    @State private var player: AVPlayer?
    @State private var zuzaText: String = ""
    @State private var dragTicked = false
    @State private var favoriteUids: Set<String> = []
    @State private var didBumpOpen = false

    init(
        posts: [PostData],
        startIndex: Int,
        onClose: @escaping () -> Void,
        onFavorite: @escaping (PostData) -> Void,
        onSequenceEnd: (() -> Void)? = nil
    ) {
        self.posts = posts
        self.startIndex = startIndex
        self.onClose = onClose
        self.onFavorite = onFavorite
        self.onSequenceEnd = onSequenceEnd
        let filtered = posts.filter { Self.hasMedia($0) }
        let clamped = filtered.isEmpty ? 0 : min(max(startIndex, 0), filtered.count - 1)
        _index = State(initialValue: clamped)
    }

    private static func hasMedia(_ post: PostData) -> Bool {
        !(post.fileUrl ?? "").isEmpty || !(post.previewUrl ?? "").isEmpty
    }

    private var items: [PostData] {
        posts.filter { Self.hasMedia($0) }
    }

    private var currentPost: PostData? {
        items.indices.contains(index) ? items[index] : nil
    }

    private var showDirector: Bool {
        store.directorOn || store.sequenceActive
    }

    /// Klucz przeładowania: karta + przełącznik reżysera + krok sekwencji.
    private var directorTaskID: String {
        "\(currentPost?.uid ?? "")-\(index)-\(store.directorOn)-\(store.sequenceIndex)"
    }

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()

            if let post = currentPost {
                media(for: post)
                tapZones
                VStack(spacing: 0) {
                    topBar(post: post)
                    Spacer()
                    bottomBar(post: post)
                }
            } else {
                VStack(spacing: 12) {
                    Text("Brak postów do wyświetlenia w Story.")
                        .foregroundStyle(.white)
                    Button("Zamknij") { closeStory() }
                        .buttonStyle(.bordered)
                        .frame(minHeight: 44)
                }
                .padding()
            }
        }
        .simultaneousGesture(dragGesture)
        .onAppear {
            guard !didBumpOpen else { return }
            didBumpOpen = true
            store.bumpHeat(2)
        }
        .onDisappear { player?.pause() }
        .onChange(of: posts) { _, _ in
            // Podmiana wyników (kontynuacja sekwencji) = nowa lista od początku.
            index = 0
        }
        .task(id: currentPost?.uid ?? "") {
            await preparePlayer(for: currentPost)
        }
        .task(id: directorTaskID) {
            await directorTick()
        }
    }

    // MARK: Media

    @ViewBuilder
    private func media(for post: PostData) -> some View {
        if isVideo(post), let player {
            VideoPlayer(player: player)
                .id(post.uid)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            AsyncImage(url: URL(string: (isVideo(post) ? (post.previewUrl ?? post.fileUrl) : (post.fileUrl ?? post.previewUrl)) ?? "")) { phase in
                switch phase {
                case .success(let image):
                    image
                        .resizable()
                        .scaledToFit()
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                case .failure:
                    Text("Nie udało się wczytać posta.")
                        .foregroundStyle(.white)
                default:
                    ProgressView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func isVideo(_ post: PostData) -> Bool {
        let ext = URL(string: post.fileUrl ?? "")?.pathExtension.lowercased() ?? ""
        return ["mp4", "mov", "webm", "m4v"].contains(ext)
            || (post.mediaType?.lowercased().contains("video") ?? false)
    }

    /// Player tworzony raz per post (web: <img> per karta).
    @MainActor
    private func preparePlayer(for post: PostData?) async {
        guard let post, isVideo(post),
              URL(string: post.fileUrl ?? "")?.pathExtension.lowercased() != "webm",
              let urlString = post.fileUrl ?? post.previewUrl,
              let url = URL(string: urlString) else {
            player = nil
            return
        }
        let newPlayer = AVPlayer(url: url)
        player = newPlayer
        newPlayer.play()
    }

    // MARK: Paski i strefy tap

    private var tapZones: some View {
        HStack(spacing: 0) {
            Button { step(-1) } label: {
                Color.clear.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Poprzedni post")

            Button { step(1) } label: {
                Color.clear.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Następny post")
        }
    }

    private func topBar(post: PostData) -> some View {
        HStack(spacing: 8) {
            Button { closeStory() } label: {
                Image(systemName: "xmark")
                    .frame(width: 44, height: 44)
            }
            .accessibilityLabel("Zamknij Story")
            Spacer()
            Text("\(index + 1) / \(items.count) · \(post.sourceLabel ?? post.source)")
                .font(.subheadline)
                .foregroundStyle(.white)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(Color.black.opacity(0.45))
    }

    private func bottomBar(post: PostData) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            if showDirector {
                Text("\(GamificationStore.aiDisplayName()): \(zuzaText.isEmpty ? "…" : zuzaText)")
                    .font(.subheadline)
                    .foregroundStyle(.white)
                    .textSelection(.enabled)
            }

            let tagsText = (post.tags ?? []).prefix(8).map(\.name).joined(separator: " ")
            if !tagsText.isEmpty {
                Text(tagsText)
                    .font(.caption)
                    .foregroundStyle(.white.opacity(0.85))
            }

            HStack(spacing: 12) {
                Button {
                    toggleFavorite(post)
                } label: {
                    Label(
                        favoriteUids.contains(post.uid) ? "W ulubionych" : "Ulubione",
                        systemImage: favoriteUids.contains(post.uid) ? "heart.fill" : "heart"
                    )
                }
                .buttonStyle(.bordered)
                .frame(minHeight: 44)
                Spacer()
                Text("Stuknij po bokach lub przeciągnij ↑↓")
                    .font(.caption)
                    .foregroundStyle(.white.opacity(0.7))
            }
        }
        .padding(12)
        .background(Color.black.opacity(0.55))
    }

    // MARK: Gesty i kroki

    /// Próg jak web: 50 + heat*0.8 pt ("ciężkie karty"); tick po połowie progu.
    private var dragGesture: some Gesture {
        DragGesture(minimumDistance: 10)
            .onChanged { value in
                let threshold = 50 + store.heatLevel() * 0.8
                if !dragTicked && abs(value.translation.height) > threshold / 2 {
                    dragTicked = true
                    DualSenseBridge.shared.pulse(kind: .selection)
                }
            }
            .onEnded { value in
                defer { dragTicked = false }
                let threshold = 50 + store.heatLevel() * 0.8
                if value.translation.height < -threshold {
                    step(1)
                } else if value.translation.height > threshold {
                    step(-1)
                } else if abs(value.translation.height) > 24 {
                    DualSenseBridge.shared.pulse(kind: .selection)
                }
            }
    }

    private func step(_ direction: Int) {
        guard !items.isEmpty, currentPost != nil else { return }

        if direction > 0 && store.sequenceActive && index >= items.count - 1 {
            if store.advanceSequenceIndex() {
                onSequenceEnd?()
                return
            }
            store.finishSequence()
            zuzaText = "Sekwencja Zuzy skończona."
            DualSenseBridge.shared.pulseHeat(level: 1.0)
        }

        index = (index + direction + items.count) % items.count
        store.bumpHeat(1)
        DualSenseBridge.shared.pulse(kind: .selection)
        DualSenseBridge.shared.pulseHeat(level: store.heatLevel() / 100.0)
    }

    private func toggleFavorite(_ post: PostData) {
        if favoriteUids.contains(post.uid) {
            favoriteUids.remove(post.uid)
        } else {
            favoriteUids.insert(post.uid)
        }
        onFavorite(post)
        DualSenseBridge.shared.pulseFavorite()
    }

    private func closeStory() {
        player?.pause()
        onClose()
    }

    // MARK: Reżyser Zuzy (komentarz + auto-advance)

    /// Kontekst posta jak web zuzaCommentForPost (źródło/ocena/tagi).
    /// iOS PostData nie ma pola filename — pomijane.
    private func commentPrompt(for post: PostData) -> String {
        let tags = (post.tags ?? []).prefix(25).map(\.name).joined(separator: " ")
        return "Oceń ten post z Tag Gallery: źródło \(post.sourceLabel ?? post.source), "
            + "ocena \(post.rating ?? ""), tagi: \(tags). "
            + "Napisz jedną zadziorną linijkę komentarza po polsku (bez dosadnych opisów aktów)."
    }

    @MainActor
    private func directorTick() async {
        guard let post = currentPost else { return }
        guard showDirector else {
            zuzaText = ""
            return
        }
        zuzaText = "Myśli…"
        let reply = await store.zuzaReply(messages: [("user", commentPrompt(for: post))])
        guard !Task.isCancelled, currentPost?.uid == post.uid else { return }
        if let reply {
            zuzaText = reply
            store.bumpHeat(2)
        } else {
            zuzaText = "\(GamificationStore.aiDisplayName()) nie może teraz odpowiedzieć (brak serwera/Ollamy)."
        }

        // Auto-advance: max(5, 12 - heat*0.07) s (web directorDelayMs).
        let delay = max(5.0, 12.0 - store.heatLevel() * 0.07)
        do { try await Task.sleep(for: .seconds(delay)) } catch { return }
        guard !Task.isCancelled, currentPost?.uid == post.uid else { return }
        step(1)
    }
}
