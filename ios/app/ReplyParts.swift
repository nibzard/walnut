import SwiftUI
import UIKit

struct ReplyPhotosView: View {
    @ObservedObject var store: NutStore
    let nut: NutRecord
    let photos: [ReplyPhoto]

    var body: some View {
        if photos.count == 1 {
            ReplyPhotoView(store: store, nut: nut, photo: photos[0])
        } else {
            ScrollView(.horizontal) {
                HStack(alignment: .top, spacing: 10) {
                    ForEach(photos) { photo in
                        ReplyPhotoView(store: store, nut: nut, photo: photo)
                            .frame(width: 240)
                    }
                }
            }
            .scrollIndicators(.hidden)
        }
    }
}

private struct ReplyPhotoView: View {
    @ObservedObject var store: NutStore
    let nut: NutRecord
    let photo: ReplyPhoto
    @State private var isMissing = false
    @State private var isOpen = false

    var body: some View {
        if !isMissing {
            let image = store.loadedArtifactImage(for: nut, artifactID: photo.id)
            Button {
                isOpen = true
            } label: {
                VStack(alignment: .leading, spacing: 6) {
                    WalnutTheme.surfaceElevated
                        .aspectRatio(1.6, contentMode: .fit)
                        .overlay {
                            if let image {
                                Image(uiImage: image).resizable().scaledToFill()
                            } else {
                                ProgressView()
                            }
                        }
                        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
                    Text(photo.label)
                        .font(.footnote)
                        .foregroundStyle(WalnutTheme.inkMuted)
                        .lineLimit(1)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(image == nil)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Photo of \(photo.label)")
            .accessibilityAddTraits([.isImage, .isButton])
            .task(id: "\(nut.id):\(photo.id)") {
                isMissing = await store.loadArtifactImage(for: nut, artifactID: photo.id) == nil
            }
            .fullScreenCover(isPresented: $isOpen) {
                if let image { PhotoPage(image: image, label: photo.label) }
            }
        }
    }
}

private struct PhotoPage: View {
    let image: UIImage
    let label: String
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Image(uiImage: image)
                .resizable()
                .scaledToFit()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(WalnutTheme.canvas)
                .accessibilityLabel("Photo of \(label)")
                .navigationTitle(label)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Done", systemImage: "xmark") { dismiss() }
                    }
                }
        }
    }
}

struct TickRow: View {
    let text: String
    let depth: Int
    @AppStorage private var isTicked: Bool

    init(text: String, depth: Int, key: String, startsTicked: Bool) {
        self.text = text
        self.depth = depth
        _isTicked = AppStorage(wrappedValue: startsTicked, key)
    }

    var body: some View {
        Button {
            isTicked.toggle()
            UISelectionFeedbackGenerator().selectionChanged()
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: isTicked ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(isTicked ? WalnutTheme.sprout : WalnutTheme.inkMuted)
                    .frame(width: 18)
                ChatTextView.inline(text)
                    .strikethrough(isTicked)
                    .foregroundStyle(isTicked ? WalnutTheme.inkMuted : WalnutTheme.ink)
                    .lineSpacing(2)
                    .multilineTextAlignment(.leading)
                Spacer(minLength: 0)
            }
            .contentShape(Rectangle().inset(by: -3))
        }
        .buttonStyle(.plain)
        .padding(.leading, CGFloat(depth) * 18)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isToggle)
        .accessibilityValue(isTicked ? "Done" : "Not done")
    }
}

struct CalculatorView: View {
    private static var shown: [String: (value: Int64, rows: [CalculatorRow])] = [:]

    let path: String
    let calculator: ReplyCalculator
    private let key: String
    @State private var value: Int64
    @State private var rows: [CalculatorRow]
    @State private var problem: String?

    init(path: String, message: Int64, calculator: ReplyCalculator) {
        self.path = path
        self.calculator = calculator
        key = "\(path):\(message)"
        let last = Self.shown[key]
        _value = State(initialValue: last?.value ?? calculator.value)
        _rows = State(initialValue: last?.rows ?? [])
    }

    private var title: String {
        calculator.description.isEmpty
            ? calculator.skill.replacingOccurrences(of: "_", with: " ").sentenceCased
            : calculator.description
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title)
                .font(.subheadline)
                .foregroundStyle(WalnutTheme.inkMuted)
            Stepper(value: $value, in: 1...9999) {
                Text("\(value)")
                    .font(.system(.title, design: .rounded).weight(.semibold))
                    .monospacedDigit()
            }
            .accessibilityLabel(title)
            .accessibilityValue("\(value)")
            if let problem {
                Label(problem, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(WalnutTheme.caution)
            }
            ForEach(rows) { row in
                LabeledContent(row.name) {
                    Text(row.amount)
                        .monospacedDigit()
                        .foregroundStyle(WalnutTheme.ink)
                }
            }
        }
        .foregroundStyle(WalnutTheme.ink)
        .padding(16)
        .background(WalnutTheme.surface, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .task(id: value) {
            if !rows.isEmpty { try? await Task.sleep(for: .milliseconds(80)) }
            guard !Task.isCancelled else { return }
            let (path, skill, value) = (path, calculator.skill, value)
            let result = await Task.detached(priority: .userInitiated) {
                Result { try RustBridge.calculate(path: path, skill: skill, value: value) }
            }.value
            guard !Task.isCancelled else { return }
            switch result {
            case .success(let values):
                rows = values
                problem = nil
                Self.shown[key] = (value, values)
            case .failure(let error):
                rows = []
                problem = error.localizedDescription
            }
        }
    }
}
