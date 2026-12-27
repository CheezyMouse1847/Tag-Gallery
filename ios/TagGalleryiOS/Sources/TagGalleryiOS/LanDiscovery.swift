import Foundation
import Network

/// Auto-wykrywanie serwera Tag Gallery w sieci lokalnej: przeglądanie Bonjour
/// (`_taggallery._tcp`) przez NWBrowser + resolve endpointu przez NWConnection
/// + probe `GET /api/health` (tylko 200).
///
/// Konkurencja (Swift 6): klasa celowo NIE jest `@MainActor`, jest natomiast
/// `@unchecked Sendable` przy założeniu, że `start`/`stop` woła wyłącznie
/// główny wątek (z `@MainActor` `APIClient`), a NWBrowser/NWConnection są
/// uruchamiane na kolejce `.main`, więc handlery przychodzą też na głównym
/// wątku. Do asynchronicznych przejść przekazujemy wyłącznie wartości
/// `Sendable` (`String`, `Int`, `Bool`) oraz `self`.
final class LanDiscovery: @unchecked Sendable {
    static let shared = LanDiscovery()

    private var browser: NWBrowser?
    private var resolveConnection: NWConnection?
    private var completion: ((String) -> Void)?
    /// Numer bieżącej próby `start`; inwaliduje wyniki probe po `stop`,
    /// timeoutcie lub rozpoczęciu nowej próby.
    private var generation = 0
    private var finished = false
    /// Kandydat sondowany przez `/api/health` (nie-`nil` = sonda w locie).
    private var probingCandidate: String?
    private var timeoutWorkItem: DispatchWorkItem?

    private init() {}

    /// Jednorazowe przeglądanie LAN; przy sukcesie (health = 200) woła
    /// `completion("http://<ip>:<port>")` na głównym wątku (przez
    /// `DispatchQueue.main.async`). Jedna próba trwa maks. 5 s; błędy probe
    /// nie kończą przeglądania — czekamy na kolejną usługę do timeoutu.
    /// Wołać z głównego wątku (z `@MainActor` `APIClient`).
    func start(completion: @escaping (String) -> Void) {
        // Czyszczenie poprzedniej próby (bez wołania jej completion).
        timeoutWorkItem?.cancel()
        timeoutWorkItem = nil
        if let conn = resolveConnection {
            conn.cancel()
            resolveConnection = nil
        }
        if let oldBrowser = browser {
            oldBrowser.cancel()
            browser = nil
        }
        generation += 1
        let gen = generation
        finished = false
        probingCandidate = nil
        self.completion = completion

        let newBrowser = NWBrowser(
            for: .bonjour(type: "_taggallery._tcp", domain: nil),
            using: .tcp
        )
        browser = newBrowser
        newBrowser.browseResultsChangedHandler = { [weak self] results, _ in
            guard let self else { return }
            self.handleResults(results)
        }
        newBrowser.start(queue: .main)

        let item = DispatchWorkItem { [weak self] in
            guard let self, self.generation == gen, !self.finished else { return }
            self.stopOnMain()
        }
        timeoutWorkItem = item
        DispatchQueue.main.asyncAfter(deadline: .now() + 5, execute: item)
    }

    /// Zatrzymaj przeglądarkę i bieżący resolve; porzuć oczekujące completion.
    /// Wołać z głównego wątku (z `@MainActor` `APIClient`).
    func stop() {
        stopOnMain()
    }

    private func stopOnMain() {
        generation += 1
        finished = true
        timeoutWorkItem?.cancel()
        timeoutWorkItem = nil
        completion = nil
        probingCandidate = nil
        resolveConnection?.cancel()
        resolveConnection = nil
        browser?.cancel()
        browser = nil
    }

    /// Sukces probe: zatrzymaj wszystko i odpal completion — jesteśmy na
    /// głównym wątku, bo wywołujący (`handleProbeResult`) jest wołany przez
    /// `DispatchQueue.main.async`.
    private func finishOnMain(candidate: String, generation gen: Int) {
        guard gen == generation, !finished else { return }
        finished = true
        timeoutWorkItem?.cancel()
        timeoutWorkItem = nil
        let comp = completion
        completion = nil
        probingCandidate = nil
        resolveConnection?.cancel()
        resolveConnection = nil
        browser?.cancel()
        browser = nil
        generation += 1 // inwaliduj pozostałe callbacki/sondy tej próby
        comp?(candidate)
    }

    /// Wynik probe (zawsze na głównym wątku, przez `main.async`).
    /// Przy błędzie: zwolnij zajętość i kontynuuj przeglądanie
    /// (przeglądarka działa dalej do 5-sekundowego timeoutu próby).
    private func handleProbeResult(ok: Bool, candidate: String, generation gen: Int) {
        if ok {
            finishOnMain(candidate: candidate, generation: gen)
            return
        }
        guard gen == generation, !finished else { return }
        probingCandidate = nil
        resolveConnection?.cancel()
        resolveConnection = nil
    }

    /// `GET candidate + "/api/health"`, tylko status 200; timeout 3 s.
    private func isHealthy(candidate: String) async -> Bool {
        guard let url = URL(string: candidate + "/api/health") else { return false }
        var request = URLRequest(url: url, timeoutInterval: 3)
        request.httpMethod = "GET"
        return await withCheckedContinuation { (cont: CheckedContinuation<Bool, Never>) in
            let task = URLSession.shared.dataTask(with: request) { _, response, _ in
                cont.resume(returning: (response as? HTTPURLResponse)?.statusCode == 200)
            }
            task.resume()
        }
    }

    /// Wyniki przeglądania (wołane na kolejce `.main`).
    private func handleResults(_ results: Set<NWBrowser.Result>) {
        guard !finished, resolveConnection == nil, probingCandidate == nil,
              let result = results.first else { return }
        let conn = NWConnection(to: result.endpoint, using: .tcp)
        resolveConnection = conn
        conn.stateUpdateHandler = { [weak self] state in
            guard let self else { return }
            switch state {
            case .ready:
                guard self.resolveConnection === conn else { return }
                if case .hostPort(let host, let port) = conn.currentPath?.remoteEndpoint {
                    let candidate = "http://\(host):\(port.rawValue)"
                    self.probingCandidate = candidate
                    self.resolveConnection = nil
                    conn.cancel()
                    let gen = self.generation
                    Task { [weak self] in
                        guard let self else { return }
                        let ok = await self.isHealthy(candidate: candidate)
                        DispatchQueue.main.async { [weak self] in
                            self?.handleProbeResult(ok: ok, candidate: candidate, generation: gen)
                        }
                    }
                } else {
                    self.resolveConnection = nil
                    conn.cancel()
                }
            case .failed, .cancelled:
                if self.resolveConnection === conn {
                    self.resolveConnection = nil
                }
            default:
                break
            }
        }
        conn.start(queue: .main)
    }
}
