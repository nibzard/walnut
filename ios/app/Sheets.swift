import SwiftUI
import UIKit

struct MyNutsSheet: View {
    @ObservedObject var store: NutStore
    let onHatchTapped: () -> Void
    let onConnectionTapped: () -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var searchText = ""
    @State private var isRenamingCollection = false
    @State private var draftCollectionTitle = ""

    private var filteredNuts: [NutRecord] {
        let query = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        if query.isEmpty {
            return store.nuts
        }
        return store.nuts.filter { $0.name.localizedCaseInsensitiveContains(query) }
    }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    ForEach(filteredNuts) { nut in
                        Button {
                            store.select(nut)
                            UIImpactFeedbackGenerator(style: .light).impactOccurred()
                            dismiss()
                        } label: {
                            HStack(spacing: 14) {
                                WalnutAvatarView(appearance: nut.appearance, size: 46)
                                    .frame(width: 46, height: 46)

                                VStack(alignment: .leading, spacing: 3) {
                                    HStack(spacing: 6) {
                                        Text(nut.name)
                                            .font(.system(.headline, design: .rounded))
                                            .foregroundStyle(WalnutTheme.ink)

                                        if store.hasDraft(for: nut.id) {
                                            Text("Draft")
                                                .font(.caption2.weight(.semibold))
                                                .foregroundStyle(WalnutTheme.accent)
                                                .padding(.horizontal, 7)
                                                .padding(.vertical, 2)
                                                .background(WalnutTheme.accentSoft, in: Capsule())
                                        }
                                    }

                                    Text(summaryLine(for: nut))
                                        .font(.caption)
                                        .foregroundStyle(WalnutTheme.inkMuted)
                                }

                                Spacer()

                                if nut.id == store.activeNut?.id {
                                    Image(systemName: "checkmark.circle.fill")
                                        .foregroundStyle(WalnutTheme.sprout)
                                        .font(.title3)
                                        .accessibilityLabel("Current Nut")
                                }
                            }
                            .padding(.vertical, 4)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityHint("Switch to \(nut.name)")
                    }
                } header: {
                    Text("\(store.nuts.count) \(store.nuts.count == 1 ? "Nut" : "Nuts") on this iPhone")
                }

                Section {
                    Button {
                        dismiss()
                        onHatchTapped()
                    } label: {
                        Label("Hatch a Nut", systemImage: "plus.circle.fill")
                            .font(.system(.body, design: .rounded).weight(.semibold))
                            .foregroundStyle(WalnutTheme.accent)
                    }
                } footer: {
                    Text("Each Nut is stored as its own .nut SQLite file with its own memories, collections, and skills.")
                }

                Section {
                    Button {
                        dismiss()
                        onConnectionTapped()
                    } label: {
                        HStack {
                            Label("AI Connection", systemImage: "key.fill")
                                .font(.subheadline)
                                .foregroundStyle(WalnutTheme.inkMuted)
                            Spacer()
                            Text(store.connectionLabel)
                                .font(.caption.weight(.medium))
                                .foregroundStyle(store.isConnected ? WalnutTheme.sprout : WalnutTheme.caution)
                        }
                    }
                } footer: {
                    Text("Your key stays on this iPhone only and never travels inside .nut files.")
                }
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(WalnutTheme.canvas)
            .navigationTitle(store.collectionTitle)
            .navigationBarTitleDisplayMode(.inline)
            .modifier(OptionalSearchModifier(enabled: store.nuts.count > 1, text: $searchText))
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button {
                        draftCollectionTitle = store.collectionTitle
                        isRenamingCollection = true
                    } label: {
                        Image(systemName: "pencil")
                    }
                    .accessibilityLabel("Rename collection")
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Done") {
                        dismiss()
                    }
                    .fontWeight(.semibold)
                }
            }
            .alert("Rename collection", isPresented: $isRenamingCollection) {
                TextField("Collection name", text: $draftCollectionTitle)
                Button("Save") {
                    store.collectionTitle = draftCollectionTitle
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Choose a display title for your collection. File names and errors stay unchanged.")
            }
        }
    }

    private func summaryLine(for nut: NutRecord) -> String {
        var parts: [String] = []
        let skills = nut.overview.skillNames.count
        let collections = nut.overview.collections.count
        let memories = nut.overview.memories.count
        if collections > 0 {
            parts.append("\(collections) \(collections == 1 ? "collection" : "collections")")
        }
        if skills > 0 {
            parts.append("\(skills) \(skills == 1 ? "skill" : "skills")")
        }
        if memories > 0 {
            parts.append("\(memories) \(memories == 1 ? "memory" : "memories")")
        }
        if parts.isEmpty {
            return nut.overview.brainLabel
        }
        return parts.joined(separator: " · ")
    }
}

private struct OptionalSearchModifier: ViewModifier {
    let enabled: Bool
    @Binding var text: String

    @ViewBuilder
    func body(content: Content) -> some View {
        if enabled {
            content.searchable(text: $text, prompt: "Find a Nut")
        } else {
            content
        }
    }
}

struct HatchNutSheet: View {
    @ObservedObject var store: NutStore
    let onHatched: (NutRecord) -> Void

    @Environment(\.dismiss) private var dismiss
    @FocusState private var nameFocused: Bool
    @State private var name = ""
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
                VStack(spacing: 22) {
                    VStack(spacing: 10) {
                        WalnutCreatureView(
                            appearance: NutAppearance.preview(name: name),
                            mood: name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? .resting : .happy,
                            size: 148
                        )
                        .accessibilityLabel(
                            name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                                ? "A resting walnut ready to hatch"
                                : "Preview of \(name)"
                        )

                        Text("Each Nut starts with its own portable .nut file, unique appearance, and private workspace.")
                            .font(.subheadline)
                            .foregroundStyle(WalnutTheme.inkMuted)
                            .multilineTextAlignment(.center)
                            .padding(.horizontal, 16)
                    }
                    .padding(.top, 8)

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
                            Text("Suggestions")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(WalnutTheme.inkMuted)
                                .textCase(.uppercase)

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
                }
                .padding(20)
            }
            .safeAreaInset(edge: .bottom) {
                Button {
                    submit()
                } label: {
                    HStack(spacing: 8) {
                        if isHatching {
                            ProgressView()
                                .tint(WalnutTheme.userBubbleText)
                        }
                        Text(buttonTitle)
                            .font(.system(.headline, design: .rounded))
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 14)
                    .foregroundStyle(WalnutTheme.userBubbleText)
                    .background(
                        canHatch ? WalnutTheme.accent : WalnutTheme.inkMuted.opacity(0.35),
                        in: RoundedRectangle(cornerRadius: 16, style: .continuous)
                    )
                }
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
                let created = try await store.hatch(named: name)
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

struct AboutNutSheet: View {
    @ObservedObject var store: NutStore
    let nut: NutRecord
    let onRequestExport: () -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var copiedID = false
    @State private var copiedCommand = false
    @State private var showCompostStepOne = false
    @State private var showCompostStepTwo = false
    @State private var compostConfirmName = ""
    @State private var compostError: String?

    private var currentNut: NutRecord {
        store.nuts.first(where: { $0.id == nut.id }) ?? nut
    }

    private var modelOptions: [String] {
        var list = store.effectiveModels
        if !list.contains(currentNut.overview.model) {
            list.append(currentNut.overview.model)
        }
        return list
    }

    private var effortBinding: Binding<String> {
        Binding(
            get: { currentNut.overview.effort },
            set: { newValue in
                guard newValue != currentNut.overview.effort else { return }
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                Task {
                    await store.updateSettings(for: currentNut, model: nil, effort: newValue)
                }
            }
        )
    }

    private var formattedBytes: String {
        ByteCountFormatter.string(fromByteCount: currentNut.overview.bytes, countStyle: .file)
    }

    private var desktopCommand: String {
        let safe = currentNut.fileName.contains(" ") ? "\"\(currentNut.fileName)\"" : currentNut.fileName
        return "walnut --db \(safe)"
    }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    VStack(spacing: 10) {
                        WalnutCreatureView(
                            appearance: currentNut.appearance,
                            mood: .ready,
                            size: 124
                        )
                        Text(currentNut.name)
                            .font(.system(.title2, design: .rounded).weight(.bold))
                            .foregroundStyle(WalnutTheme.ink)
                        Text(currentNut.fileName)
                            .font(.caption.monospaced())
                            .foregroundStyle(WalnutTheme.inkMuted)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 6)
                }
                .listRowBackground(Color.clear)

                Section {
                    ForEach(modelOptions, id: \.self) { model in
                        let profile = BrainAlias.modelProfile(for: model)
                        let isSelected = model == currentNut.overview.model
                        Button {
                            guard !isSelected else { return }
                            UIImpactFeedbackGenerator(style: .light).impactOccurred()
                            Task {
                                await store.updateSettings(for: currentNut, model: model, effort: nil)
                            }
                        } label: {
                            HStack(spacing: 12) {
                                Image(systemName: profile.icon)
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(isSelected ? WalnutTheme.accent : WalnutTheme.inkMuted)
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
                            Text("Thinking")
                                .font(.subheadline.weight(.medium))
                                .foregroundStyle(WalnutTheme.ink)
                            Spacer()
                            Text(BrainAlias.effortTagline(for: currentNut.overview.effort))
                                .font(.caption)
                                .foregroundStyle(WalnutTheme.inkMuted)
                        }
                        Picker("Thinking", selection: effortBinding) {
                            Text("Snap").tag("low")
                            Text("Ponder").tag("medium")
                            Text("Brood").tag("high")
                        }
                        .pickerStyle(.segmented)
                    }
                    .padding(.vertical, 4)
                } header: {
                    HStack {
                        Text("Brain")
                        Spacer()
                        if store.hasAPIKey {
                            Button {
                                Task { await store.refreshAvailableModels() }
                            } label: {
                                if store.isFetchingModels {
                                    ProgressView()
                                        .controlSize(.mini)
                                } else {
                                    Image(systemName: "arrow.clockwise")
                                        .font(.caption2.weight(.semibold))
                                        .foregroundStyle(WalnutTheme.inkMuted)
                                }
                            }
                            .buttonStyle(.plain)
                            .disabled(store.isFetchingModels)
                            .accessibilityLabel("Refresh models")
                        }
                    }
                } footer: {
                    Text("The brain is ephemeral and swappable anytime—\(currentNut.name)’s memories, collections, and skills stay safely inside \(currentNut.fileName).")
                }

                if !currentNut.overview.sessions.isEmpty {
                    Section("Chats") {
                        Button {
                            Task {
                                await store.startNewChat(for: currentNut)
                                dismiss()
                            }
                        } label: {
                            Label("New chat", systemImage: "square.and.pencil")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(WalnutTheme.accent)
                        }

                        ForEach(currentNut.overview.sessions) { session in
                            Button {
                                Task {
                                    await store.openSession(session.id, for: currentNut)
                                    dismiss()
                                }
                            } label: {
                                HStack {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(session.title)
                                            .font(.subheadline.weight(.medium))
                                            .foregroundStyle(WalnutTheme.ink)
                                            .lineLimit(1)
                                        Text("\(session.messages) \(session.messages == 1 ? "message" : "messages")")
                                            .font(.caption2)
                                            .foregroundStyle(WalnutTheme.inkMuted)
                                    }
                                    Spacer()
                                    if session.id == currentNut.overview.activeSession {
                                        Image(systemName: "checkmark")
                                            .font(.caption.weight(.bold))
                                            .foregroundStyle(WalnutTheme.sprout)
                                    }
                                }
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                if !currentNut.overview.collections.isEmpty {
                    Section("Collections") {
                        ForEach(currentNut.overview.collections) { item in
                            HStack(spacing: 10) {
                                Image(systemName: "tray.full")
                                    .foregroundStyle(WalnutTheme.accent)
                                Text(item.displayName.capitalized)
                                    .font(.subheadline.weight(.medium))
                                    .foregroundStyle(WalnutTheme.ink)
                                Spacer()
                                Text("\(item.rows) \(item.rows == 1 ? "item" : "items")")
                                    .font(.caption.weight(.medium))
                                    .foregroundStyle(WalnutTheme.inkMuted)
                            }
                        }
                    }
                }

                if !currentNut.overview.skillNames.isEmpty {
                    Section("Learned Skills") {
                        ForEach(currentNut.overview.skillNames, id: \.self) { skill in
                            HStack(spacing: 10) {
                                Image(systemName: "wand.and.stars")
                                    .foregroundStyle(WalnutTheme.sprout)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(
                                        skill
                                            .replacingOccurrences(of: "_", with: " ")
                                            .replacingOccurrences(of: "-", with: " ")
                                            .capitalized
                                    )
                                    .font(.subheadline.weight(.medium))
                                    .foregroundStyle(WalnutTheme.ink)
                                    Text(skill)
                                        .font(.caption2.monospaced())
                                        .foregroundStyle(WalnutTheme.inkMuted)
                                }
                            }
                        }
                    }
                }

                if !currentNut.overview.memories.isEmpty {
                    Section("Memories") {
                        ForEach(currentNut.overview.memories, id: \.self) { fact in
                            Text(fact)
                                .font(.subheadline)
                                .foregroundStyle(WalnutTheme.ink)
                                .textSelection(.enabled)
                        }
                    }
                }

                Section("Workspace") {
                    LabeledContent("Chats", value: "\(currentNut.overview.conversations)")
                    LabeledContent("Memories", value: "\(currentNut.overview.memories.count)")
                    LabeledContent("Learned skills", value: "\(currentNut.overview.customSkills)")
                    LabeledContent("Collections", value: "\(currentNut.overview.collections.count)")
                    LabeledContent("Saved files", value: "\(currentNut.overview.files)")
                    LabeledContent(
                        "Export status",
                        value: currentNut.overview.exportReady ? "Ready" : "Pending work"
                    )
                }

                Section("Identity") {
                    LabeledContent(
                        "Hatched",
                        value: currentNut.overview.bornDate.formatted(date: .abbreviated, time: .shortened)
                    )
                    LabeledContent("Format", value: "Nut v\(currentNut.overview.format)")
                    LabeledContent("Schema", value: "v\(currentNut.overview.schema)")
                    LabeledContent("File size", value: formattedBytes)

                    Button {
                        UIPasteboard.general.string = currentNut.id
                        copiedID = true
                        UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    } label: {
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Nut ID")
                                    .foregroundStyle(WalnutTheme.ink)
                                Text(currentNut.id)
                                    .font(.caption2.monospaced())
                                    .foregroundStyle(WalnutTheme.inkMuted)
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                            }
                            Spacer()
                            Image(systemName: copiedID ? "checkmark" : "doc.on.doc")
                                .foregroundStyle(copiedID ? WalnutTheme.sprout : WalnutTheme.accent)
                        }
                    }
                    .accessibilityLabel("Copy Nut ID")
                }

                Section {
                    Button {
                        dismiss()
                        onRequestExport()
                    } label: {
                        Label("Save a copy", systemImage: "square.and.arrow.up")
                            .font(.system(.body, design: .rounded).weight(.semibold))
                            .foregroundStyle(WalnutTheme.accent)
                    }
                    .disabled(!currentNut.overview.exportReady)

                    Button {
                        UIPasteboard.general.string = desktopCommand
                        copiedCommand = true
                        UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    } label: {
                        HStack {
                            VStack(alignment: .leading, spacing: 3) {
                                Text("Continue on Mac or Linux")
                                    .font(.subheadline.weight(.medium))
                                    .foregroundStyle(WalnutTheme.ink)
                                Text(desktopCommand)
                                    .font(.caption.monospaced())
                                    .foregroundStyle(WalnutTheme.inkMuted)
                            }
                            Spacer()
                            Image(systemName: copiedCommand ? "checkmark" : "doc.on.doc")
                                .foregroundStyle(copiedCommand ? WalnutTheme.sprout : WalnutTheme.accent)
                        }
                    }
                    .accessibilityLabel("Copy terminal command \(desktopCommand)")
                } header: {
                    Text("Transfer")
                } footer: {
                    Text("Save a copy creates a verified standalone .nut file stripped of local credentials. Anyone who receives the file can read its chats and attachments.")
                }
                Section {
                    Button(role: .destructive) {
                        compostError = nil
                        showCompostStepOne = true
                    } label: {
                        Label("Compost \(currentNut.name)", systemImage: "leaf.arrow.triangle.circlepath")
                    }
                    .disabled(store.sendingNutID == currentNut.id)

                    if let compostError {
                        Text(compostError)
                            .font(.footnote)
                            .foregroundStyle(WalnutTheme.caution)
                    }
                } header: {
                    Text("Danger Zone")
                } footer: {
                    Text("Composting permanently deletes \(currentNut.fileName) from this iPhone. Use Save a copy first if you want a backup.")
                }
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(WalnutTheme.canvas)
            .navigationTitle("About \(currentNut.name)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Done") {
                        dismiss()
                    }
                    .fontWeight(.semibold)
                }
            }
            .confirmationDialog(
                "Compost \(currentNut.name)?",
                isPresented: $showCompostStepOne,
                titleVisibility: .visible
            ) {
                Button("Continue to final check…", role: .destructive) {
                    compostConfirmName = ""
                    showCompostStepTwo = true
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("This permanently erases \(currentNut.fileName)—all chats, photos, memories, collections, and learned skills on this iPhone. This cannot be undone.")
            }
            .alert(
                "Type \"\(currentNut.name)\" to compost forever",
                isPresented: $showCompostStepTwo
            ) {
                TextField(currentNut.name, text: $compostConfirmName)
                    .textInputAutocapitalization(.words)
                    .autocorrectionDisabled()
                Button("Compost forever", role: .destructive) {
                    let typed = compostConfirmName.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard typed.caseInsensitiveCompare(currentNut.name) == .orderedSame else {
                        compostError = "Name did not match \(currentNut.name). Nothing was deleted."
                        UINotificationFeedbackGenerator().notificationOccurred(.warning)
                        return
                    }
                    do {
                        try store.compost(currentNut)
                        UINotificationFeedbackGenerator().notificationOccurred(.success)
                        dismiss()
                    } catch {
                        compostError = error.localizedDescription
                        UINotificationFeedbackGenerator().notificationOccurred(.error)
                    }
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Final check: enter \(currentNut.name) to permanently delete \(currentNut.fileName) from this iPhone.")
            }
            .onAppear {
                if store.hasAPIKey {
                    Task {
                        await store.refreshAvailableModels()
                    }
                }
            }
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
                Section {
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(spacing: 8) {
                            Image(systemName: store.isConnected ? "checkmark.shield.fill" : "key.fill")
                                .foregroundStyle(store.isConnected ? WalnutTheme.sprout : WalnutTheme.accent)
                            Text(store.hasAPIKey ? "OpenAI: \(store.connectionLabel)" : "Connect OpenAI")
                                .font(.system(.headline, design: .rounded))
                                .foregroundStyle(WalnutTheme.ink)
                        }

                        if let hint = store.apiKeyHint {
                            Text("Stored in Keychain: \(hint)")
                                .font(.caption.monospaced())
                                .foregroundStyle(WalnutTheme.inkMuted)
                        }

                        Text("Messages, photos, and workspace context for the active Nut are sent to https://api.openai.com/v1 using your personal API key. Your key stays in this iPhone’s Keychain and never travels in .nut files.")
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
                            .foregroundStyle(WalnutTheme.accent)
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
                                    .foregroundStyle(isSelected ? WalnutTheme.accent : WalnutTheme.inkMuted)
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
                            .foregroundStyle(WalnutTheme.accent)
                        }
                        .disabled(store.isFetchingModels)
                    }
                } header: {
                    Text("Default Brain for New Nuts")
                } footer: {
                    Text("New Nuts hatch with this brain and thinking level. You can still give each Nut its own brain from its card.")
                }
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
