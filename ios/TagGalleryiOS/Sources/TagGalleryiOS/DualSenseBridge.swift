import Combine
import CoreHaptics
import Foundation
import GameController
import UIKit

/// Mostek haptyczny: pełny Taptic Engine iPhone'a (CoreHaptics) +
/// lustrzana haptyka podłączonego pada (np. DualSense przez Bluetooth).
/// Przyciski pada (extendedGamepad) oraz akcje aplikacji (np. ulubione)
/// odpalają bogate wzorce CHHapticPattern: transjenty, narastanie/opadanie
/// intensywności i ostrości — ten sam wzorzec gra na telefonie i na padzie.
/// Gdy CoreHaptics jest niedostępny, telefon spada do UIImpactFeedbackGenerator.
@MainActor
final class DualSenseBridge: ObservableObject {
    static let shared = DualSenseBridge()

    enum PulseKind {
        case confirm, cancel, favorite, selection, heavy
    }

    @Published private(set) var connectedName: String?
    @Published var enabled: Bool {
        didSet { UserDefaults.standard.set(enabled, forKey: Self.enabledKey) }
    }

    private static let enabledKey = "tg_ds_haptics"
    private var started = false
    private var observerTokens: [NSObjectProtocol] = []
    private var engines: [ObjectIdentifier: CHHapticEngine] = [:]
    private var phoneEngine: CHHapticEngine?
    private let impactGenerators: [PulseKind: UIImpactFeedbackGenerator]

    private struct HapticSpec {
        var time: Float
        var intensity: Float
        var sharpness: Float
        var duration: Float
        var transient = false
    }

    private init() {
        enabled = UserDefaults.standard.object(forKey: Self.enabledKey) as? Bool ?? true
        let generators: [PulseKind: UIImpactFeedbackGenerator] = [
            .confirm: UIImpactFeedbackGenerator(style: .medium),
            .cancel: UIImpactFeedbackGenerator(style: .soft),
            .favorite: UIImpactFeedbackGenerator(style: .medium),
            .selection: UIImpactFeedbackGenerator(style: .light),
            .heavy: UIImpactFeedbackGenerator(style: .heavy),
        ]
        generators.values.forEach { $0.prepare() }
        impactGenerators = generators

        // Pełny Taptic Engine (CoreHaptics) — iPhone 8+.
        if CHHapticEngine.capabilitiesForHardware().supportsHaptics {
            let eng = try? CHHapticEngine()
            try? eng?.start()
            phoneEngine = eng
        }
    }

    /// Jednorazowy start: discovery + obserwatorzy + już podłączone kontrolery.
    func start() {
        guard !started else { return }
        started = true

        GCController.startWirelessControllerDiscovery {}

        let connectToken = NotificationCenter.default.addObserver(
            forName: .GCControllerDidConnect, object: nil, queue: .main
        ) { [weak self] note in
            guard let self, let controller = note.object as? GCController else { return }
            let cid = ObjectIdentifier(controller)
            Task { @MainActor in
                guard let current = GCController.controllers().first(where: { ObjectIdentifier($0) == cid }) else { return }
                self.attach(current)
            }
        }
        let disconnectToken = NotificationCenter.default.addObserver(
            forName: .GCControllerDidDisconnect, object: nil, queue: .main
        ) { [weak self] note in
            guard let self, let controller = note.object as? GCController else { return }
            let cid = ObjectIdentifier(controller)
            Task { @MainActor in self.detach(controllerID: cid) }
        }
        observerTokens = [connectToken, disconnectToken]

        for controller in GCController.controllers() {
            attach(controller)
        }
    }

    private func attach(_ controller: GCController) {
        connectedName = controller.vendorName ?? controller.productCategory
        guard let gamepad = controller.extendedGamepad else { return }

        // Mapowanie (DualSense): A=Cross, B=Circle, X=Square, Y=Triangle, R1/L1 = shouldery.
        gamepad.valueChangedHandler = { [weak self] gamepad, _ in
            guard let self else { return }
            var kinds: [PulseKind] = []
            if gamepad.buttonA.isPressed { kinds.append(.confirm) }
            if gamepad.buttonB.isPressed { kinds.append(.cancel) }
            if gamepad.buttonX.isPressed { kinds.append(.favorite) }
            if gamepad.buttonY.isPressed { kinds.append(.selection) }
            if gamepad.rightShoulder.isPressed { kinds.append(.heavy) }
            if gamepad.leftShoulder.isPressed { kinds.append(.selection) }
            if gamepad.dpad.up.isPressed || gamepad.dpad.down.isPressed
                || gamepad.dpad.left.isPressed || gamepad.dpad.right.isPressed {
                kinds.append(.selection)
            }
            guard !kinds.isEmpty else { return }
            // Handler GameControllera nie działa na MainActor — hop na main.
            Task { @MainActor in
                for kind in kinds { self.pulse(kind: kind) }
            }
        }
    }

    private func detach(controllerID: ObjectIdentifier) {
        engines.removeValue(forKey: controllerID)
        if let first = GCController.controllers().first {
            connectedName = first.vendorName ?? first.productCategory
        } else {
            connectedName = nil
        }
    }

    private func makePattern(_ specs: [HapticSpec]) throws -> CHHapticPattern {
        let events = specs.map { spec in
            CHHapticEvent(
                eventType: spec.transient ? .hapticTransient : .hapticContinuous,
                parameters: [
                    CHHapticEventParameter(parameterID: .hapticIntensity, value: spec.intensity),
                    CHHapticEventParameter(parameterID: .hapticSharpness, value: spec.sharpness),
                ],
                relativeTime: TimeInterval(spec.time),
                duration: TimeInterval(spec.duration)
            )
        }
        return try CHHapticPattern(events: events, parameters: [])
    }

    /// Wzorce CoreHaptics per rodzaj impulsu (telefon = pełny Taptic,
    /// pad dostaje ten sam wzorzec lustrzanie).
    private func specs(for kind: PulseKind) -> [HapticSpec] {
        switch kind {
        case .confirm:
            return [
                HapticSpec(time: 0, intensity: 0.8, sharpness: 0.8, duration: 0, transient: true),
                HapticSpec(time: 0.07, intensity: 0.5, sharpness: 0.6, duration: 0.12),
            ]
        case .favorite:
            // „Serce": narastanie + podwójny transjent na końcu.
            return [
                HapticSpec(time: 0, intensity: 0.35, sharpness: 0.5, duration: 0.1),
                HapticSpec(time: 0.1, intensity: 0.6, sharpness: 0.55, duration: 0.1),
                HapticSpec(time: 0.2, intensity: 0.85, sharpness: 0.6, duration: 0.1),
                HapticSpec(time: 0.3, intensity: 0.9, sharpness: 0.7, duration: 0, transient: true),
                HapticSpec(time: 0.45, intensity: 0.65, sharpness: 0.7, duration: 0, transient: true),
            ]
        case .cancel:
            return [
                HapticSpec(time: 0, intensity: 0.5, sharpness: 0.3, duration: 0.08),
                HapticSpec(time: 0.08, intensity: 0.25, sharpness: 0.3, duration: 0.08),
            ]
        case .selection:
            return [
                HapticSpec(time: 0, intensity: 0.45, sharpness: 0.8, duration: 0, transient: true),
            ]
        case .heavy:
            return [
                HapticSpec(time: 0, intensity: 0.6, sharpness: 0.35, duration: 0.1),
                HapticSpec(time: 0.1, intensity: 0.85, sharpness: 0.35, duration: 0.1),
                HapticSpec(time: 0.2, intensity: 1.0, sharpness: 0.4, duration: 0.14),
                HapticSpec(time: 0, intensity: 0.9, sharpness: 0.5, duration: 0, transient: true),
            ]
        }
    }

    private func playSpecs(_ specs: [HapticSpec], fallbackKind: PulseKind?) {
        guard enabled else { return }

        // Telefon — pełny Taptic Engine (CoreHaptics), fallback: generatory.
        if let phoneEngine {
            try? phoneEngine.start()
            if let pattern = try? makePattern(specs), let player = try? phoneEngine.makePlayer(with: pattern) {
                try? player.start(atTime: 0)
            }
        } else if let fallbackKind, let generator = impactGenerators[fallbackKind] {
            generator.impactOccurred()
            generator.prepare()
        }

        // Pad (np. DualSense) — ten sam wzorzec przez CHHapticEngine kontrolera.
        for controller in GCController.controllers() {
            guard let haptics = controller.haptics else { continue }
            let key = ObjectIdentifier(controller)
            let engine: CHHapticEngine
            if let cached = engines[key] {
                engine = cached
            } else if let created = haptics.createEngine(withLocality: .default) {
                engine = created
                engines[key] = created
            } else {
                continue
            }
            try? engine.start()
            guard let pattern = try? makePattern(specs), let player = try? engine.makePlayer(with: pattern) else { continue }
            try? player.start(atTime: 0)
        }
    }

    func pulse(kind: PulseKind) {
        playSpecs(specs(for: kind), fallbackKind: kind)
    }

    func pulseFavorite() {
        pulse(kind: .favorite)
    }

    /// Puls proporcjonalny do poziomu (0...1) — pod przyszłe tryby sesyjne/story.
    func pulseHeat(level: Double) {
        let l = Float(max(0, min(1, level)))
        playSpecs([
            HapticSpec(time: 0, intensity: 0.3 + 0.7 * l, sharpness: 0.3 + 0.5 * l, duration: 0.25 + 0.75 * l),
            HapticSpec(time: 0, intensity: 0.4 + 0.6 * l, sharpness: 0.6, duration: 0, transient: true),
        ], fallbackKind: .heavy)
    }

    /// Własny krótki impuls (intensywność/ostrość/czas) — telefon + pad.
    func playCustom(intensity: Float, sharpness: Float, duration: Float) {
        playSpecs([
            HapticSpec(time: 0, intensity: intensity, sharpness: sharpness, duration: duration),
        ], fallbackKind: nil)
    }

    /// Sygnatura kategorii posta (58): rozpoznawalny impuls per dominująca cecha.
    func pulseForPost(_ post: PostData) {
        let tags = Set((post.tags ?? []).map(\.name))
        if tags.contains("futanari") { pulse(kind: .favorite); return }
        if tags.contains("cum") || tags.contains("cum_puddle") { playCustom(intensity: 0.7, sharpness: 0.4, duration: 0.25); return }
        if tags.contains("bondage") || tags.contains("bdsm") { pulse(kind: .heavy); return }
        if tags.contains("feet") || tags.contains("barefoot") { playCustom(intensity: 0.4, sharpness: 0.7, duration: 0.18); return }
        pulse(kind: .selection)
    }

    /// Puls źródła (69): krótki, rozpoznawalny impuls per provider wyników.
    func pulseForSource(_ source: String) {
        switch source {
        case "danbooru": playCustom(intensity: 0.35, sharpness: 0.6, duration: 0.06)
        case "e621": playCustom(intensity: 0.4, sharpness: 0.5, duration: 0.1)
        case "gelbooru", "rule34": playCustom(intensity: 0.45, sharpness: 0.4, duration: 0.12)
        case "konachan": playCustom(intensity: 0.4, sharpness: 0.6, duration: 0.09)
        case "yandere": playCustom(intensity: 0.5, sharpness: 0.5, duration: 0.14)
        default: pulse(kind: .selection)
        }
    }
}
