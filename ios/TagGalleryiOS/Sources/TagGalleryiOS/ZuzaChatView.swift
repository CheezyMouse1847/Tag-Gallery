import AVFoundation
import Foundation
import SwiftUI
import UIKit

/// Jedna wiadomość czatu Zuzy (rola: "user" albo "assistant").
struct ZuzaChatMessage: Codable {
    var role: String
    var text: String
}

/// Natywny czat Zuzy: serwer Tag Gallery (`POST /api/chat`) jako główne
/// źródło, bezpośrednia Ollama jako fallback, historia lokalnie w UserDefaults.
struct ZuzaChatView: View {
    @ObservedObject private var apiClient = APIClient.shared
    @State private var draft = ""
    @State private var messages: [ZuzaChatMessage] = ZuzaChatView.loadHistory()
    @State private var busy = false
    @State private var statusText = "Gotowa na czat"
    @AppStorage("tg_ios_zuza_voice") private var voiceOn = false
    @AppStorage("tg_ios_ai_name") private var aiNameStored = ""
    @AppStorage("tg_ios_cloud_base") private var cloudBase = "https://api.openai.com/v1"
    @AppStorage("tg_ios_cloud_model") private var cloudModel = "gpt-4o-mini"
    @AppStorage("tg_ios_cloud_key") private var cloudKey = ""
    private var aiDisplayName: String {
        let t = aiNameStored.trimmingCharacters(in: .whitespacesAndNewlines)
        return t.isEmpty ? "AI" : String(t.prefix(24))
    }
    @State private var speechSynthesizer = AVSpeechSynthesizer()

    private static let historyKey = "tg_ios_zuza_history"
    private static let historyLimit = 40
    private static let sendLimit = 20

    /// Persona Zuzy — kopia 1:1 `ZUZA_SYSTEM_PROMPT` z `src/server.rs`
    /// (segmenty łączone w Rust znakiem `\` na końcu linii).
    private static let ZUZA_SYSTEM_PROMPT: String =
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

    /// #ff375f
    private var accentPink: Color {
        Color(red: 1.0, green: 55.0 / 255.0, blue: 95.0 / 255.0)
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider()

            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 10) {
                        if messages.isEmpty {
                            Text("Cześć! Jestem \(aiDisplayName). Napisz coś, a pogadamy.")
                                .foregroundStyle(.secondary)
                                .frame(maxWidth: .infinity, alignment: .center)
                                .padding(.top, 24)
                        }
                        ForEach(Array(messages.enumerated()), id: \.offset) { index, message in
                            bubble(for: message)
                                .id(index)
                        }
                    }
                    .padding(12)
                }
                .onAppear { scrollToLast(proxy) }
                .onChange(of: messages.count) { _, _ in scrollToLast(proxy) }
            }

            Divider()
            VStack(spacing: 8) {
                HStack(spacing: 8) {
                    TextField("Wiadomość do Zuzy…", text: $draft)
                        .textFieldStyle(.roundedBorder)
                        .frame(minHeight: 44)
                        .disabled(busy)
                        .onSubmit { Task { await send() } }
                    Button("Wyślij") { Task { await send() } }
                        .buttonStyle(.borderedProminent)
                        .frame(minHeight: 44)
                        .disabled(busy || draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }

                HStack(spacing: 12) {
                    TextField("Imię AI", text: $aiNameStored)
                        .textFieldStyle(.roundedBorder)
                        .frame(width: 130)
                    Toggle(isOn: $voiceOn) { Text("Głos: \(aiDisplayName)") }
                        .controlSize(.small)
                    Spacer()
                    Button("Wyczyść", role: .destructive) { clearHistory() }
                        .disabled(busy)
                }
                VStack(spacing: 6) {
                    HStack(spacing: 8) {
                        TextField("Chmura API URL", text: $cloudBase)
                            .textFieldStyle(.roundedBorder)
                            .autocorrectionDisabled()
                        TextField("Model chmury", text: $cloudModel)
                            .textFieldStyle(.roundedBorder)
                            .autocorrectionDisabled()
                    }
                    SecureField("Klucz API chmury (opcjonalnie)", text: $cloudKey)
                        .textFieldStyle(.roundedBorder)
                }
                .font(.subheadline)
            }
            .padding(12)
        }
        .onDisappear { speechSynthesizer.stopSpeaking(at: .immediate) }
    }

    private var header: some View {
        HStack(spacing: 10) {
            ZStack {
                Circle()
                    .fill(
                        LinearGradient(
                            colors: [accentPink, Color.purple],
                            startPoint: .topLeading,
                            endPoint: .bottomTrailing
                        )
                    )
                Text("Z")
                    .font(.headline.bold())
                    .foregroundStyle(.white)
            }
            .frame(width: 44, height: 44)

            VStack(alignment: .leading, spacing: 2) {
                Text(aiDisplayName)
                    .font(.headline)
                Text(statusText)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }

            Spacer()

            if busy {
                ProgressView()
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
    }

    private func bubble(for message: ZuzaChatMessage) -> some View {
        let isUser = message.role == "user"
        return HStack(spacing: 8) {
            if isUser { Spacer(minLength: 32) }
            Text(message.text)
                .font(.body)
                .foregroundStyle(isUser ? Color.white : Color.primary)
                .padding(.horizontal, 12)
                .padding(.vertical, 9)
                .background(
                    isUser ? accentPink : Color(uiColor: .secondarySystemBackground),
                    in: RoundedRectangle(cornerRadius: 16, style: .continuous)
                )
                .textSelection(.enabled)
            if !isUser { Spacer(minLength: 32) }
        }
        .frame(maxWidth: .infinity, alignment: isUser ? .trailing : .leading)
    }

    private func scrollToLast(_ proxy: ScrollViewProxy) {
        guard let lastIndex = messages.indices.last else { return }
        withAnimation(.easeOut(duration: 0.2)) {
            proxy.scrollTo(lastIndex, anchor: .bottom)
        }
    }

    // MARK: - Historia (UserDefaults)

    private static func loadHistory() -> [ZuzaChatMessage] {
        guard let data = UserDefaults.standard.data(forKey: historyKey),
              let decoded = try? JSONDecoder().decode([ZuzaChatMessage].self, from: data) else {
            return []
        }
        return Array(decoded.suffix(historyLimit))
    }

    @MainActor
    private func persistHistory() {
        if let data = try? JSONEncoder().encode(Array(messages.suffix(Self.historyLimit))) {
            UserDefaults.standard.set(data, forKey: Self.historyKey)
        }
    }

    @MainActor
    private func appendMessage(role: String, text: String) {
        messages.append(ZuzaChatMessage(role: role, text: text))
        if messages.count > Self.historyLimit {
            messages.removeFirst(messages.count - Self.historyLimit)
        }
        persistHistory()
    }

    @MainActor
    private func clearHistory() {
        messages.removeAll()
        UserDefaults.standard.removeObject(forKey: Self.historyKey)
        speechSynthesizer.stopSpeaking(at: .immediate)
        statusText = "Historia czatu wyczyszczona."
    }

    // MARK: - Wysyłka

    @MainActor
    private func send() async {
        guard !busy else { return }
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }

        draft = ""
        DualSenseBridge.shared.pulse(kind: .selection)
        appendMessage(role: "user", text: text)

        busy = true
        defer { busy = false }
        statusText = "\(aiDisplayName) pisze…"

        let history = Array(messages.suffix(Self.sendLimit))

        // 0) Chmura (gdy klucz ustawiony), 1) serwer, 2) Ollama direct, 3) komunikat.
        if !cloudKey.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
           let reply = await fetchFromCloud(history) {
            handleReply(reply)
            return
        }
        if let reply = await fetchFromServer(history) {
            handleReply(reply)
            return
        }
        if let reply = await fetchFromOllama(history) {
            handleReply(reply)
            return
        }

        let fallback = "Nie udało się połączyć ani z serwerem Tag Gallery, ani z Ollamą. "
            + "Ustaw adres serwera w Ustawieniach i uruchom serwer albo uruchom `ollama serve` "
            + "na komputerze z pobranym modelem (np. `ollama pull hf.co/mradermacher/Huihui-Qwen3.5-9B-abliterated-GGUF:Q4_K_M`)."
        appendMessage(role: "assistant", text: fallback)
        statusText = "Błąd połączenia — sprawdź serwer w Ustawieniach albo Ollamę."
    }

    @MainActor
    private func handleReply(_ reply: String) {
        appendMessage(role: "assistant", text: reply)
        statusText = "\(aiDisplayName) odpowiedziała."
        DualSenseBridge.shared.pulseFavorite()
        speak(reply)
    }

    @MainActor
    private func fetchFromCloud(_ history: [ZuzaChatMessage]) async -> String? {
        let key = cloudKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !key.isEmpty else { return nil }
        var base = cloudBase.trimmingCharacters(in: .whitespacesAndNewlines)
        if base.isEmpty { base = "https://api.openai.com/v1" }
        while base.hasSuffix("/") { base.removeLast() }
        guard let url = URL(string: "\(base)/chat/completions") else { return nil }
        var messages = [OllamaChatMessage(role: "system", content: Self.ZUZA_SYSTEM_PROMPT.replacingOccurrences(of: "Zuza", with: aiDisplayName))]
        messages += history.map { OllamaChatMessage(role: $0.role, content: $0.text) }
        let payload = CloudChatRequest(model: cloudModel.isEmpty ? "gpt-4o-mini" : cloudModel, messages: messages)
        guard let body = try? JSONEncoder().encode(payload) else { return nil }
        var request = URLRequest(url: url, timeoutInterval: 120)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        request.httpBody = body
        do {
            let (data, response) = try await URLSession.shared.data(for: request)
            guard let http = response as? HTTPURLResponse, http.statusCode == 200 else { return nil }
            guard let decoded = try? JSONDecoder().decode(CloudChatResponse.self, from: data) else { return nil }
            let reply = decoded.choices.first?.message.content.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            return reply.isEmpty ? nil : reply
        } catch {
            return nil
        }
    }

    @MainActor
    private func fetchFromServer(_ history: [ZuzaChatMessage]) async -> String? {
        let rawBase = apiClient.serverURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !rawBase.isEmpty else { return nil }
        guard let baseURL = URL(string: rawBase.contains("://") ? rawBase : "http://\(rawBase)") else { return nil }

        let payload = ServerChatRequest(
            messages: history.map { ServerChatMessage(role: $0.role, content: $0.text) },
            context_name: aiDisplayName
        )
        guard let body = try? JSONEncoder().encode(payload) else { return nil }

        var request = URLRequest(
            url: baseURL.appendingPathComponent("api/chat"),
            timeoutInterval: 120
        )
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        if !apiClient.token.isEmpty {
            request.setValue("Bearer \(apiClient.token)", forHTTPHeaderField: "Authorization")
        }
        request.httpBody = body

        do {
            let (data, response) = try await URLSession.shared.data(for: request)
            guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
                // Serwer zwraca powód po polsku (np. HTTP 502 od Ollamy) — pokaż, jeśli jest.
                if let serverMessage = decodeServerError(data) {
                    statusText = serverMessage
                }
                return nil
            }
            guard let decoded = try? JSONDecoder().decode(ServerChatResponse.self, from: data) else {
                return nil
            }
            let reply = decoded.reply.trimmingCharacters(in: .whitespacesAndNewlines)
            return reply.isEmpty ? nil : reply
        } catch {
            statusText = "Nie udało się połączyć z serwerem."
            return nil
        }
    }

    @MainActor
    private func fetchFromOllama(_ history: [ZuzaChatMessage]) async -> String? {
        guard let url = ollamaChatURL() else { return nil }

        var ollamaMessages = [OllamaChatMessage(role: "system", content: Self.ZUZA_SYSTEM_PROMPT.replacingOccurrences(of: "Zuza", with: aiDisplayName))]
        ollamaMessages += history.map { OllamaChatMessage(role: $0.role, content: $0.text) }

        let payload = OllamaChatRequest(model: "hf.co/mradermacher/Huihui-Qwen3.5-9B-abliterated-GGUF:Q4_K_M", stream: false, messages: ollamaMessages, options: OllamaOptions(num_predict: 150, num_ctx: 4096), think: false)
        guard let body = try? JSONEncoder().encode(payload) else { return nil }

        var request = URLRequest(url: url, timeoutInterval: 120)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = body

        do {
            let (data, response) = try await URLSession.shared.data(for: request)
            guard let http = response as? HTTPURLResponse, http.statusCode == 200 else { return nil }
            guard let decoded = try? JSONDecoder().decode(OllamaChatResponse.self, from: data) else {
                return nil
            }
            let reply = decoded.message.content.trimmingCharacters(in: .whitespacesAndNewlines)
            return reply.isEmpty ? nil : reply
        } catch {
            return nil
        }
    }

    /// Host z adresu serwera (bez schematu próbujemy dopisać `http://`);
    /// brak hosta -> 127.0.0.1. Port Ollamy: 11434.
    @MainActor
    private func ollamaChatURL() -> URL? {
        let raw = apiClient.serverURL.trimmingCharacters(in: .whitespacesAndNewlines)
        var host: String?
        if !raw.isEmpty {
            host = URL(string: raw)?.host
            if host == nil, !raw.contains("://") {
                host = URL(string: "http://\(raw)")?.host
            }
        }
        let resolvedHost: String
        if let host, !host.isEmpty {
            resolvedHost = host
        } else {
            resolvedHost = "127.0.0.1"
        }

        var components = URLComponents()
        components.scheme = "http"
        // URLComponents chce literał IPv6 w nawiasach.
        components.host = resolvedHost.contains(":") && !resolvedHost.hasPrefix("[")
            ? "[\(resolvedHost)]"
            : resolvedHost
        components.port = 11434
        components.path = "/api/chat"
        return components.url
    }

    private func decodeServerError(_ data: Data) -> String? {
        guard let decoded = try? JSONDecoder().decode(ServerErrorBody.self, from: data) else {
            return nil
        }
        for candidate in [decoded.message, decoded.error, decoded.detail] {
            if let candidate,
               !candidate.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                return candidate
            }
        }
        return nil
    }

    // MARK: - Głos

    @MainActor
    private func speak(_ text: String) {
        guard voiceOn else { return }
        speechSynthesizer.stopSpeaking(at: .immediate)
        let utterance = AVSpeechUtterance(string: text)
        utterance.voice = AVSpeechSynthesisVoice(language: "pl-PL")
        speechSynthesizer.speak(utterance)
    }

    // MARK: - DTO sieciowe (bez pól opcjonalnych w żądaniach: brak null w JSON)

    private struct ServerChatMessage: Encodable {
        let role: String
        let content: String
    }

    private struct ServerChatRequest: Encodable {
        let messages: [ServerChatMessage]
        let context_name: String?
    }

    private struct ServerChatResponse: Decodable {
        let reply: String
    }

    /// Błąd serwera: pole `message` wg zadania; `error`/`detail` to faktyczny
    /// kształt `ErrorResponse` w `src/model.rs` — obsługujemy oba.
    private struct ServerErrorBody: Decodable {
        let message: String?
        let error: String?
        let detail: String?
    }

    private struct CloudChatRequest: Encodable {
        let model: String
        let messages: [OllamaChatMessage]
    }

    private struct CloudChatResponse: Decodable {
        let choices: [CloudChoice]
    }

    private struct CloudChoice: Decodable {
        let message: OllamaResponseMessage
    }

    private struct OllamaChatMessage: Encodable {
        let role: String
        let content: String
    }

    private struct OllamaChatRequest: Encodable {
        let model: String
        let stream: Bool
        let messages: [OllamaChatMessage]
        let options: OllamaOptions
        let think: Bool
    }

    private struct OllamaOptions: Encodable {
        let num_predict: Int
        let num_ctx: Int
    }

    private struct OllamaResponseMessage: Decodable {
        let content: String
    }

    private struct OllamaChatResponse: Decodable {
        let message: OllamaResponseMessage
    }
}
