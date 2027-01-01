import SwiftUI
import UIKit

struct HatchNutSheet: View {
    @ObservedObject var store: NutStore
    let onHatched: (NutRecord) -> Void

    @Environment(\.dismiss) private var dismiss
    @FocusState private var nameFocused: Bool
    @State private var name = ""
    @State private var seed = NutAppearance.randomSeed()
    @State private var kind = NutKind.allCases.randomElement() ?? .walnut
    @State private var isHatching = false
    @State private var errorText: String?

    private let suggestions = ["Pip", "Hazel", "Acorn", "Mochi", "Pebble", "Nib", "Clover", "Bramble"]

    private var availableSuggestions: [String] {
        let existing = Set(store.nuts.map { $0.name.lowercased() })
        return suggestions.filter { !existing.contains($0.lowercased()) }
    }

    private var validationError: String? {
        if name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return nil
        }
        return store.validateNewName(name)
    }

    private var canHatch: Bool {
        !isHatching
            && !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && store.validateNewName(name) == nil
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 14) {
                    VStack(spacing: 10) {
                        WalnutCreatureView(
                            appearance: NutAppearance.from(seed: look),
                            mood: name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? .resting : .happy,
                            size: 116
                        )
                        .accessibilityLabel(
                            name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                                ? "A resting \(kind.name.lowercased()) ready to hatch"
                                : "Preview of \(name), \(kind.name.lowercased())"
                        )
                    }
                    .frame(maxWidth: .infinity)
                    .overlay(alignment: .trailing) {
                        Button {
                            seed = NutAppearance.randomSeed()
                            UIImpactFeedbackGenerator(style: .light).impactOccurred()
                        } label: {
                            Label("New look", systemImage: "shuffle")
                                .font(.caption.weight(.semibold))
                                .labelStyle(StackedLabelStyle())
                                .foregroundStyle(WalnutTheme.ink)
                                .frame(minWidth: 64, minHeight: 56)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }

                    kindPicker

                    VStack(alignment: .leading, spacing: 10) {
                        Text("Name")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(WalnutTheme.inkMuted)
                            .textCase(.uppercase)

                        TextField("Gizmo, Hazel, Pip…", text: $name)
                            .font(.system(.title3, design: .rounded).weight(.medium))
                            .textInputAutocapitalization(.words)
                            .autocorrectionDisabled()
                            .submitLabel(.done)
                            .focused($nameFocused)
                            .onSubmit {
                                if canHatch {
                                    submit()
                                }
                            }
                            .padding(.horizontal, 14)
                            .padding(.vertical, 12)
                            .background(WalnutTheme.surface, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                            .overlay(
                                RoundedRectangle(cornerRadius: 14, style: .continuous)
                                    .stroke(WalnutTheme.border, lineWidth: 1)
                            )

                        if let issue = errorText ?? validationError {
                            Label(issue, systemImage: "exclamationmark.circle")
                                .font(.footnote)
                                .foregroundStyle(WalnutTheme.caution)
                        }
                    }

                    if !availableSuggestions.isEmpty {
                        VStack(alignment: .leading, spacing: 8) {
                            ScrollView(.horizontal, showsIndicators: false) {
                                HStack(spacing: 8) {
                                    ForEach(availableSuggestions, id: \.self) { suggestion in
                                        Button {
                                            name = suggestion
                                            errorText = nil
                                            UIImpactFeedbackGenerator(style: .light).impactOccurred()
                                        } label: {
                                            Text(suggestion)
                                                .font(.system(.subheadline, design: .rounded).weight(.medium))
                                                .foregroundStyle(WalnutTheme.ink)
                                                .padding(.horizontal, 13)
                                                .padding(.vertical, 7)
                                                .background(WalnutTheme.surface, in: Capsule())
                                                .overlay(
                                                    Capsule().stroke(WalnutTheme.border, lineWidth: 1)
                                                )
                                        }
                                        .buttonStyle(.plain)
                                    }
                                }
                            }
                        }
                    }

                    Text("Each Nut has its own look, its own memory and its own chats.")
                        .font(.footnote)
                        .foregroundStyle(WalnutTheme.inkMuted)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 8)
            }
            .safeAreaInset(edge: .bottom) {
                Button {
                    submit()
                } label: {
                    HStack(spacing: 8) {
                        if isHatching {
                            ProgressView().tint(WalnutTheme.canvas)
                        }
                        Text(buttonTitle)
                    }
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(PrimaryButtonStyle())
                .disabled(!canHatch)
                .padding(.horizontal, 20)
                .padding(.vertical, 10)
                .background(WalnutTheme.canvas)
            }
            .background(WalnutTheme.canvas)
            .navigationTitle("Hatch a Nut")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        dismiss()
                    }
                }
            }
            .onAppear {
                nameFocused = true
            }
        }
    }

    private var look: String { kind.tagging(seed) }

    private var kindPicker: some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    ForEach(NutKind.allCases) { option in
                        Button {
                            kind = option
                            UIImpactFeedbackGenerator(style: .light).impactOccurred()
                        } label: {
                            VStack(spacing: 2) {
                                WalnutAvatarView(
                                    appearance: NutAppearance.from(seed: option.tagging(seed)),
                                    size: 52, animated: false
                                )
                                Text(option.name)
                                    .font(.caption2.weight(.medium))
                                    .foregroundStyle(option == kind ? WalnutTheme.ink : WalnutTheme.inkMuted)
                            }
                            .frame(minWidth: 68)
                            .padding(.vertical, 6)
                            .background(
                                option == kind ? WalnutTheme.surfaceElevated : .clear,
                                in: RoundedRectangle(cornerRadius: 14, style: .continuous)
                            )
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("kind-\(option)")
                        .accessibilityAddTraits(option == kind ? .isSelected : [])
                        .id(option)
                    }
                }
            }
            .onAppear { proxy.scrollTo(kind, anchor: .center) }
        }
    }

    private var buttonTitle: String {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? "Hatch a Nut" : "Hatch \(trimmed)"
    }

    private func submit() {
        guard canHatch else { return }
        isHatching = true
        errorText = nil
        Task {
            do {
                let created = try await store.hatch(named: name, appearance: look)
                UINotificationFeedbackGenerator().notificationOccurred(.success)
                onHatched(created)
                dismiss()
            } catch {
                errorText = error.localizedDescription
                UINotificationFeedbackGenerator().notificationOccurred(.error)
            }
            isHatching = false
        }
    }
}

struct SettingsSheet: View {
    @ObservedObject var store: NutStore
    var onSaved: (() -> Void)? = nil

    @Environment(\.dismiss) private var dismiss
    @FocusState private var keyFocused: Bool
    @State private var keyInput = ""
    @State private var errorText: String?

    private var canSave: Bool {
        !store.isCheckingKey && !keyInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private var defaultEffortBinding: Binding<String> {
        Binding(
            get: { store.defaultEffort },
            set: { newValue in
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                store.setDefaultEffort(newValue)
            }
        )
    }

    var body: some View {
        NavigationStack {
            Form {
                Group {
                    Section {
                        VStack(alignment: .leading, spacing: 8) {
                            HStack(spacing: 8) {
                                Image(systemName: store.isConnected ? "checkmark.shield.fill" : "key.fill")
                                    .foregroundStyle(store.isConnected ? WalnutTheme.sprout : WalnutTheme.inkMuted)
                                Text(store.hasAPIKey ? "OpenAI: \(store.connectionLabel)" : "Connect OpenAI")
                                    .font(.system(.headline, design: .rounded))
                                    .foregroundStyle(WalnutTheme.ink)
                            }

                            if let hint = store.apiKeyHint {
                                Text("Stored in Keychain: \(hint)")
                                    .font(.caption.monospaced())
                                    .foregroundStyle(WalnutTheme.inkMuted)
                            }

                            Text("Messages, voice, photos, and workspace context for the active Nut are sent to https://api.openai.com/v1 using your personal API key. Your key stays in this iPhone’s Keychain and never travels in .nut files.")
                                .font(.footnote)
                                .foregroundStyle(WalnutTheme.inkMuted)
                        }
                        .padding(.vertical, 4)
                    } header: {
                        Text("Provider")
                    }

                    Section("API Key") {
                        SecureField("sk-...", text: $keyInput)
                            .font(.body.monospaced())
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .submitLabel(.done)
                            .focused($keyFocused)
                            .onSubmit {
                                if canSave {
                                    saveKey()
                                }
                            }

                        Button {
                            if let clipboard = UIPasteboard.general.string {
                                keyInput = clipboard.trimmingCharacters(in: .whitespacesAndNewlines)
                                errorText = nil
                            }
                        } label: {
                            Label("Paste from clipboard", systemImage: "doc.on.clipboard")
                                .foregroundStyle(WalnutTheme.ink)
                        }

                        if let errorText {
                            Label(errorText, systemImage: "exclamationmark.triangle.fill")
                                .font(.footnote)
                                .foregroundStyle(WalnutTheme.caution)
                        }

                        Button {
                            saveKey()
                        } label: {
                            Text(store.isCheckingKey ? "Checking key…" : (store.hasAPIKey ? "Update key" : "Save key"))
                                .font(.system(.headline, design: .rounded))
                                .frame(maxWidth: .infinity)
                        }
                        .disabled(!canSave)

                        if store.hasAPIKey {
                            Button(role: .destructive) {
                                removeKey()
                            } label: {
                                Text("Disconnect")
                                    .frame(maxWidth: .infinity)
                            }
                        }
                    }

                    Section {
                        ForEach(store.effectiveModels, id: \.self) { model in
                            let profile = BrainAlias.modelProfile(for: model)
                            let isSelected = model == store.defaultModel
                            Button {
                                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                                store.setDefaultModel(model)
                            } label: {
                                HStack(spacing: 12) {
                                    Image(systemName: profile.icon)
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(isSelected ? WalnutTheme.ink : WalnutTheme.inkMuted)
                                        .frame(width: 24)

                                    VStack(alignment: .leading, spacing: 2) {
                                        HStack(spacing: 6) {
                                            Text(profile.name)
                                                .font(.system(.subheadline, design: .rounded).weight(.semibold))
                                                .foregroundStyle(WalnutTheme.ink)
                                            Text(model)
                                                .font(.caption2.monospaced())
                                                .foregroundStyle(WalnutTheme.inkMuted)
                                        }
                                        Text(profile.tagline)
                                            .font(.caption)
                                            .foregroundStyle(WalnutTheme.inkMuted)
                                    }

                                    Spacer()

                                    if isSelected {
                                        Image(systemName: "checkmark.circle.fill")
                                            .foregroundStyle(WalnutTheme.sprout)
                                            .font(.body)
                                    }
                                }
                                .padding(.vertical, 2)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                        }

                        VStack(alignment: .leading, spacing: 8) {
                            HStack {
                                Text("Default Thinking")
                                    .font(.subheadline.weight(.medium))
                                    .foregroundStyle(WalnutTheme.ink)
                                Spacer()
                                Text(BrainAlias.effortTagline(for: store.defaultEffort))
                                    .font(.caption)
                                    .foregroundStyle(WalnutTheme.inkMuted)
                            }
                            Picker("Default Thinking", selection: defaultEffortBinding) {
                                Text("Snap").tag("low")
                                Text("Ponder").tag("medium")
                                Text("Brood").tag("high")
                            }
                            .pickerStyle(.segmented)
                        }
                        .padding(.vertical, 4)

                        if store.hasAPIKey {
                            Button {
                                Task {
                                    await store.refreshAvailableModels()
                                }
                            } label: {
                                HStack(spacing: 8) {
                                    if store.isFetchingModels {
                                        ProgressView()
                                            .controlSize(.small)
                                    } else {
                                        Image(systemName: "arrow.clockwise")
                                    }
                                    Text("Refresh latest models")
                                }
                                .foregroundStyle(WalnutTheme.ink)
                            }
                            .disabled(store.isFetchingModels)
                        }
                    } header: {
                        Text("Default Brain for New Nuts")
                    } footer: {
                        Text("New Nuts hatch with this brain and thinking level. You can still give each Nut its own brain from its card.")
                    }
                }
                .listRowBackground(WalnutTheme.surface)
            }
            .scrollContentBackground(.hidden)
            .background(WalnutTheme.canvas)
            .navigationTitle("AI Connection")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") {
                        dismiss()
                    }
                    .fontWeight(.semibold)
                }
            }
            .onAppear {
                if !store.hasAPIKey || store.keyState == .rejected {
                    keyFocused = true
                } else if store.availableModels.isEmpty || store.keyState == .unchecked {
                    Task {
                        await store.refreshAvailableModels()
                    }
                }
            }
        }
    }

    private func saveKey() {
        errorText = nil
        Task {
            do {
                try await store.connect(keyInput)
                keyInput = ""
                UINotificationFeedbackGenerator().notificationOccurred(.success)
                onSaved?()
                if store.isConnected {
                    dismiss()
                } else {
                    errorText = "The key is saved, but Walnut could not check it. Look at your connection, then refresh the models."
                }
            } catch {
                errorText = error.localizedDescription
                UINotificationFeedbackGenerator().notificationOccurred(.error)
            }
        }
    }

    private func removeKey() {
        do {
            try store.removeAPIKey()
            keyInput = ""
            errorText = nil
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
        } catch {
            errorText = error.localizedDescription
        }
    }
}

struct CameraPicker: UIViewControllerRepresentable {
    let onPicked: (UIImage) -> Void

    @Environment(\.dismiss) private var dismiss

    func makeCoordinator() -> Coordinator {
        Coordinator(parent: self)
    }

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let picker = UIImagePickerController()
        picker.sourceType = .camera
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ uiViewController: UIImagePickerController, context: Context) {}

    final class Coordinator: NSObject, UINavigationControllerDelegate, UIImagePickerControllerDelegate {
        let parent: CameraPicker

        init(parent: CameraPicker) {
            self.parent = parent
        }

        func imagePickerController(
            _ picker: UIImagePickerController,
            didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]
        ) {
            if let image = info[.originalImage] as? UIImage {
                parent.onPicked(image)
            }
            parent.dismiss()
        }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
            parent.dismiss()
        }
    }
}

private struct StackedLabelStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        VStack(spacing: 5) {
            configuration.icon.font(.title3)
            configuration.title
        }
    }
}
