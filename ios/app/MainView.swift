import AVFoundation
import PhotosUI
import SwiftUI
import UIKit
import UniformTypeIdentifiers

private struct ComposerGlow: View {
    let usingSkill: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var lowPower = ProcessInfo.processInfo.isLowPowerModeEnabled
    @State private var start = Date()

    var body: some View {
        let still = lowPower || reduceMotion
        let rim = RoundedRectangle(cornerRadius: MainView.composerRadius, style: .continuous)
        let tint = usingSkill ? WalnutTheme.sprout : WalnutTheme.glow
        TimelineView(.animation(minimumInterval: 1.0 / 30, paused: still)) { timeline in
            Canvas { context, size in
                let bounds = CGRect(origin: .zero, size: size)
                let path = rim.path(in: bounds)
                let elapsed = max(0, timeline.date.timeIntervalSince(start))
                let phase = (elapsed / 5 + 0.25).truncatingRemainder(dividingBy: 1)
                let point = path.trimmedPath(from: 0, to: phase).currentPoint ?? path.currentPoint ?? .zero
                let light = still ? GraphicsContext.Shading.color(tint.opacity(0.7)) : .radialGradient(
                    Gradient(colors: [Color(red: 1, green: 0.86, blue: 0.55), tint, tint.opacity(0)]),
                    center: point, startRadius: 0, endRadius: min(48, size.height)
                )
                context.clip(to: path)
                context.drawLayer { halo in
                    halo.addFilter(.blur(radius: 5))
                    halo.opacity = 0.4
                    halo.stroke(path, with: light, lineWidth: 12)
                }
                context.stroke(path, with: light, lineWidth: 3)
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: .NSProcessInfoPowerStateDidChange)) { _ in
            lowPower = ProcessInfo.processInfo.isLowPowerModeEnabled
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

private enum ActiveSheet: String, Identifiable {
    case nut
    case chats
    case hatch
    case demos
    case firstStart
    case settings
    case camera

    var id: String { rawValue }
}

struct MainView: View {
    static let composerRadius: CGFloat = 25
    private static let collectionPageID = "collection"
    private static let hatchPageID = "hatch"

    @ObservedObject var store: NutStore

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase
    @State private var preparation = DraftPreparation()
    @FocusState private var composerFocused: Bool

    @State private var page: String?
    @State private var isPaging = false
    @State private var utilityPage: String?
    private var isOnUtilityPage: Bool { utilityPage != nil }
    @State private var activeSheet: ActiveSheet?
    @State private var transientMood: CreatureMood?
    @State private var moodResetTask: Task<Void, Never>?
    @State private var bounceCount = 0
    @State private var confirmExportPrivacy = false
    @State private var isPreparingExport = false
    @State private var isPresentingExporter = false
    @State private var exportDocument: NutExportDocument?
    @State private var exportFilename = "Gizmo.nut"
    @State private var exportBanner: String?
    @State private var isPickingFile = false
    @State private var incoming: IncomingNut?
    @State private var isShowingPhotoPicker = false
    @State private var selectedPhotoItems: [PhotosPickerItem] = []
    @StateObject private var voice = VoiceInput()
    @State private var isHoldingSend = false
    @State private var willCancelVoice = false

    private var currentNut: NutRecord? { store.activeNut }

    private var currentDraftText: String {
        currentNut.map { store.draft(for: $0.id) } ?? ""
    }

    private var preparationInput: DraftInput? {
        guard scenePhase == .active, composerFocused, store.sendingNutID == nil, let nut = currentNut else { return nil }
        let text = currentDraftText
        let photos = store.pendingPhotos(for: nut.id).map(\.id)
        guard !photos.isEmpty || !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        return DraftInput(path: nut.url.path, session: nut.overview.activeSession, text: text, photos: photos)
    }

    private var draftBinding: Binding<String> {
        Binding(
            get: {
                guard let nut = currentNut else { return "" }
                return store.draft(for: nut.id)
            },
            set: { newValue in
                guard let nut = currentNut else { return }
                store.setDraft(newValue, for: nut.id)
            }
        )
    }

    private var isSendingCurrentNut: Bool {
        currentNut.map { store.sending?.belongs(to: $0) == true } ?? false
    }

    private var mood: CreatureMood {
        if isSendingCurrentNut { return .curious }
        if voice.isActive { return .curious }
        if let transientMood { return transientMood }
        let typing = !currentDraftText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        return composerFocused || typing ? .curious : .ready
    }

    private var statusLine: String? {
        if isSendingCurrentNut {
            if store.stopping { return "Stopping…" }
            guard store.partialReply.isEmpty else { return nil }
            return store.activity.isEmpty ? "Thinking…" : store.activity
        }
        if store.isOffline { return "Offline" }
        return store.hasAPIKey && store.keyState == .rejected ? "Key does not work" : nil
    }

    var body: some View {
        NavigationStack {
            Group {
                if let nut = currentNut {
                    chat(with: nut)
                } else if store.isLoading {
                    ProgressView()
                } else {
                    noNuts
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(WalnutTheme.canvas.ignoresSafeArea())
            .navigationBarTitleDisplayMode(.inline)
            .toolbarBackgroundVisibility(.hidden, for: .navigationBar)
            .toolbar {
                if let nut = currentNut {
                    toolbar(for: nut)
                }
            }
        }
        .tint(WalnutTheme.ink)
        .photosPicker(
            isPresented: $isShowingPhotoPicker,
            selection: $selectedPhotoItems,
            maxSelectionCount: 4,
            matching: .images
        )
        .task(id: preparationInput, priority: .utility) { [input = preparationInput] in
            _ = await preparation.prepare(input)
        }
        .onChange(of: selectedPhotoItems) { _, items in
            guard !items.isEmpty, let nut = currentNut else { return }
            selectedPhotoItems = []
            Task {
                for item in items {
                    if let data = try? await item.loadTransferable(type: Data.self),
                       let photo = PendingPhoto.from(data: data)
                    {
                        store.addPendingPhoto(photo, for: nut.id)
                    }
                }
            }
        }
        .onChange(of: voice.phase) { _, phase in
            if phase == .listening { UIImpactFeedbackGenerator(style: .medium).impactOccurred() }
        }
        .onChange(of: scenePhase) { _, phase in
            if phase == .background { voice.finish(sending: false) }
        }
        .onChange(of: activeSheet) { _, sheet in
            if sheet != nil { voice.finish(sending: false) }
        }
        .onChange(of: statusLine) { _, status in
            if let status { AccessibilityNotification.Announcement(status).post() }
        }
        .onChange(of: store.sending?.nut.name) { name, next in
            guard let name, next == nil, store.failed.isEmpty else { return }
            AccessibilityNotification.Announcement("\(name) replied").post()
        }
        .onChange(of: store.offersDemos) { _, offers in
            if offers, activeSheet == nil { activeSheet = .firstStart }
        }
        .sheet(item: $activeSheet) { sheet($0).tint(WalnutTheme.ink) }
        .onOpenURL { url in
            activeSheet = nil
            afterSheet { read(url) }
        }
        .background {
            Color.clear
                .fileImporter(isPresented: $isPickingFile, allowedContentTypes: [.walnutNut, .data]) { result in
                    switch result {
                    case .success(let url): read(url)
                    case .failure(let error): store.errorMessage = error.localizedDescription
                    }
                }
        }
        .alert(
            incoming.map { $0.existing == nil ? "Open \($0.name)?" : "You already have \($0.name)" } ?? "",
            isPresented: Binding { incoming != nil } set: { if !$0 { incoming = nil } },
            presenting: incoming
        ) { nut in
            if let existing = nut.existing {
                Button("Keep both") { open(nut) }
                Button("Replace with the file", role: .destructive) { open(nut, replacing: existing) }
            } else {
                Button("Open") { open(nut) }
            }
            Button("Cancel", role: .cancel) { store.discard(nut.url) }
        } message: { nut in
            if let existing = nut.existing {
                Text("On this iPhone: \(IncomingNut.summary(existing.overview)).\nIn the file: \(IncomingNut.summary(nut.overview)).\n\nReplace deletes the version on this iPhone.")
            } else {
                Text("\(IncomingNut.summary(nut.overview)). A Nut brings its own memories, skills and instructions. Open it only if you trust the person who sent it.")
            }
        }
        .confirmationDialog(
            "Save a copy of \(currentNut?.name ?? "Nut")?",
            isPresented: $confirmExportPrivacy,
            titleVisibility: .visible
        ) {
            Button("Continue to Files") {
                startExport()
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Private copy. Chats, photos, and skills inside can contain sensitive data. Anyone who receives this .nut file can read it.")
        }
        .fileExporter(
            isPresented: $isPresentingExporter,
            document: exportDocument,
            contentType: .walnutNut,
            defaultFilename: exportFilename
        ) { result in
            switch result {
            case .success(let url):
                exportBanner = "Saved \(url.lastPathComponent)"
                UINotificationFeedbackGenerator().notificationOccurred(.success)
            case .failure(let error):
                let nsError = error as NSError
                if nsError.domain != NSCocoaErrorDomain || nsError.code != NSUserCancelledError {
                    store.errorMessage = error.localizedDescription
                }
            }
            exportDocument = nil
        }
    }

    @ViewBuilder
    private func sheet(_ sheet: ActiveSheet) -> some View {
        switch sheet {
        case .nut:
            NutSheet(
                store: store,
                onHatch: { present(.hatch) },
                onDemos: { present(.demos) },
                onConnect: { present(.settings) },
                onExport: { afterSheet { confirmExportPrivacy = true } },
                onOpenFile: { afterSheet { isPickingFile = true } }
            )
            .modifier(GrowingSheet())
        case .chats:
            if let nut = currentNut {
                ChatsSheet(store: store, nut: nut)
                    .modifier(GrowingSheet())
            }
        case .hatch:
            HatchNutSheet(store: store) { _ in
                triggerTransientMood(.happy, duration: 2.0)
                bounceCount += 1
            }
            .presentationDetents([.large])
        case .demos, .firstStart:
            DemoNutsSheet(store: store, isFirstStart: sheet == .firstStart)
                .presentationDetents([.large])
        case .settings:
            SettingsSheet(store: store) {
                triggerTransientMood(.happy, duration: 1.6)
            }
            .modifier(GrowingSheet())
        case .camera:
            if let nut = currentNut {
                CameraPicker { image in
                    if let photo = PendingPhoto.from(image: image) {
                        store.addPendingPhoto(photo, for: nut.id)
                    }
                }
                .ignoresSafeArea()
            }
        }
    }

    private func afterSheet(_ action: @escaping () -> Void) {
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(260))
            action()
        }
    }

    private func present(_ sheet: ActiveSheet) {
        afterSheet { activeSheet = sheet }
    }

    @ToolbarContentBuilder
    private func toolbar(for nut: NutRecord) -> some ToolbarContent {
        if !isOnUtilityPage {
            ToolbarItem(placement: .topBarLeading) {
                Button("Chats", systemImage: "list.bullet") {
                    activeSheet = .chats
                }
            }
        }
        ToolbarItem(placement: .principal) {
            if isOnUtilityPage {
                Text(utilityPage == Self.collectionPageID ? store.collectionTitle : "New Nut").font(.headline)
            } else {
                title(for: nut)
            }
        }
        if !isOnUtilityPage {
            ToolbarItem(placement: .topBarTrailing) {
                Button("New chat", systemImage: "square.and.pencil") {
                    composerFocused = false
                    Task { await store.startNewChat(for: nut) }
                }
                .disabled(nut.overview.messages.isEmpty)
            }
        }
    }

    private func title(for nut: NutRecord) -> some View {
        let showsFace = !NutPage.isEmpty(nut, in: store)
        return Menu {
            ForEach(store.nuts) { candidate in
                Button {
                    store.select(candidate)
                } label: {
                    if candidate.id == nut.id {
                        Label(candidate.name, systemImage: "checkmark")
                    } else {
                        Text(candidate.name)
                    }
                }
            }
            Divider()
            Button("Hatch a Nut", systemImage: "plus") { activeSheet = .hatch }
        } label: {
            HStack(spacing: 7) {
                if showsFace {
                    WalnutAvatarView(appearance: nut.appearance, size: 30, mood: mood)
                        .transition(.scale.combined(with: .opacity))
                }
                VStack(spacing: 0) {
                    Text(nut.name)
                        .font(.system(.headline, design: .rounded).weight(.bold))
                    if let statusLine {
                        Text(statusLine)
                            .font(.caption2)
                            .foregroundStyle(WalnutTheme.inkMuted)
                    }
                }
                .lineLimit(1)
                Image(systemName: "chevron.down")
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(WalnutTheme.inkMuted)
            }
            .foregroundStyle(WalnutTheme.ink)
            .padding(.horizontal, 14)
            .frame(minHeight: 44)
            .fixedSize()
            .contentShape(Capsule())
            .glassEffect(.regular.interactive(), in: .capsule)
        } primaryAction: {
            activeSheet = .nut
        }
        .buttonStyle(.plain)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        .animation(reduceMotion ? nil : .spring(response: 0.38, dampingFraction: 0.85), value: showsFace)
        .accessibilityLabel(statusLine.map { "\(nut.name), \($0)" } ?? nut.name)
        .accessibilityHint("Opens memory, skills and settings")
        .accessibilityAction(named: "Next Nut") { store.switchRelative(step: 1) }
        .accessibilityAction(named: "Previous Nut") { store.switchRelative(step: -1) }
    }

    private func chat(with nut: NutRecord) -> some View {
        GeometryReader { geometry in
            let insets = geometry.safeAreaInsets
            let height = geometry.size.height + insets.top + insets.bottom
            ScrollView(.horizontal) {
                LazyHStack(spacing: 0) {
                    NutMosaic(store: store, insets: insets, hatch: { activeSheet = .hatch }) { chosen in
                        utilityPage = nil
                        store.select(chosen)
                        withAnimation(reduceMotion ? nil : .snappy) { page = chosen.id }
                    }
                    .frame(width: geometry.size.width, height: height)
                    .accessibilityHidden(utilityPage != Self.collectionPageID)
                    .id(Self.collectionPageID)
                    ForEach(store.nuts) { candidate in
                        let isCurrent = candidate.id == nut.id && !isOnUtilityPage
                        NutPage(
                            store: store,
                            opened: candidate,
                            insets: insets,
                            height: height,
                            isCurrent: isCurrent,
                            isTyping: isCurrent && composerFocused,
                            mood: isCurrent ? mood : .ready,
                            bounceCount: bounceCount,
                            onPet: pet,
                            onConnect: { activeSheet = .settings },
                            onPhoto: { isShowingPhotoPicker = true },
                            onDraft: { text in
                                store.setDraft(text, for: candidate.id)
                                composerFocused = true
                            },
                            onDismissKeyboard: { composerFocused = false }
                        )
                        .frame(width: geometry.size.width, height: height)
                        .accessibilityHidden(!isCurrent)
                        .id(candidate.id)
                    }
                    HatchPage(
                        insets: insets,
                        height: height,
                        isCurrent: utilityPage == Self.hatchPageID,
                        onHatch: { activeSheet = .hatch },
                        onDemos: { activeSheet = .demos },
                        onOpenFile: { isPickingFile = true }
                    )
                    .frame(width: geometry.size.width, height: height)
                    .accessibilityHidden(utilityPage != Self.hatchPageID)
                    .id(Self.hatchPageID)
                }
                .scrollTargetLayout()
            }
            .scrollTargetBehavior(.paging)
            .scrollEdgeEffectHidden(true, for: .all)
            .scrollPosition(id: $page)
            .scrollIndicators(.hidden)
            .scrollDisabled(composerFocused || voice.isActive)
            .onScrollPhaseChange { _, phase in
                isPaging = phase == .interacting || phase == .decelerating
                if phase == .idle { settle() }
            }
            .ignoresSafeArea()
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: 8) {
                statusBanners
                waitingRow(for: nut)
                composer(for: nut)
            }
            .padding(.horizontal, 16)
            .padding(.top, 6)
            .padding(.bottom, 8)
            .opacity(isOnUtilityPage ? 0 : (isPaging ? 0.45 : 1))
            .disabled(isOnUtilityPage || isPaging)
            .accessibilityHidden(isOnUtilityPage)
            .animation(.easeOut(duration: 0.16), value: isPaging)
            .animation(.easeOut(duration: 0.2), value: isOnUtilityPage)
        }
        .onAppear { page = store.activeNutID }
        .onChange(of: store.activeNutID) { _, id in
            voice.finish(sending: false)
            utilityPage = nil
            guard page != id else { return }
            withAnimation(reduceMotion ? nil : .spring(response: 0.4, dampingFraction: 0.95)) { page = id }
        }
    }

    private func settle() {
        guard let page else { return }
        utilityPage = page == Self.hatchPageID || page == Self.collectionPageID ? page : nil
        guard !isOnUtilityPage, page != store.activeNutID, let nut = store.nuts.first(where: { $0.id == page }) else { return }
        store.select(nut)
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
    }

    private func pet() {
        bounceCount += 1
        triggerTransientMood(.happy, duration: 1.7)
        UIImpactFeedbackGenerator(style: .soft).impactOccurred()
    }

    @ViewBuilder
    private func waitingRow(for nut: NutRecord) -> some View {
        if isSendingCurrentNut, let queued = store.queued {
            HStack(spacing: 8) {
                Text("Next: \(queued.displayText)")
                    .lineLimit(1)
                Spacer(minLength: 0)
                Button {
                    store.discard(queued)
                } label: {
                    Image(systemName: "xmark")
                        .font(.caption.weight(.bold))
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Remove the next message")
            }
            .font(.subheadline)
            .foregroundStyle(WalnutTheme.inkMuted)
            .padding(.leading, 16)
            .background(WalnutTheme.surface, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        } else if let sending = store.sending, !isSendingCurrentNut, composerFocused {
            Text("\(sending.nut.name) is still working. You can send when it is done.")
                .font(.subheadline)
                .foregroundStyle(WalnutTheme.inkMuted)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 16)
        }
    }

    @ViewBuilder
    private var statusBanners: some View {
        if exportBanner != nil || store.errorMessage != nil {
            VStack(spacing: 8) {
                if let banner = exportBanner {
                    statusBanner(
                        text: banner,
                        icon: "checkmark.circle.fill",
                        tint: WalnutTheme.sprout,
                        background: WalnutTheme.sproutSoft
                    ) {
                        exportBanner = nil
                    }
                    .task(id: banner) {
                        try? await Task.sleep(for: .seconds(8))
                        guard !Task.isCancelled else { return }
                        exportBanner = nil
                    }
                }

                if let error = store.errorMessage {
                    statusBanner(
                        text: error,
                        icon: "exclamationmark.triangle.fill",
                        tint: WalnutTheme.caution,
                        background: WalnutTheme.cautionSoft
                    ) {
                        store.errorMessage = nil
                    }
                }
            }
        }
    }

    private func composer(for nut: NutRecord) -> some View {
        let photos = store.pendingPhotos(for: nut.id)
        let hasText = !currentDraftText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        let canSend = hasText || !photos.isEmpty
        let isBusy = store.sendingNutID != nil
        let isSendingThisNut = isSendingCurrentNut
        let glowing = isSendingThisNut && store.partialReply.isEmpty && !store.stopping && scenePhase == .active
        let speaking = voice.isActive
        let stop = isSendingThisNut && !canSend && !speaking
        let canHold = !stop && !speaking && !store.stopping
        let enabled = speaking
            ? voice.phase != .finishing
            : !store.stopping && (stop || (canSend && (!isBusy || (isSendingThisNut && store.queued == nil))))
        let holding = speaking && isHoldingSend
        let shape = RoundedRectangle(cornerRadius: Self.composerRadius, style: .continuous)

        return VStack(spacing: 8) {
            if !photos.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(photos) { photo in
                            ZStack(alignment: .topTrailing) {
                                Image(uiImage: photo.image)
                                    .resizable()
                                    .scaledToFill()
                                    .frame(width: 72, height: 72)
                                    .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))

                                Button {
                                    store.removePendingPhoto(photo.id, for: nut.id)
                                } label: {
                                    Image(systemName: "xmark.circle.fill")
                                        .font(.title3)
                                        .foregroundStyle(.white, .black.opacity(0.7))
                                        .frame(width: 44, height: 44, alignment: .topTrailing)
                                        .contentShape(Rectangle())
                                }
                                .offset(x: 7, y: -7)
                                .accessibilityLabel("Remove photo")
                            }
                            .padding(.top, 7)
                            .padding(.trailing, 7)
                        }
                    }
                    .padding(.horizontal, 2)
                }
            }

            HStack(alignment: .bottom, spacing: 2) {
                if speaking {
                    composerIcon("xmark", label: "Cancel voice message") { voice.cancel() }
                } else {
                    Menu {
                        Button("Photo library", systemImage: "photo.on.rectangle") {
                            isShowingPhotoPicker = true
                        }
                        if UIImagePickerController.isSourceTypeAvailable(.camera) {
                            Button("Take photo", systemImage: "camera") {
                                activeSheet = .camera
                            }
                        }
                    } label: {
                        composerSymbol("plus")
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Add a photo")
                }

                ZStack(alignment: .topLeading) {
                    TextField(
                        "Message \(nut.name)",
                        text: draftBinding,
                        prompt: Text("Message \(nut.name)").foregroundStyle(WalnutTheme.inkMuted),
                        axis: .vertical
                    )
                    .foregroundStyle(WalnutTheme.ink)
                    .lineLimit(1...5)
                    .focused($composerFocused)
                    .accessibilityIdentifier("composer")
                    .opacity(speaking ? 0 : 1)
                    .accessibilityHidden(speaking)
                    if speaking {
                        voiceText
                    }
                }
                .padding(.vertical, 13)
                .frame(minHeight: 50)

                if !holding {
                    if speaking {
                        composerIcon("checkmark", label: "Finish and keep the text") { voice.finish(sending: false) }
                            .disabled(voice.phase == .finishing)
                    } else {
                        composerIcon("mic", label: "Speak to \(nut.name)") { startVoice(for: nut, holding: false) }
                            .disabled(store.stopping)
                    }
                }

                Button {
                    if speaking {
                        voice.finish(sending: true)
                    } else if stop {
                        store.stopReply()
                    } else if !enabled {
                        return
                    } else if store.hasAPIKey {
                        sendCurrentDraft(for: nut)
                    } else {
                        activeSheet = .settings
                    }
                } label: {
                    Image(systemName: holding ? "mic.fill" : (stop ? "stop.fill" : (isSendingThisNut ? "arrow.up.to.line" : "arrow.up")))
                        .contentTransition(.symbolEffect(.replace))
                        .font(stop ? .footnote : .body.weight(.bold))
                        .dynamicTypeSize(...DynamicTypeSize.xxLarge)
                        .foregroundStyle(enabled ? WalnutTheme.onTint : WalnutTheme.inkMuted)
                        .frame(width: 38, height: 38)
                        .background(enabled ? store.tint(for: nut).fill : WalnutTheme.ink.opacity(0.08), in: Circle())
                        .scaleEffect(holding ? 1.2 : 1)
                        .frame(width: 48, height: 50)
                        .contentShape(Rectangle())
                }
                .buttonStyle(HoldButtonStyle(
                    canHold: canHold,
                    onHold: { startVoice(for: nut, holding: true) },
                    onSlide: { willCancelVoice = $0 < -80 },
                    onRelease: releaseSend
                ))
                .disabled(!enabled && !canHold)
                .accessibilityLabel(stop ? "Stop reply" : (isSendingThisNut ? "Queue message" : "Send to \(nut.name)"))
                .accessibilityHint(canHold ? "Touch and hold to speak" : "")
            }
            .padding(.leading, 4)
            .glassEffect(.regular, in: shape)
            .overlay {
                VoiceRim(
                    meter: voice.meter,
                    color: willCancelVoice ? WalnutTheme.inkMuted : store.tint(for: nut).fill.mix(with: WalnutTheme.ink, by: 0.25),
                    radius: Self.composerRadius,
                    isActive: speaking
                )
                if glowing && !speaking {
                    ComposerGlow(usingSkill: store.activity == "Running a skill…")
                        .transition(.opacity)
                }
            }
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.32), value: glowing)
            .animation(reduceMotion ? nil : .spring(response: 0.3, dampingFraction: 0.75), value: speaking)
        }
    }

    private func composerSymbol(_ symbol: String) -> some View {
        Image(systemName: symbol)
            .font(.title3)
            .dynamicTypeSize(...DynamicTypeSize.xxLarge)
            .foregroundStyle(WalnutTheme.ink)
            .frame(width: 44, height: 50)
            .contentShape(Rectangle())
    }

    private func composerIcon(_ symbol: String, label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) { composerSymbol(symbol) }
            .buttonStyle(.plain)
            .accessibilityLabel(label)
    }

    private var voiceText: some View {
        let spoken = voice.heard.trimmingCharacters(in: .whitespacesAndNewlines)
        let prompt: String
        switch voice.phase {
        case .idle, .starting: prompt = "One moment…"
        case .listening: prompt = isHoldingSend ? "Slide left to cancel" : "Listening…"
        case .finishing: prompt = "Finishing…"
        }
        let shown = willCancelVoice ? "Release to cancel" : (spoken.isEmpty ? prompt : joined(currentDraftText, spoken))
        return Text(shown)
            .foregroundStyle(willCancelVoice || spoken.isEmpty ? WalnutTheme.inkMuted : WalnutTheme.ink)
            .lineLimit(5)
            .truncationMode(.head)
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityIdentifier("voice-text")
    }

    private func joined(_ draft: String, _ spoken: String) -> String {
        let draft = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        return draft.isEmpty ? spoken : "\(draft) \(spoken)"
    }

    private func startVoice(for nut: NutRecord, holding: Bool) {
        guard store.hasAPIKey, let key = OpenAIKeychain.loadAPIKey() else {
            activeSheet = .settings
            return
        }
        let permission = AVAudioApplication.shared.recordPermission
        guard permission == .granted else {
            Task {
                if await !VoiceInput.isAllowed() {
                    store.errorMessage = "Walnut cannot hear you. Allow the microphone for Walnut in Settings."
                } else if !holding {
                    startVoice(for: nut, holding: false)
                }
            }
            return
        }
        store.errorMessage = nil
        isHoldingSend = holding
        willCancelVoice = false
        voice.start(apiKey: key, keywords: [nut.name]) { text, send, error in
            if !text.isEmpty {
                store.setDraft(joined(store.draft(for: nut.id), text), for: nut.id)
            }
            if let error {
                store.report(error)
            } else if text.isEmpty {
                store.errorMessage = "Walnut did not hear anything. Try again."
            } else if send, let current = currentNut, current.id == nut.id {
                sendCurrentDraft(for: current)
            }
        }
    }

    private func releaseSend() {
        if willCancelVoice {
            voice.cancel()
        } else {
            voice.finish(sending: false)
        }
        willCancelVoice = false
    }

    private func statusBanner(
        text: String,
        icon: String,
        tint: Color,
        background: Color,
        onDismiss: @escaping () -> Void
    ) -> some View {
        HStack(spacing: 10) {
            Image(systemName: icon)
                .foregroundStyle(tint)
            Text(text)
                .font(.subheadline)
                .foregroundStyle(WalnutTheme.ink)
                .fixedSize(horizontal: false, vertical: true)
            Spacer()
            Button(action: onDismiss) {
                Image(systemName: "xmark")
                    .font(.caption.weight(.bold))
                    .foregroundStyle(WalnutTheme.inkMuted)
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Close message")
        }
        .padding(.leading, 14)
        .background(background, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
    }

    private var noNuts: some View {
        VStack(spacing: 16) {
            WalnutCreatureView(appearance: NutAppearance.preview(name: ""), mood: .resting, size: 160)
            Text("No Nuts found")
                .font(.system(.title, design: .rounded).weight(.bold))
            if let error = store.errorMessage {
                Text(error)
                    .foregroundStyle(WalnutTheme.inkMuted)
                    .multilineTextAlignment(.center)
            }
            Button("Hatch a Nut") { activeSheet = .hatch }
                .buttonStyle(PrimaryButtonStyle())
            Button("Open a Nut from a file") { isPickingFile = true }
                .frame(minHeight: 44)
        }
        .foregroundStyle(WalnutTheme.ink)
        .padding(28)
    }

    private func sendCurrentDraft(for nut: NutRecord) {
        guard let message = store.captureDraft(for: nut) else { return }
        composerFocused = false
        store.submit(message)
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
    }

    private func triggerTransientMood(_ mood: CreatureMood, duration: Double) {
        moodResetTask?.cancel()
        transientMood = mood
        moodResetTask = Task { @MainActor in
            try? await Task.sleep(nanoseconds: UInt64(duration * 1_000_000_000))
            guard !Task.isCancelled else { return }
            transientMood = nil
        }
    }

    private func read(_ file: URL) {
        store.errorMessage = nil
        Task {
            do {
                incoming = try await store.read(file: file)
            } catch {
                store.errorMessage = error.localizedDescription
            }
        }
    }

    private func open(_ nut: IncomingNut, replacing existing: NutRecord? = nil) {
        Task {
            do {
                try await store.open(nut, replacing: existing)
                triggerTransientMood(.happy, duration: 2.0)
                bounceCount += 1
            } catch {
                store.errorMessage = error.localizedDescription
            }
        }
    }

    private func startExport() {
        guard let nut = currentNut else { return }
        isPreparingExport = true
        store.errorMessage = nil
        Task {
            do {
                let (document, filename) = try await store.prepareExport(for: nut)
                exportDocument = document
                exportFilename = filename
                isPresentingExporter = true
            } catch {
                store.errorMessage = error.localizedDescription
                UINotificationFeedbackGenerator().notificationOccurred(.error)
            }
            isPreparingExport = false
        }
    }
}
