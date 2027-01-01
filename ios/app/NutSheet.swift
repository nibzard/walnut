import SwiftUI
import UIKit

struct NutSheet: View {
    @ObservedObject var store: NutStore
    let onHatch: () -> Void
    let onConnect: () -> Void
    let onExport: () -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var isRenaming = false
    @State private var draftTitle = ""

    var body: some View {
        NavigationStack {
            List {
                Section {
                    faces
                }
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets())

                if let nut = store.activeNut {
                    knowledge(of: nut)
                    abilities(of: nut)
                    settings(for: nut)
                }
            }
            .contentMargins(.top, 4, for: .scrollContent)
            .scrollContentBackground(.hidden)
            .background(WalnutTheme.canvas)
            .navigationTitle(store.collectionTitle)
            .navigationBarTitleDisplayMode(.inline)
            .toolbarTitleMenu {
                Button("Rename", systemImage: "pencil") {
                    draftTitle = store.collectionTitle
                    isRenaming = true
                }
            }
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Done", systemImage: "xmark") { dismiss() }
                }
            }
            .alert("Rename \(store.collectionTitle)", isPresented: $isRenaming) {
                TextField("Name", text: $draftTitle)
                Button("Save") { store.collectionTitle = draftTitle }
                Button("Cancel", role: .cancel) {}
            }
        }
    }

    private var faces: some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal) {
                HStack(alignment: .top, spacing: 8) {
                    ForEach(store.nuts) { nut in
                        let selected = nut.id == store.activeNut?.id
                        face(title: nut.name, caption: caption(for: nut), selected: selected) {
                            WalnutAvatarView(appearance: nut.appearance, size: 64, animated: selected)
                        } action: {
                            store.select(nut)
                            dismiss()
                        }
                        .id(nut.id)
                        .accessibilityLabel(nut.name)
                        .accessibilityValue(caption(for: nut) ?? "")
                        .accessibilityAddTraits(selected ? .isSelected : [])
                    }
                    face(title: "Hatch", caption: nil, selected: false) {
                        Image(systemName: "plus")
                            .font(.title2)
                            .foregroundStyle(WalnutTheme.inkMuted)
                            .frame(width: 58, height: 58)
                            .overlay {
                                Circle().strokeBorder(
                                    WalnutTheme.inkMuted,
                                    style: StrokeStyle(lineWidth: 1.5, dash: [5, 4])
                                )
                            }
                            .frame(width: 64, height: 64)
                    } action: {
                        dismiss()
                        onHatch()
                    }
                    .accessibilityLabel("Hatch a Nut")
                    .accessibilityIdentifier("sheet-hatch")
                }
                .padding(.horizontal, 4)
            }
            .scrollIndicators(.hidden)
            .defaultScrollAnchor(.center, for: .alignment)
            .onAppear {
                if let id = store.activeNut?.id { proxy.scrollTo(id, anchor: .center) }
            }
        }
    }

    private func caption(for nut: NutRecord) -> String? {
        if store.sendingNutID == nut.id { return "Working" }
        return store.hasDraft(for: nut.id) ? "Draft" : nil
    }

    private func face(
        title: String,
        caption: String?,
        selected: Bool,
        @ViewBuilder picture: () -> some View,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            VStack(spacing: 4) {
                picture()
                Text(title)
                    .font(.system(.subheadline, design: .rounded).weight(.bold))
                    .foregroundStyle(WalnutTheme.ink)
                    .lineLimit(1)
                if let caption {
                    Text(caption)
                        .font(.caption)
                        .foregroundStyle(WalnutTheme.inkMuted)
                }
            }
            .frame(minWidth: 76, maxWidth: 130)
            .padding(.vertical, 10)
            .padding(.horizontal, 6)
            .background(selected ? WalnutTheme.surface : .clear, in: RoundedRectangle(cornerRadius: 22, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    @ViewBuilder
    private func knowledge(of nut: NutRecord) -> some View {
        let facts = nut.overview.memories
        Section("What \(nut.name) knows") {
            if facts.isEmpty && nut.overview.collections.isEmpty {
                Text("Nothing yet. Tell \(nut.name) something worth keeping.")
                    .foregroundStyle(WalnutTheme.inkMuted)
            }
            ForEach(facts.prefix(3), id: \.self) { fact in
                Text(fact)
            }
            if facts.count > 3 {
                NavigationLink {
                    List(facts, id: \.self) { fact in
                        Text(fact)
                            .textSelection(.enabled)
                            .listRowBackground(WalnutTheme.surface)
                    }
                    .scrollContentBackground(.hidden)
                    .background(WalnutTheme.canvas)
                    .navigationTitle("What \(nut.name) knows")
                } label: {
                    LabeledContent("See everything", value: "\(facts.count)")
                }
            }
            ForEach(nut.overview.collections) { item in
                LabeledContent(item.displayName.sentenceCased, value: "\(item.rows) \(item.rows == 1 ? "item" : "items")")
            }
        }
        .listRowBackground(WalnutTheme.surface)
        .foregroundStyle(WalnutTheme.ink)
    }

    @ViewBuilder
    private func abilities(of nut: NutRecord) -> some View {
        if !nut.overview.skillNames.isEmpty {
            Section("What \(nut.name) can do") {
                ForEach(nut.overview.skillNames, id: \.self) { skill in
                    Text(
                        skill.replacingOccurrences(of: "_", with: " ")
                            .replacingOccurrences(of: "-", with: " ")
                            .sentenceCased
                    )
                }
            }
            .listRowBackground(WalnutTheme.surface)
            .foregroundStyle(WalnutTheme.ink)
        }
    }

    private func settings(for nut: NutRecord) -> some View {
        Section(nut.name) {
            NavigationLink {
                BrainView(store: store, nut: nut)
            } label: {
                LabeledContent("Brain", value: BrainAlias.modelProfile(for: nut.overview.model).name)
            }
            NavigationLink("Take \(nut.name) to your computer") {
                TransferView(nut: nut, onExport: export)
            }
            Button("Save a copy", action: export)
                .disabled(!nut.overview.exportReady)
            NavigationLink("Details") {
                NutDetailsView(store: store, nut: nut, onDeleted: { dismiss() })
            }
            Button {
                dismiss()
                onConnect()
            } label: {
                LabeledContent("AI connection") {
                    Label(
                        store.connectionLabel,
                        systemImage: store.isConnected ? "checkmark.circle" : "exclamationmark.circle"
                    )
                    .labelStyle(.titleAndIcon)
                }
            }
        }
        .listRowBackground(WalnutTheme.surface)
        .foregroundStyle(WalnutTheme.ink)
    }

    private func export() {
        dismiss()
        onExport()
    }
}

private extension String {
    var sentenceCased: String { prefix(1).uppercased() + dropFirst() }
}

private struct BrainView: View {
    @ObservedObject var store: NutStore
    let nut: NutRecord

    private var current: NutRecord { store.nuts.first { $0.id == nut.id } ?? nut }

    private var models: [String] {
        let list = store.effectiveModels
        return list.contains(current.overview.model) ? list : list + [current.overview.model]
    }

    private var effort: Binding<String> {
        Binding(
            get: { current.overview.effort },
            set: { value in
                guard value != current.overview.effort else { return }
                Task { await store.updateSettings(for: current, model: nil, effort: value) }
            }
        )
    }

    var body: some View {
        List {
            Group {
                Section {
                    ForEach(models, id: \.self) { model in
                        let profile = BrainAlias.modelProfile(for: model)
                        let selected = model == current.overview.model
                        Button {
                            guard !selected else { return }
                            Task { await store.updateSettings(for: current, model: model, effort: nil) }
                        } label: {
                            HStack(spacing: 12) {
                                Image(systemName: profile.icon)
                                    .foregroundStyle(WalnutTheme.inkMuted)
                                    .frame(width: 26)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(profile.name)
                                        .foregroundStyle(WalnutTheme.ink)
                                    Text(profile.tagline)
                                        .font(.footnote)
                                        .foregroundStyle(WalnutTheme.inkMuted)
                                    Text(model)
                                        .font(.caption.monospaced())
                                        .foregroundStyle(WalnutTheme.inkMuted)
                                }
                                Spacer()
                                if selected {
                                    Image(systemName: "checkmark")
                                        .fontWeight(.semibold)
                                        .foregroundStyle(WalnutTheme.ink)
                                }
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(selected ? .isSelected : [])
                    }
                } footer: {
                    Text("You can change the brain at any time. \(current.name) keeps its memory, lists and skills.")
                }

                Section {
                    Picker("Thinking", selection: effort) {
                        Text("Snap").tag("low")
                        Text("Ponder").tag("medium")
                        Text("Brood").tag("high")
                    }
                    .pickerStyle(.segmented)
                } header: {
                    Text("Thinking")
                } footer: {
                    Text(BrainAlias.effortTagline(for: current.overview.effort))
                }
            }
            .listRowBackground(WalnutTheme.surface)
        }
        .scrollContentBackground(.hidden)
        .background(WalnutTheme.canvas)
        .navigationTitle("Brain")
        .refreshable { await store.refreshAvailableModels() }
        .task {
            if store.hasAPIKey { await store.refreshAvailableModels() }
        }
    }
}

private struct TransferView: View {
    let nut: NutRecord
    let onExport: () -> Void
    @State private var copied = false

    private var command: String {
        nut.fileName.contains(" ") ? "walnut --db \"\(nut.fileName)\"" : "walnut --db \(nut.fileName)"
    }

    var body: some View {
        List {
            Group {
                Section {
                    Button("Save a copy", systemImage: "square.and.arrow.up", action: onExport)
                        .disabled(!nut.overview.exportReady)
                } header: {
                    Text("1. Save \(nut.name) to a folder that your computer can open")
                } footer: {
                    Text("The copy does not contain your key. Anyone who gets the file can read its chats and photos.")
                }
                Section {
                    Button {
                        UIPasteboard.general.string = command
                        copied = true
                    } label: {
                        HStack {
                            Text(command).font(.callout.monospaced())
                            Spacer()
                            Image(systemName: copied ? "checkmark" : "doc.on.doc")
                                .foregroundStyle(WalnutTheme.inkMuted)
                        }
                    }
                    .accessibilityLabel(copied ? "Command copied" : "Copy the command \(command)")
                } header: {
                    Text("2. Open it in a terminal on Mac or Linux")
                }
            }
            .listRowBackground(WalnutTheme.surface)
        }
        .foregroundStyle(WalnutTheme.ink)
        .scrollContentBackground(.hidden)
        .background(WalnutTheme.canvas)
        .navigationTitle("Take \(nut.name) along")
    }
}

private struct NutDetailsView: View {
    @ObservedObject var store: NutStore
    let nut: NutRecord
    let onDeleted: () -> Void

    @State private var copied = false
    @State private var confirmFirst = false
    @State private var confirmFinal = false
    @State private var typedName = ""
    @State private var problem: String?

    var body: some View {
        List {
            Group {
                Section("Inside \(nut.fileName)") {
                    LabeledContent("Chats", value: "\(nut.overview.conversations)")
                    LabeledContent("Memories", value: "\(nut.overview.memories.count)")
                    LabeledContent("Lists and tables", value: "\(nut.overview.collections.count)")
                    LabeledContent("Skills", value: "\(nut.overview.customSkills)")
                    LabeledContent("Files", value: "\(nut.overview.files)")
                    LabeledContent("Size", value: ByteCountFormatter.string(fromByteCount: nut.overview.bytes, countStyle: .file))
                }
                Section("Identity") {
                    LabeledContent("Hatched", value: nut.overview.bornDate.formatted(date: .abbreviated, time: .shortened))
                    LabeledContent("Color", value: store.tint(for: nut).name)
                    LabeledContent("Format", value: "Nut v\(nut.overview.format), schema v\(nut.overview.schema)")
                    Button {
                        UIPasteboard.general.string = nut.id
                        copied = true
                    } label: {
                        LabeledContent("Nut ID") {
                            HStack {
                                Text(nut.id).lineLimit(1).truncationMode(.middle)
                                Image(systemName: copied ? "checkmark" : "doc.on.doc")
                            }
                        }
                    }
                    .accessibilityLabel(copied ? "Nut ID copied" : "Copy Nut ID")
                }
                Section {
                    Button("Compost \(nut.name)", systemImage: "trash", role: .destructive) {
                        problem = nil
                        confirmFirst = true
                    }
                    .foregroundStyle(.red)
                    .disabled(store.sendingNutID == nut.id)
                    if let problem {
                        Label(problem, systemImage: "exclamationmark.triangle")
                            .foregroundStyle(WalnutTheme.caution)
                    }
                } footer: {
                    Text("This deletes \(nut.fileName) from this iPhone. You cannot undo it. Save a copy first if you want to keep it.")
                }
            }
            .listRowBackground(WalnutTheme.surface)
        }
        .foregroundStyle(WalnutTheme.ink)
        .scrollContentBackground(.hidden)
        .background(WalnutTheme.canvas)
        .navigationTitle("Details")
        .confirmationDialog("Delete \(nut.name)?", isPresented: $confirmFirst, titleVisibility: .visible) {
            Button("Continue to final check…", role: .destructive) {
                typedName = ""
                confirmFinal = true
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("This deletes all chats, photos, memories and skills of \(nut.name) on this iPhone. You cannot undo it.")
        }
        .alert("Type \"\(nut.name)\" to delete it", isPresented: $confirmFinal) {
            TextField(nut.name, text: $typedName)
                .textInputAutocapitalization(.words)
                .autocorrectionDisabled()
            Button("Delete forever", role: .destructive, action: delete)
            Button("Cancel", role: .cancel) {}
        }
    }

    private func delete() {
        let typed = typedName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard typed.caseInsensitiveCompare(nut.name) == .orderedSame else {
            problem = "The name did not match \(nut.name). Nothing was deleted."
            return
        }
        do {
            try store.compost(nut)
            onDeleted()
        } catch {
            problem = error.localizedDescription
        }
    }
}

struct ChatsSheet: View {
    @ObservedObject var store: NutStore
    let nut: NutRecord

    @Environment(\.dismiss) private var dismiss
    @State private var search = ""

    private var sessions: [NutSession] {
        let query = search.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else { return nut.overview.sessions }
        return nut.overview.sessions.filter { $0.title.localizedCaseInsensitiveContains(query) }
    }

    var body: some View {
        NavigationStack {
            List(sessions) { session in
                let selected = session.id == nut.overview.activeSession
                Button {
                    Task {
                        await store.openSession(session.id, for: nut)
                        dismiss()
                    }
                } label: {
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(session.title)
                                .foregroundStyle(WalnutTheme.ink)
                                .lineLimit(2)
                            if let date = session.updatedDate {
                                Text(date.formatted(.relative(presentation: .named)))
                                    .font(.footnote)
                                    .foregroundStyle(WalnutTheme.inkMuted)
                            }
                        }
                        Spacer()
                        if selected {
                            Image(systemName: "checkmark")
                                .fontWeight(.semibold)
                                .foregroundStyle(WalnutTheme.ink)
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(selected ? .isSelected : [])
                .listRowBackground(WalnutTheme.surface)
            }
            .overlay {
                if nut.overview.sessions.isEmpty {
                    ContentUnavailableView(
                        "No chats yet",
                        systemImage: "bubble.left.and.bubble.right",
                        description: Text("Your chats with \(nut.name) appear here.")
                    )
                } else if sessions.isEmpty {
                    ContentUnavailableView.search(text: search)
                }
            }
            .scrollContentBackground(.hidden)
            .background(WalnutTheme.canvas)
            .navigationTitle("Chats with \(nut.name)")
            .navigationBarTitleDisplayMode(.inline)
            .modifier(SearchWhenLong(enabled: nut.overview.sessions.count > 7, text: $search))
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Done", systemImage: "xmark") { dismiss() }
                }
            }
        }
    }
}

private struct SearchWhenLong: ViewModifier {
    let enabled: Bool
    @Binding var text: String

    @ViewBuilder
    func body(content: Content) -> some View {
        if enabled {
            content.searchable(text: $text, prompt: "Find a chat")
        } else {
            content
        }
    }
}
