import Foundation
import SwiftUI
import UIKit
import PhotosUI

// MARK: - Miara (natywna zakładka iOS)
//
// Odpowiednik webowej zakładki Miara (web/app.js: measure*, web/index.html:
// sekcja Miara). Wzory 1:1 z weba, z przeliczeniem px -> pt (iOS liczy
// w punktach, skala ekranu się skraca):
//   mm/pt = wysokość_obudowy_mm / wysokość_ekranu_pt
//   wynik_cm = odległość_pt * mm/pt / 10
// Zdjęcie: wyłącznie lokalnie (PhotosPicker -> UIImage w pamięci), bez sieci.
// Linie na zdjęciu ustawiane TYLKO ręcznie — brak automatycznego wykrywania
// sylwetki (webowa analiza auto/canvas nie jest tu reimplementowana).

private struct MeasurePhonePreset: Identifiable {
    let id: String
    let label: String
    let widthMm: Double
    let heightMm: Double
}

/// Wpis historii pomiaru (web: {date ISO, cm, model}, maks. 8).
private struct MeasureHistoryItem: Codable {
    let date: String // ISO8601
    let cm: Double
    let model: String
}

private struct MeasureBraSizeInfo {
    let band: Int
    let cup: String
    let label: String
    let sisters: [String]
}

private struct MeasurePhotoEstimateCalc {
    let valid: Bool
    let scaleMmPerPt: Double
    let riseCm: Double
    let projectionCm: Double
    let bustCm: Double
    let bra: MeasureBraSizeInfo?
}

// MARK: - Pomocnicze (formuły 1:1 z weba)

/// Parsuje liczbę PL/EN (przecinek lub kropka), jak parseMeasureNum w webie.
private func measureParseDouble(_ text: String) -> Double? {
    let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else { return nil }
    return Double(trimmed.replacingOccurrences(of: ",", with: "."))
}

/// Formatuje jak measureFmt w webie: stała liczba miejsc, polski przecinek.
private func measureFormatPL(_ value: Double, places: Int) -> String {
    guard value.isFinite else { return "—" }
    return String(format: "%.\(places)f", value).replacingOccurrences(of: ".", with: ",")
}

/// Miseczka wg długości w cm (parodia 18+, tabela A z weba).
private func measureCupByLengthCm(_ cm: Double) -> String {
    guard cm.isFinite else { return "—" }
    if cm < 8 { return "AA" }
    if cm < 11 { return "A" }
    if cm < 14 { return "B" }
    if cm < 17 { return "C" }
    if cm < 20 { return "D" }
    if cm < 23 { return "DD" }
    if cm < 26 { return "E" }
    return "F"
}

/// Miseczka wg różnicy obwodów co 12,5 cm (parodia, tabela B z weba).
private func measureCupByDiffCm(_ diffCm: Double) -> String {
    guard diffCm.isFinite else { return "—" }
    if diffCm < 10 { return "AA" }
    if diffCm < 12.5 { return "A" }
    if diffCm < 15 { return "B" }
    if diffCm < 17.5 { return "C" }
    if diffCm < 20 { return "D" }
    if diffCm < 22.5 { return "DD" }
    if diffCm < 25 { return "E" }
    if diffCm < 27.5 { return "F" }
    return "G"
}

private let measureCupOrder = ["AA", "A", "B", "C", "D", "DD", "E", "F", "G", "H", "I", "J"]

/// Rozmiar EU (parodia): band = clamp(60...130, zaokrąglenie obwodu do 5) + miseczka.
/// Siostrzane: band-5 z cup+1, band+5 z cup-1 (jak measureBraSize w webie).
private func measureBraSize(underCm: Double, diffCm: Double) -> MeasureBraSizeInfo? {
    guard underCm > 0, diffCm.isFinite else { return nil }
    let band = min(130, max(60, 5 * Int((underCm / 5).rounded())))
    let cup = measureCupByDiffCm(diffCm)
    var sisters: [String] = []
    if let idx = measureCupOrder.firstIndex(of: cup) {
        if idx + 1 < measureCupOrder.count, band - 5 >= 60 {
            sisters.append("\(band - 5)\(measureCupOrder[idx + 1])")
        }
        if idx - 1 >= 0, band + 5 <= 130 {
            sisters.append("\(band + 5)\(measureCupOrder[idx - 1])")
        }
    }
    return MeasureBraSizeInfo(band: band, cup: cup, label: "\(band)\(cup)", sisters: sisters)
}

// MARK: - Widoki pomocnicze

private struct MeasureResultBox: View {
    let label: String
    let value: String
    var unit: String? = nil

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(label)
                .font(.caption)
                .foregroundStyle(.secondary)
            HStack(alignment: .firstTextBaseline, spacing: 4) {
                Text(value)
                    .font(.title3.bold())
                    .monospacedDigit()
                if let unit {
                    Text(unit)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(10)
        .background(Color.secondary.opacity(0.12), in: RoundedRectangle(cornerRadius: 10))
        .frame(minHeight: 44)
    }
}

/// Pozioma linia na ramce zdjęcia (góra/pod biustem). Pozycja Y jako ułamek
/// wysokości ramki (0...1); przeciąganie ograniczone do ramki przez
/// przeliczenie translacji gestu na ułamek rozmiaru z GeometryReader rodzica.
private struct MeasurePhotoHorizontalLine: View {
    @Binding var value: Double
    let containerWidth: CGFloat
    let containerHeight: CGFloat
    let label: String
    let color: Color

    @State private var dragStart: Double?

    var body: some View {
        ZStack {
            Rectangle()
                .fill(color)
                .frame(width: containerWidth, height: 3)
            HStack(spacing: 6) {
                Text(label)
                    .font(.caption2.bold())
                    .foregroundStyle(.white)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Color.black.opacity(0.55), in: Capsule())
                Spacer()
                Image(systemName: "arrow.up.arrow.down.circle.fill")
                    .font(.title3)
                    .foregroundStyle(color)
                    .background(Circle().fill(Color.black.opacity(0.35)))
                Spacer()
            }
            .padding(.horizontal, 8)
        }
        .frame(width: containerWidth, height: 44)
        .contentShape(Rectangle())
        .position(x: containerWidth / 2, y: containerHeight * CGFloat(value))
        .gesture(dragGesture)
        .accessibilityLabel(label)
    }

    private var dragGesture: some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { gesture in
                if dragStart == nil { dragStart = value }
                let base = dragStart ?? value
                let h = max(Double(containerHeight), 1)
                value = min(1, max(0, base + Double(gesture.translation.height) / h))
            }
            .onEnded { _ in dragStart = nil }
    }
}

/// Pionowa linia na ramce zdjęcia (lewa/prawa szerokość pod biustem).
/// Pozycja X jako ułamek szerokości ramki (0...1), gest ograniczony do ramki.
private struct MeasurePhotoVerticalLine: View {
    @Binding var value: Double
    let containerWidth: CGFloat
    let containerHeight: CGFloat
    let label: String
    let color: Color

    @State private var dragStart: Double?

    var body: some View {
        ZStack {
            Rectangle()
                .fill(color)
                .frame(width: 3, height: containerHeight)
            VStack(spacing: 6) {
                Text(label)
                    .font(.caption2.bold())
                    .foregroundStyle(.white)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Color.black.opacity(0.55), in: Capsule())
                Spacer()
                Image(systemName: "arrow.left.arrow.right.circle.fill")
                    .font(.title3)
                    .foregroundStyle(color)
                    .background(Circle().fill(Color.black.opacity(0.35)))
                Spacer()
            }
            .padding(.vertical, 8)
        }
        .frame(width: 44, height: containerHeight)
        .contentShape(Rectangle())
        .position(x: containerWidth * CGFloat(value), y: containerHeight / 2)
        .gesture(dragGesture)
        .accessibilityLabel(label)
    }

    private var dragGesture: some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { gesture in
                if dragStart == nil { dragStart = value }
                let base = dragStart ?? value
                let w = max(Double(containerWidth), 1)
                value = min(1, max(0, base + Double(gesture.translation.width) / w))
            }
            .onEnded { _ in dragStart = nil }
    }
}

// MARK: - MeasureView

struct MeasureView: View {
    private static let presets: [MeasurePhonePreset] = [
        .init(id: "iphone13", label: "iPhone 13", widthMm: 71.5, heightMm: 146.7),
        .init(id: "iphone13-pro-max", label: "iPhone 13 Pro Max", widthMm: 78.1, heightMm: 160.8),
        .init(id: "s24", label: "Samsung Galaxy S24", widthMm: 70.6, heightMm: 147.0),
        .init(id: "s24-ultra", label: "Samsung Galaxy S24 Ultra", widthMm: 79.0, heightMm: 162.3),
        .init(id: "pixel8", label: "Google Pixel 8", widthMm: 70.8, heightMm: 150.5),
        .init(id: "custom", label: "Własny", widthMm: 0, heightMm: 0),
    ]

    /// Klucz UserDefaults historii (web: tg_measure_history).
    private static let historyKey = "tg_ios_measure_history"

    /// Wysokość sceny linijki [pt].
    private let sceneHeight: CGFloat = 420

    // Linijka — stan.
    @State private var selectedPresetID = "iphone13"
    @State private var customWidthText = ""
    @State private var customHeightText = ""
    /// Odległość kreski od stałego zera (góra sceny) [pt], clamp 0...sceneHeight.
    @State private var lineY: CGFloat = 147
    @State private var rulerDragStartY: CGFloat?
    @State private var manualCmText = ""
    @State private var history: [MeasureHistoryItem] = []
    @FocusState private var fieldFocused: Bool

    // Zdjęcie — stan.
    @State private var showPhotoPicker = false
    @State private var photoItem: PhotosPickerItem?
    @State private var photoImage: UIImage?
    @State private var underbustText = "75"
    /// Pozycje 4 linii jako ułamki rozmiaru ramki (web photoLines).
    @State private var photoLineTop: Double = 0.30
    @State private var photoLineBottom: Double = 0.70
    @State private var photoLineLeft: Double = 0.25
    @State private var photoLineRight: Double = 0.75
    @State private var photoStageSize: CGSize = .zero

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                header
                rulerCard
                photoCard
            }
            .padding(16)
        }
        .navigationTitle("Miara")
        .onAppear { history = loadHistoryItems() }
        .toolbar {
            ToolbarItemGroup(placement: .keyboard) {
                Spacer()
                Button("Gotowe") { fieldFocused = false }
                    .frame(minHeight: 44)
            }
        }
    }

    // MARK: Nagłówek

    private var header: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Miara")
                .font(.largeTitle.bold())
            Text("Humorystyczne narzędzie pomiarowe 18+ — parodia, nie pomiar medyczny")
                .font(.subheadline)
                .foregroundStyle(.secondary)
        }
    }

    // MARK: Karta linijki

    private var rulerCard: some View {
        card {
            Text("Telefon jako miarka")
                .font(.headline)
            Text("Przyłóż przedmiot do ekranu i przeciągnij kreskę od stałego zera u góry sceny. Wynik zależy od kalibracji modelu — to tylko żartobliwa miarka.")
                .font(.footnote)
                .foregroundStyle(.secondary)

            Picker("Model telefonu", selection: $selectedPresetID) {
                ForEach(Self.presets) { preset in
                    if preset.id == "custom" {
                        Text("Własny").tag(preset.id)
                    } else {
                        Text("\(preset.label) (\(measureFormatPL(preset.widthMm, places: 1)) × \(measureFormatPL(preset.heightMm, places: 1)) mm)").tag(preset.id)
                    }
                }
            }
            .pickerStyle(.menu)
            .frame(minHeight: 44)

            if isCustomPreset {
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Szerokość obudowy [mm]")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        TextField("np. 71,5", text: $customWidthText)
                            .keyboardType(.decimalPad)
                            .focused($fieldFocused)
                            .textFieldStyle(.roundedBorder)
                            .frame(minHeight: 44)
                    }
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Wysokość obudowy [mm]")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        TextField("np. 146,7", text: $customHeightText)
                            .keyboardType(.decimalPad)
                            .focused($fieldFocused)
                            .textFieldStyle(.roundedBorder)
                            .frame(minHeight: 44)
                    }
                }
            }

            calibrationNote

            rulerScene

            HStack(spacing: 12) {
                Button { adjustLine(byCm: -0.1) } label: {
                    Text("− 0,1 cm").frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.bordered)
                .disabled(mmPerPt <= 0)

                Button { adjustLine(byCm: 0.1) } label: {
                    Text("+ 0,1 cm").frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.bordered)
                .disabled(mmPerPt <= 0)
            }

            Text(distanceText)
                .font(.caption2)
                .foregroundStyle(.secondary)

            HStack(spacing: 12) {
                MeasureResultBox(label: "Wynik", value: measureFormatPL(currentCm, places: 2), unit: "cm")
                MeasureResultBox(label: "Cale (″)", value: measureFormatPL(currentCm / 2.54, places: 2), unit: "″")
                MeasureResultBox(label: "Odpowiednik rozmiaru biustu (parodia)", value: measureCupByLengthCm(currentCm))
            }

            VStack(alignment: .leading, spacing: 4) {
                Text("Wynik zmierzony linijką [cm]")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                TextField("np. 14,5", text: $manualCmText)
                    .keyboardType(.decimalPad)
                    .focused($fieldFocused)
                    .textFieldStyle(.roundedBorder)
                    .frame(minHeight: 44)
                Text(manualResultText)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }

            Button { saveMeasurement() } label: {
                Text("Zapisz pomiar").frame(maxWidth: .infinity, minHeight: 44)
            }
            .buttonStyle(.borderedProminent)
            .disabled(saveCm == nil)

            if saveCm == nil {
                Text("Przeciągnij kreskę albo wpisz wynik ręcznie, a potem zapisz pomiar.")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }

            historySection
        }
    }

    @ViewBuilder
    private func card<Content: View>(@ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            content()
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 16))
        .overlay(RoundedRectangle(cornerRadius: 16).stroke(Color.primary.opacity(0.08), lineWidth: 1))
    }

    @ViewBuilder
    private var calibrationNote: some View {
        if mmPerPt > 0, let heightMm = effectiveHeightMm, heightMm > 0 {
            Text("Formuła (pion): mm/pt = wysokość obudowy (\(measureFormatPL(heightMm, places: 1)) mm) / wysokość ekranu (\(measureFormatPL(Double(screenHeightPt), places: 0)) pt) = \(measureFormatPL(mmPerPt, places: 4)) mm/pt. Wynik [cm] = odległość [pt] × mm/pt / 10.")
                .font(.caption2)
                .foregroundStyle(.secondary)
        } else if mmPerPt > 0, let widthMm = effectiveWidthMm, widthMm > 0 {
            Text("Kalibracja (awaryjnie z szerokości): mm/pt = szerokość obudowy (\(measureFormatPL(widthMm, places: 1)) mm) / szerokość ekranu (\(measureFormatPL(Double(screenWidthPt), places: 0)) pt) = \(measureFormatPL(mmPerPt, places: 4)) mm/pt. Wynik [cm] = odległość [pt] × mm/pt / 10.")
                .font(.caption2)
                .foregroundStyle(.secondary)
        } else {
            Text("Uzupełnij wymiary własne (wysokość obudowy [mm]), aby policzyć kalibrację: mm/pt = wysokość obudowy / wysokość ekranu [pt].")
                .font(.caption2)
                .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder
    private var rulerScene: some View {
        ZStack(alignment: .topLeading) {
            rulerCanvas

            Text("cm od zera")
                .font(.caption2)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .trailing)
                .padding(8)

            if mmPerPt <= 0 {
                Text("Uzupełnij wysokość obudowy\n(własny model), aby zobaczyć podziałkę.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity, alignment: .center)
                    .padding(.top, 60)
            }

            rulerHandle
        }
        .frame(height: sceneHeight)
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(Color.primary.opacity(0.15), lineWidth: 1))
    }

    /// Tło linijki: kreski co ~1 cm wg kalibracji + podpisy co 5 cm (Canvas).
    private var rulerCanvas: some View {
        Canvas { context, size in
            let rect = CGRect(origin: .zero, size: size)
            context.fill(Path(rect), with: GraphicsContext.Shading.color(Color.secondary.opacity(0.08)))
            guard mmPerPt > 0 else { return }
            let ptPerCm = 10.0 / mmPerPt
            guard ptPerCm > 0 else { return }
            var cm = 0.0
            var iterations = 0
            while cm * ptPerCm <= Double(size.height) + 0.5 {
                iterations += 1
                if iterations > 400 { break }
                let y = CGFloat(cm * ptPerCm)
                let isFiveCm = Int(cm.rounded()) % 5 == 0
                let tickLength: CGFloat = isFiveCm ? min(size.width, 30) : min(size.width, 16)
                var tick = Path()
                tick.move(to: CGPoint(x: 0, y: y))
                tick.addLine(to: CGPoint(x: tickLength, y: y))
                context.stroke(
                    tick,
                    with: GraphicsContext.Shading.color(Color.primary.opacity(isFiveCm ? 0.85 : 0.4)),
                    lineWidth: isFiveCm ? 1.5 : 1
                )
                if isFiveCm {
                    context.draw(
                        Text("\(Int(cm.rounded()))")
                            .font(.system(size: 10))
                            .foregroundStyle(Color.secondary),
                        at: CGPoint(x: tickLength + 8, y: y),
                        anchor: .leading
                    )
                }
                cm += 1
            }
        }
    }

    /// Przeciągalna kreska pomiarowa (tylko Y, clamp do sceny).
    private var rulerHandle: some View {
        ZStack {
            Rectangle()
                .fill(Color.orange)
                .frame(height: 3)
            HStack {
                Spacer()
                Image(systemName: "arrow.up.arrow.down")
                    .font(.caption.bold())
                    .foregroundStyle(.white)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(Color.orange, in: Capsule())
                Spacer()
            }
        }
        .frame(height: 44)
        .frame(maxWidth: .infinity)
        .contentShape(Rectangle())
        .offset(y: lineY - 22)
        .gesture(rulerDragGesture)
        .accessibilityLabel("Przeciągalna linia pomiarowa")
    }

    private var rulerDragGesture: some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { gesture in
                if rulerDragStartY == nil { rulerDragStartY = lineY }
                let base = rulerDragStartY ?? lineY
                lineY = min(sceneHeight, max(0, base + gesture.translation.height))
            }
            .onEnded { _ in rulerDragStartY = nil }
    }

    @ViewBuilder
    private var historySection: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Historia (ostatnie 8)")
                .font(.subheadline.bold())
            if history.isEmpty {
                Text("Brak zapisanych pomiarów.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            } else {
                ForEach(Array(history.enumerated()), id: \.offset) { entry in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text("\(historyDateText(entry.element.date)) · \(measureFormatPL(entry.element.cm, places: 2)) cm · \(entry.element.model)")
                            .font(.footnote)
                        Spacer()
                        Button {
                            history.remove(at: entry.offset)
                            persistHistory()
                        } label: {
                            Text("×")
                                .font(.title3)
                                .frame(minWidth: 44, minHeight: 44)
                        }
                        .accessibilityLabel("Usuń pomiar")
                    }
                }
            }
            Text(historyStatsText)
                .font(.caption2)
                .foregroundStyle(.secondary)
        }
    }

    // MARK: Karta zdjęcia

    private var photoCard: some View {
        card {
            Text("Szacunek rozmiaru biustu ze zdjęcia")
                .font(.headline)
            Text("Szacunek poglądowy — nie pomiar medyczny (parodia). Zdjęcie jest przetwarzane wyłącznie lokalnie na urządzeniu — nie jest wysyłane do sieci. Linie ustawiasz ręcznie (bez automatycznego wykrywania sylwetki).")
                .font(.footnote)
                .foregroundStyle(.secondary)

            HStack(spacing: 12) {
                Button { showPhotoPicker = true } label: {
                    Text("Wybierz zdjęcie").frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.bordered)

                if photoImage != nil {
                    Button { clearPhoto() } label: {
                        Text("Wyczyść zdjęcie").frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                }
            }

            VStack(alignment: .leading, spacing: 4) {
                Text("Obwód pod biustem [cm]")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                TextField("np. 75", text: $underbustText)
                    .keyboardType(.decimalPad)
                    .focused($fieldFocused)
                    .textFieldStyle(.roundedBorder)
                    .frame(minHeight: 44)
                if !underbustIsValid {
                    Text("Bez poprawnego obwodu przyjmuje się umowne 75 cm (sama proporcja).")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
            }

            Text("Ustaw 4 linie na zdjęciu: góra/fullest i pod biustem (poziome), lewą i prawą szerokość pod biustem (pionowe). Skala: mm/pt = (obwód pod biustem × 10) / odległość linii pionowych [pt]; rise = odległość linii poziomych × skala; projekcja = rise × 0,55; obwód biustu = pod biustem + projekcja.")
                .font(.caption2)
                .foregroundStyle(.secondary)

            photoStage

            HStack(spacing: 12) {
                MeasureResultBox(label: "Obwód biustu (szacunek)", value: photoBustText, unit: "cm")
                MeasureResultBox(label: "Miseczka (parodia)", value: photoCupText)
            }
            HStack(spacing: 12) {
                MeasureResultBox(label: "Rise", value: photoRiseText, unit: "cm")
                MeasureResultBox(label: "Rozmiar EU (parodia)", value: photoBraText)
            }

            Text(photoDetailText)
                .font(.caption2)
                .foregroundStyle(.secondary)
        }
        .photosPicker(isPresented: $showPhotoPicker, selection: $photoItem, matching: .images)
        .onChange(of: photoItem) { _, newItem in
            loadPickedPhoto(newItem)
        }
    }

    @ViewBuilder
    private var photoStage: some View {
        if let photoImage {
            GeometryReader { geo in
                ZStack {
                    Image(uiImage: photoImage)
                        .resizable()
                        .scaledToFill()
                        .frame(width: geo.size.width, height: geo.size.height)
                        .clipped()

                    MeasurePhotoHorizontalLine(
                        value: $photoLineTop,
                        containerWidth: geo.size.width,
                        containerHeight: geo.size.height,
                        label: "góra / fullest",
                        color: .orange
                    )
                    MeasurePhotoHorizontalLine(
                        value: $photoLineBottom,
                        containerWidth: geo.size.width,
                        containerHeight: geo.size.height,
                        label: "pod biustem",
                        color: .green
                    )
                    MeasurePhotoVerticalLine(
                        value: $photoLineLeft,
                        containerWidth: geo.size.width,
                        containerHeight: geo.size.height,
                        label: "lewa",
                        color: .teal
                    )
                    MeasurePhotoVerticalLine(
                        value: $photoLineRight,
                        containerWidth: geo.size.width,
                        containerHeight: geo.size.height,
                        label: "prawa",
                        color: .pink
                    )
                }
                .onAppear { photoStageSize = geo.size }
                .onChange(of: geo.size) { _, newSize in photoStageSize = newSize }
            }
            .frame(height: 360)
            .clipShape(RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(Color.primary.opacity(0.15), lineWidth: 1))
        } else {
            VStack(spacing: 8) {
                Image(systemName: "photo.on.rectangle.angled")
                    .font(.largeTitle)
                    .foregroundStyle(.secondary)
                Text("Wybierz zdjęcie, aby ustawić 4 linie pomiarowe.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, minHeight: 180)
            .background(Color.secondary.opacity(0.08), in: RoundedRectangle(cornerRadius: 12))
        }
    }

    // MARK: - Wyliczenia (linijka)

    private var screenHeightPt: CGFloat { UIScreen.main.bounds.height }
    private var screenWidthPt: CGFloat { UIScreen.main.bounds.width }

    private var selectedPreset: MeasurePhonePreset {
        Self.presets.first { $0.id == selectedPresetID } ?? Self.presets[0]
    }

    private var isCustomPreset: Bool { selectedPresetID == "custom" }

    private var effectiveWidthMm: Double? {
        if isCustomPreset { return measureParseDouble(customWidthText) }
        return selectedPreset.widthMm
    }

    private var effectiveHeightMm: Double? {
        if isCustomPreset { return measureParseDouble(customHeightText) }
        return selectedPreset.heightMm
    }

    /// mm/pt = wysokość_obudowy_mm / wysokość_ekranu_pt.
    /// Fallback z szerokości (jak w webie), 0 gdy brak wymiarów.
    private var mmPerPt: Double {
        if let heightMm = effectiveHeightMm, heightMm > 0, screenHeightPt > 0 {
            return heightMm / Double(screenHeightPt)
        }
        if let widthMm = effectiveWidthMm, widthMm > 0, screenWidthPt > 0 {
            return widthMm / Double(screenWidthPt)
        }
        return 0
    }

    /// wynik_cm = odległość_pt * mm/pt / 10.
    private var currentCm: Double {
        mmPerPt > 0 ? Double(lineY) * mmPerPt / 10 : 0
    }

    private var distanceText: String {
        if mmPerPt > 0 {
            return "Odległość od zera: \(Int(lineY.rounded())) pt · kalibracja: \(measureFormatPL(mmPerPt, places: 4)) mm/pt. Tło sceny ma podziałkę co ok. 1 cm wg kalibracji."
        }
        return "Odległość od zera: \(Int(lineY.rounded())) pt · kalibracja: — mm/pt. Uzupełnij wymiary własne, aby narysować podziałkę co 1 cm."
    }

    /// Krok przycisków −/+ to 0,1 cm = 1 mm, przeliczany na punkty.
    private func adjustLine(byCm deltaCm: Double) {
        guard mmPerPt > 0 else { return }
        let deltaPt = CGFloat(deltaCm * 10 / mmPerPt)
        lineY = min(sceneHeight, max(0, lineY + deltaPt))
    }

    private var manualCm: Double? {
        guard let parsed = measureParseDouble(manualCmText), parsed >= 0 else { return nil }
        return parsed
    }

    private var manualResultText: String {
        guard let manualCm else { return "Po wpisaniu przeliczy cale i odpowiednik." }
        return "\(measureFormatPL(manualCm, places: 2)) cm = \(measureFormatPL(manualCm / 2.54, places: 2)) cala · odpowiednik rozmiaru biustu (parodia): \(measureCupByLengthCm(manualCm))."
    }

    /// Zapis: najpierw ręczny wynik (jak w webie), potem kreska; wymóg > 0.
    private var saveCm: Double? {
        if let manualCm, manualCm > 0 { return manualCm }
        return currentCm > 0 ? currentCm : nil
    }

    // MARK: Historia (UserDefaults, JSON, maks. 8)

    private func loadHistoryItems() -> [MeasureHistoryItem] {
        guard let data = UserDefaults.standard.data(forKey: Self.historyKey),
              let items = try? JSONDecoder().decode([MeasureHistoryItem].self, from: data) else {
            return []
        }
        return Array(items.prefix(8))
    }

    private func persistHistory() {
        if let data = try? JSONEncoder().encode(Array(history.prefix(8))) {
            UserDefaults.standard.set(data, forKey: Self.historyKey)
        }
    }

    @MainActor
    private func saveMeasurement() {
        guard let cm = saveCm, cm > 0 else { return }
        let roundedCm = (cm * 100).rounded() / 100
        let item = MeasureHistoryItem(
            date: ISO8601DateFormatter().string(from: Date()),
            cm: roundedCm,
            model: selectedPreset.label
        )
        history.insert(item, at: 0)
        history = Array(history.prefix(8))
        persistHistory()
        DualSenseBridge.shared.pulse(kind: .selection)
    }

    private func historyDateText(_ iso: String) -> String {
        guard let date = ISO8601DateFormatter().date(from: iso) else { return iso }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "pl_PL")
        formatter.dateFormat = "d MMM, HH:mm"
        return formatter.string(from: date)
    }

    private var historyStatsText: String {
        let values = history.map(\.cm).filter { $0.isFinite && $0 > 0 }.sorted()
        guard !values.isEmpty else { return "Statystyki pojawią się po zapisaniu pomiarów." }
        let sum = values.reduce(0, +)
        let median: Double = values.count % 2 == 1
            ? values[(values.count - 1) / 2]
            : (values[values.count / 2 - 1] + values[values.count / 2]) / 2
        return "Statystyki (\(values.count)): min \(measureFormatPL(values.first ?? 0, places: 2)) · max \(measureFormatPL(values.last ?? 0, places: 2)) · średnia \(measureFormatPL(sum / Double(values.count), places: 2)) · mediana \(measureFormatPL(median, places: 2)) cm."
    }

    // MARK: - Wyliczenia (zdjęcie)

    private var underbustIsValid: Bool {
        guard let parsed = measureParseDouble(underbustText) else { return false }
        return parsed > 0
    }

    /// Obwód pod biustem [cm]; bez poprawnej wartości umowne 75 (jak w webie).
    private var underbustCm: Double {
        guard let parsed = measureParseDouble(underbustText), parsed > 0 else { return 75 }
        return parsed
    }

    /// Wzory ze zdjęcia 1:1 z weba (px -> pt):
    /// scale = (obwód × 10) / odl_pionowa; rise = odl_pozioma × scale / 10;
    /// projekcja = rise × 0,55; obwód biustu = obwód + projekcja.
    private var photoEstimate: MeasurePhotoEstimateCalc {
        let under = underbustCm
        let vDistPt = abs(photoLineBottom - photoLineTop) * Double(photoStageSize.height)
        let hDistPt = abs(photoLineRight - photoLineLeft) * Double(photoStageSize.width)
        guard photoImage != nil, under > 0, hDistPt > 0, photoStageSize.height > 0 else {
            return MeasurePhotoEstimateCalc(valid: false, scaleMmPerPt: 0, riseCm: 0, projectionCm: 0, bustCm: 0, bra: nil)
        }
        let scaleMmPerPt = (under * 10) / hDistPt
        let riseCm = (vDistPt * scaleMmPerPt) / 10
        let projectionCm = riseCm * 0.55
        let bustCm = under + projectionCm
        return MeasurePhotoEstimateCalc(
            valid: true,
            scaleMmPerPt: scaleMmPerPt,
            riseCm: riseCm,
            projectionCm: projectionCm,
            bustCm: bustCm,
            bra: measureBraSize(underCm: under, diffCm: projectionCm)
        )
    }

    private var photoBustText: String {
        photoEstimate.valid ? measureFormatPL(photoEstimate.bustCm, places: 1) : "—"
    }

    private var photoRiseText: String {
        photoEstimate.valid ? measureFormatPL(photoEstimate.riseCm, places: 2) : "—"
    }

    private var photoCupText: String {
        photoEstimate.valid ? measureCupByDiffCm(photoEstimate.projectionCm) : "—"
    }

    private var photoBraText: String {
        guard photoEstimate.valid else { return "—" }
        return photoEstimate.bra?.label ?? "—"
    }

    private var photoDetailText: String {
        guard photoImage != nil else {
            return "Wczytaj zdjęcie i ustaw linie ręcznie (góra/fullest, pod biustem, lewa/prawa)."
        }
        guard photoEstimate.valid else {
            return "Uzupełnij obwód pod biustem i ustaw linie pionowe w różnych miejscach."
        }
        let estimate = photoEstimate
        var sizeText = ""
        if let bra = estimate.bra {
            sizeText = " · rozmiar EU (parodia): \(bra.label)"
            if !bra.sisters.isEmpty {
                sizeText += " (siostrzane: \(bra.sisters.joined(separator: ", ")))"
            }
        }
        return "Skala: \(measureFormatPL(estimate.scaleMmPerPt, places: 4)) mm/pt · rise: \(measureFormatPL(estimate.riseCm, places: 2)) cm · projekcja = rise × 0,55 = \(measureFormatPL(estimate.projectionCm, places: 2)) cm · obwód biustu = \(measureFormatPL(underbustCm, places: 1)) + \(measureFormatPL(estimate.projectionCm, places: 2)) = \(measureFormatPL(estimate.bustCm, places: 1)) cm\(sizeText) (szacunek poglądowy — nie pomiar medyczny)."
    }

    private func loadPickedPhoto(_ item: PhotosPickerItem?) {
        guard let item else { return }
        Task { @MainActor in
            do {
                if let data = try await item.loadTransferable(type: Data.self),
                   let image = UIImage(data: data) {
                    photoImage = image
                }
            } catch {
                photoImage = nil
            }
        }
    }

    private func clearPhoto() {
        photoImage = nil
        photoItem = nil
        photoLineTop = 0.30
        photoLineBottom = 0.70
        photoLineLeft = 0.25
        photoLineRight = 0.75
    }
}
