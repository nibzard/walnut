import SwiftUI
import UIKit

struct DemoNut: Identifiable, Sendable {
    let name: String
    let subject: String
    let contents: String
    let question: String
    let appearance: String

    var id: String { name }
    var file: URL? { Bundle.main.url(forResource: name, withExtension: "nut") }

    private init(_ name: String, _ kind: NutKind, _ look: String, subject: String, contents: String, question: String) {
        self.name = name
        self.subject = subject
        self.contents = contents
        self.question = question
        appearance = kind.tagging(look + "00000000000000000000")
    }

    static let all = [
        DemoNut(
            "Basil", .pistachio, "000100010000", subject: "Balcony garden",
            contents: "14 plants and 215 care records", question: "Which plants need a check?"
        ),
        DemoNut(
            "Scout", .peanut, "000001000101", subject: "Movie club",
            contents: "80 movies and 24 movie nights", question: "What should we watch on Friday?"
        ),
        DemoNut(
            "Cortex", .pecan, "000202020002", subject: "Research library",
            contents: "30 papers and 24 citations", question: "Does time decay help?"
        ),
        DemoNut(
            "Walnut", .walnut, "000100000103", subject: "How Walnut works",
            contents: "29 files and 6 investigations", question: "Why do you use SQLite?"
        )
    ].filter { $0.file != nil }
}

struct DemoNutsSheet: View {
    @ObservedObject var store: NutStore
    let isFirstStart: Bool

    @Environment(\.dismiss) private var dismiss
    @State private var chosen: Set<String> = []
    @State private var isAdding = false
    @State private var errorText: String?

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text("Each one brings example data and a few chats. The people, plants, movies and papers are made up.")
                        .foregroundStyle(WalnutTheme.inkMuted)
                        .padding(.bottom, 4)
                    ForEach(DemoNut.all) { demo in card(for: demo) }
                    if let errorText {
                        Label(errorText, systemImage: "exclamationmark.circle")
                            .font(.footnote)
                            .foregroundStyle(WalnutTheme.caution)
                    }
                    if isFirstStart {
                        Text("To add them later, tap the name of your Nut.")
                            .font(.footnote)
                            .foregroundStyle(WalnutTheme.inkMuted)
                    }
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 8)
            }
            .safeAreaInset(edge: .bottom) {
                Button(action: add) {
                    HStack(spacing: 8) {
                        if isAdding { ProgressView().tint(WalnutTheme.canvas) }
                        Text(chosen.isEmpty ? "Choose a Nut" : "Add \(chosen.count) \(chosen.count == 1 ? "Nut" : "Nuts")")
                    }
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(PrimaryButtonStyle())
                .disabled(chosen.isEmpty || isAdding)
                .accessibilityIdentifier("demo-add")
                .padding(.horizontal, 20)
                .padding(.vertical, 10)
                .background(WalnutTheme.canvas)
            }
            .background(WalnutTheme.canvas)
            .navigationTitle(isFirstStart ? "Meet some Nuts" : "Demo Nuts")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(isFirstStart ? "Skip" : "Cancel") { dismiss() }
                }
            }
        }
        .interactiveDismissDisabled(isAdding)
    }

    private func card(for demo: DemoNut) -> some View {
        let isAdded = store.hasNut(named: demo.name)
        let isChosen = chosen.contains(demo.id)
        return Button {
            if isChosen { chosen.remove(demo.id) } else { chosen.insert(demo.id) }
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
        } label: {
            HStack(spacing: 12) {
                WalnutCreatureView(
                    appearance: NutAppearance.from(seed: demo.appearance),
                    mood: isChosen ? .happy : .ready, size: 84, animated: isChosen
                )
                VStack(alignment: .leading, spacing: 3) {
                    Text(demo.name)
                        .font(.system(.headline, design: .rounded).weight(.bold))
                    Text(demo.subject)
                        .font(.subheadline.weight(.medium))
                    Text(demo.contents)
                        .font(.footnote)
                        .foregroundStyle(WalnutTheme.inkMuted)
                    Text("“\(demo.question)”")
                        .font(.footnote.italic())
                        .foregroundStyle(WalnutTheme.inkMuted)
                }
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                if isAdded {
                    Text("Added")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(WalnutTheme.inkMuted)
                } else {
                    Image(systemName: isChosen ? "checkmark.circle.fill" : "circle")
                        .font(.title2)
                        .foregroundStyle(isChosen ? WalnutTheme.ink : WalnutTheme.inkMuted)
                }
            }
            .foregroundStyle(WalnutTheme.ink)
            .padding(.vertical, 8)
            .padding(.leading, 8)
            .padding(.trailing, 16)
            .background(WalnutTheme.surface, in: RoundedRectangle(cornerRadius: 22, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 22, style: .continuous)
                    .strokeBorder(isChosen ? WalnutTheme.ink : WalnutTheme.border, lineWidth: isChosen ? 2 : 1)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(isAdded || isAdding)
        .accessibilityIdentifier("demo-\(demo.name)")
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }

    private func add() {
        isAdding = true
        errorText = nil
        Task {
            defer { isAdding = false }
            do {
                try await store.add(DemoNut.all.filter { chosen.contains($0.id) })
                UINotificationFeedbackGenerator().notificationOccurred(.success)
                dismiss()
            } catch {
                chosen = chosen.filter { !store.hasNut(named: $0) }
                errorText = error.localizedDescription
                UINotificationFeedbackGenerator().notificationOccurred(.error)
            }
        }
    }
}
