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
        let rim = RoundedRectangle(cornerRadius: 22, style: .continuous)
        let tint = usingSkill ? WalnutTheme.sprout : WalnutTheme.accent
        TimelineView(.animation(minimumInterval: 1.0 / 30, paused: still)) { timeline in
            Canvas { context, size in
                let bounds = CGRect(origin: .zero, size: size)
                let path = rim.path(in: bounds)
                let elapsed = max(0, timeline.date.timeIntervalSince(start))
                let phase = still ? 0.25 : (elapsed / 5 + 0.25).truncatingRemainder(dividingBy: 1)
                let point = path.trimmedPath(from: 0, to: phase).currentPoint ?? path.currentPoint ?? .zero
                let light = GraphicsContext.Shading.radialGradient(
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

private struct ChatScrollEdgeState: Equatable {
    let isAwayFromBottom: Bool
    let isPulledPastTop: Bool
    let isScrolledDown: Bool
}

private enum ActiveSheet: Identifiable {
    case myNuts
    case hatch
    case about
    case settings
    case camera

    var id: Int {
        switch self {
        case .myNuts: return 1
        case .hatch: return 2
        case .about: return 3
        case .settings: return 4
        case .camera: return 5
        }
    }
}

struct MainView: View {
    @ObservedObject var store: NutStore

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase
    @State private var preparation = DraftPreparation()
    @FocusState private var composerFocused: Bool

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
    @State private var isShowingPhotoPicker = false
    @State private var selectedPhotoItems: [PhotosPickerItem] = []
    @State private var isHeaderExpanded = false
    @State private var lastHeaderToggle = Date.distantPast
    @State private var isAwayFromBottom = false
    @State private var isUserScrolling = false
    @State private var showScrollJump = false
    @State private var scrollJumpHideTask: Task<Void, Never>?

    private var currentNut: NutRecord? {
        store.activeNut
    }

    private var currentDraftText: String {
        guard let nut = currentNut else { return "" }
        return store.draft(for: nut.id)
    }

    private var preparationInput: DraftInput? {
        guard scenePhase == .active, composerFocused, store.sendingNutID == nil,
              let nut = currentNut, !showSlashActions else { return nil }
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
        guard let nut = currentNut else { return false }
        return store.sending?.belongs(to: nut) == true
    }

    private var effectiveMood: CreatureMood {
        if isSendingCurrentNut {
            return .curious
        }
        if let transientMood {
            return transientMood
        }
        if composerFocused || !currentDraftText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return .curious
        }
        return .ready
    }

    private var showSlashActions: Bool {
        currentDraftText.trimmingCharacters(in: .whitespaces).hasPrefix("/")
    }

    var body: some View {
        NavigationStack {
            ZStack {
                WalnutTheme.canvas.ignoresSafeArea()

                if let nut = currentNut {
                    let hasMessages = !nut.overview.messages.isEmpty || isSendingCurrentNut
                    let showFullCard = !hasMessages || isHeaderExpanded

                    VStack(spacing: 0) {
                        if hasMessages {
                            Group {
                                if showFullCard {
                                    heroCharacterStage(for: nut, showCollapseButton: true)
                                        .padding(.horizontal, 16)
                                        .padding(.top, 6)
                                        .padding(.bottom, 6)
                                } else {
                                    pinnedNutHeader(for: nut)
                                }
                            }
                            .transition(.opacity.combined(with: .scale(scale: 0.98, anchor: .top)))
                        }

                        ScrollViewReader { proxy in
                            ZStack(alignment: .bottom) {
                                ScrollView(.vertical) {
                                    VStack(spacing: 16) {
                                        if !hasMessages {
                                            heroCharacterStage(for: nut, showCollapseButton: false)
                                        }

                                        conversationSection(for: nut)

                                        Color.clear
                                            .frame(height: 1)
                                            .id("walnut-chat-bottom")
                                    }
                                    .padding(.horizontal, 16)
                                    .padding(.top, 10)
                                    .padding(.bottom, 14)
                                }
                                .scrollIndicators(.visible, axes: .vertical)
                                .scrollIndicatorsFlash(onAppear: true)
                                .scrollIndicatorsFlash(trigger: nut.id)
                                .scrollDismissesKeyboard(.interactively)
                                .modifier(
                                    ChatScrollObserverModifier(
                                        onEdgeChange: { edge in
                                            handleScrollEdgeChange(edge, hasMessages: hasMessages)
                                        },
                                        onUserScrollActivity: { isScrolling in
                                            handleUserScrollActivity(isScrolling, hasMessages: hasMessages)
                                        }
                                    )
                                )
                                .onAppear {
                                    isHeaderExpanded = nut.overview.messages.count <= 2
                                    hideScrollJumpImmediately()
                                    if hasMessages {
                                        proxy.scrollTo("walnut-chat-bottom", anchor: .bottom)
                                    }
                                }
                                .onChange(of: nut.id) { _, _ in
                                    lastHeaderToggle = Date()
                                    isAwayFromBottom = false
                                    isUserScrolling = false
                                    hideScrollJumpImmediately()
                                    let shouldExpand = nut.overview.messages.count <= 2
                                    withAnimation(reduceMotion ? nil : .spring(response: 0.32, dampingFraction: 0.84)) {
                                        isHeaderExpanded = shouldExpand
                                    }
                                    if !nut.overview.messages.isEmpty {
                                        DispatchQueue.main.async {
                                            proxy.scrollTo("walnut-chat-bottom", anchor: .bottom)
                                        }
                                    }
                                }
                                .onChange(of: nut.overview.activeSession) { _, _ in
                                    lastHeaderToggle = Date()
                                    isAwayFromBottom = false
                                    isUserScrolling = false
                                    hideScrollJumpImmediately()
                                    let shouldExpand = nut.overview.messages.count <= 2
                                    withAnimation(reduceMotion ? nil : .spring(response: 0.32, dampingFraction: 0.84)) {
                                        isHeaderExpanded = shouldExpand
                                    }
                                }
                                .onChange(of: nut.overview.messages.count) { _, newCount in
                                    hideScrollJumpImmediately()
                                    guard !isUserScrolling && !isAwayFromBottom else { return }
                                    if newCount > 2 && isHeaderExpanded {
                                        setHeaderExpanded(false)
                                    }
                                    withAnimation(reduceMotion ? nil : .easeOut(duration: 0.22)) {
                                        proxy.scrollTo("walnut-chat-bottom", anchor: .bottom)
                                    }
                                }
                                .onChange(of: store.partialReply) { _, text in
                                    if !text.isEmpty && isSendingCurrentNut && !isUserScrolling && !isAwayFromBottom {
                                        proxy.scrollTo("walnut-chat-bottom", anchor: .bottom)
                                    }
                                }
                                .onChange(of: store.sending?.id) { _, _ in
                                    if isSendingCurrentNut {
                                        hideScrollJumpImmediately()
                                        if nut.overview.messages.count >= 2 {
                                            setHeaderExpanded(false)
                                        }
                                        withAnimation(reduceMotion ? nil : .easeOut(duration: 0.2)) {
                                            proxy.scrollTo("walnut-chat-bottom", anchor: .bottom)
                                        }
                                    }
                                }
                                .onChange(of: composerFocused) { _, focused in
                                    if focused {
                                        hideScrollJumpImmediately()
                                        if hasMessages && isHeaderExpanded {
                                            setHeaderExpanded(false)
                                        }
                                    }
                                }

                                if hasMessages {
                                    scrollJumpOverlayButton {
                                        UIImpactFeedbackGenerator(style: .light).impactOccurred()
                                        hideScrollJumpImmediately()
                                        if isHeaderExpanded {
                                            setHeaderExpanded(false)
                                        }
                                        withAnimation(reduceMotion ? nil : .spring(response: 0.34, dampingFraction: 0.86)) {
                                            proxy.scrollTo("walnut-chat-bottom", anchor: .bottom)
                                        }
                                    }
                                    .padding(.bottom, 12)
                                    .opacity(showScrollJump ? 0.94 : 0)
                                    .scaleEffect(showScrollJump ? 1.0 : 0.84)
                                    .allowsHitTesting(showScrollJump)
                                    .animation(
                                        reduceMotion ? nil : .easeOut(duration: showScrollJump ? 0.18 : 0.32),
                                        value: showScrollJump
                                    )
                                }
                            }
                        }

                        if showSlashActions {
                            slashActionBar(for: nut)
                                .transition(.move(edge: .bottom).combined(with: .opacity))
                        }

                        statusBanners

                        composerBar(for: nut)
                    }
                } else if store.isLoading {
                    VStack(spacing: 14) {
                        ProgressView()
                            .tint(WalnutTheme.accent)
                        Text("Hatching Gizmo…")
                            .font(.system(.headline, design: .rounded))
                            .foregroundStyle(WalnutTheme.inkMuted)
                    }
                } else {
                    emptyFallbackView
                }
            }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    if let nut = currentNut {
                        Button {
                            activeSheet = .myNuts
                        } label: {
                            HStack(spacing: 7) {
                                WalnutAvatarView(appearance: nut.appearance, size: 28)
                                    .frame(width: 28, height: 28)
                                Text(nut.name)
                                    .font(.system(.headline, design: .rounded))
                                    .foregroundStyle(WalnutTheme.ink)
                                    .lineLimit(1)
                                Image(systemName: "chevron.down")
                                    .font(.caption.weight(.bold))
                                    .foregroundStyle(WalnutTheme.inkMuted)
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                            .background(WalnutTheme.surface, in: Capsule())
                            .overlay(Capsule().stroke(WalnutTheme.border, lineWidth: 1))
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("\(nut.name), switch Nut")
                        .accessibilityHint("Opens \(store.collectionTitle)")
                    }
                }

                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        activeSheet = .hatch
                    } label: {
                        Image(systemName: "plus")
                            .font(.body.weight(.semibold))
                            .foregroundStyle(WalnutTheme.ink)
                    }
                    .accessibilityLabel("Hatch a Nut")
                }
            }
        }
        .photosPicker(
            isPresented: $isShowingPhotoPicker,
            selection: $selectedPhotoItems,
            maxSelectionCount: 4,
            matching: .images
        )
        .task(id: preparationInput, priority: .utility) { [input = preparationInput] in
            _ = await preparation.prepare(input)
        }
        .onChange(of: selectedPhotoItems) { _, newItems in
            guard !newItems.isEmpty, let nut = currentNut else { return }
            let items = newItems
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
        .sheet(item: $activeSheet) { sheet in
            switch sheet {
            case .myNuts:
                MyNutsSheet(
                    store: store,
                    onHatchTapped: {
                        Task { @MainActor in
                            try? await Task.sleep(nanoseconds: 260_000_000)
                            activeSheet = .hatch
                        }
                    },
                    onConnectionTapped: {
                        Task { @MainActor in
                            try? await Task.sleep(nanoseconds: 260_000_000)
                            activeSheet = .settings
                        }
                    }
                )
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)

            case .hatch:
                HatchNutSheet(store: store) { _ in
                    triggerTransientMood(.happy, duration: 2.0)
                    bounceCount += 1
                }
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)

            case .about:
                if let nut = currentNut {
                    AboutNutSheet(
                        store: store,
                        nut: nut,
                        onRequestExport: {
                            Task { @MainActor in
                                try? await Task.sleep(nanoseconds: 260_000_000)
                                confirmExportPrivacy = true
                            }
                        }
                    )
                    .presentationDetents([.large])
                    .presentationDragIndicator(.visible)
                }

            case .settings:
                SettingsSheet(store: store) {
                    triggerTransientMood(.happy, duration: 1.6)
                }
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)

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
            .padding(.horizontal, 16)
            .padding(.top, 6)
        }
    }

    private func pinnedNutHeader(for nut: NutRecord) -> some View {
        VStack(spacing: 8) {
            HStack(spacing: 12) {
                Button {
                    setHeaderExpanded(true)
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                } label: {
                    HStack(spacing: 12) {
                        WalnutCreatureView(
                            appearance: nut.appearance,
                            mood: effectiveMood,
                            size: 48,
                            bounceCount: bounceCount
                        )
                        .frame(width: 48, height: 48)

                        VStack(alignment: .leading, spacing: 2) {
                            Text(nut.name)
                                .font(.system(.headline, design: .rounded).weight(.bold))
                                .foregroundStyle(WalnutTheme.ink)
                            HStack(spacing: 5) {
                                Circle()
                                    .fill(isSendingCurrentNut ? WalnutTheme.accent : WalnutTheme.sprout)
                                    .frame(width: 6, height: 6)
                                Text(compactSubtitle(for: nut))
                                    .font(.caption)
                                    .foregroundStyle(WalnutTheme.inkMuted)
                                    .lineLimit(1)
                            }
                        }

                        Spacer(minLength: 4)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Expand \(nut.name) card")

                if store.nuts.count > 1 {
                    HStack(spacing: 6) {
                        Button {
                            switchNut(step: -1)
                        } label: {
                            Image(systemName: "chevron.left")
                                .font(.caption2.weight(.bold))
                                .foregroundStyle(WalnutTheme.inkMuted)
                                .frame(width: 26, height: 26)
                                .background(WalnutTheme.surfaceElevated, in: Circle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Previous Nut")

                        HStack(spacing: 4) {
                            ForEach(store.nuts) { candidate in
                                Capsule()
                                    .fill(candidate.id == nut.id ? WalnutTheme.accent : WalnutTheme.border)
                                    .frame(width: candidate.id == nut.id ? 14 : 5, height: 5)
                            }
                        }
                        .accessibilityHidden(true)

                        Button {
                            switchNut(step: 1)
                        } label: {
                            Image(systemName: "chevron.right")
                                .font(.caption2.weight(.bold))
                                .foregroundStyle(WalnutTheme.inkMuted)
                                .frame(width: 26, height: 26)
                                .background(WalnutTheme.surfaceElevated, in: Circle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Next Nut")
                    }
                }
            }

            if nut.overview.hasStructure {
                structureStrip(for: nut)
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(
            LinearGradient(
                colors: [WalnutTheme.stageTop, WalnutTheme.stageBottom],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            ),
            in: RoundedRectangle(cornerRadius: 20, style: .continuous)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .stroke(WalnutTheme.border, lineWidth: 1)
        )
        .padding(.horizontal, 16)
        .padding(.top, 6)
        .padding(.bottom, 6)
        .contentShape(Rectangle())
        .simultaneousGesture(
            DragGesture(minimumDistance: 28)
                .onEnded { value in
                    guard store.nuts.count > 1 else { return }
                    if abs(value.translation.width) > abs(value.translation.height) * 1.2 {
                        if value.translation.width < -32 {
                            switchNut(step: 1)
                        } else if value.translation.width > 32 {
                            switchNut(step: -1)
                        }
                    }
                }
        )
        .modifier(
            NutSwipeAccessibilityModifier(
                enabled: store.nuts.count > 1,
                onPrevious: { switchNut(step: -1) },
                onNext: { switchNut(step: 1) }
            )
        )
    }

    private func heroCharacterStage(for nut: NutRecord, showCollapseButton: Bool) -> some View {
        ZStack(alignment: .topTrailing) {
            VStack(spacing: 10) {
                WalnutCreatureView(
                    appearance: nut.appearance,
                    mood: effectiveMood,
                    size: showCollapseButton ? 148 : 172,
                    bounceCount: bounceCount
                )
                .contentShape(Rectangle())
                .onTapGesture {
                    bounceCount += 1
                    triggerTransientMood(.happy, duration: 1.7)
                    UIImpactFeedbackGenerator(style: .soft).impactOccurred()
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("\(nut.name), \(effectiveMood.accessibilityDescription)")
                .accessibilityAddTraits(.isButton)
                .accessibilityAction(named: "Say hello") {
                    bounceCount += 1
                    triggerTransientMood(.happy, duration: 1.7)
                }
                .modifier(
                    NutSwipeAccessibilityModifier(
                        enabled: store.nuts.count > 1,
                        onPrevious: { switchNut(step: -1) },
                        onNext: { switchNut(step: 1) }
                    )
                )

                Button {
                    activeSheet = .about
                } label: {
                    VStack(spacing: 4) {
                        HStack(spacing: 5) {
                            Text(nut.name)
                                .font(.system(.title2, design: .rounded).weight(.bold))
                                .foregroundStyle(WalnutTheme.ink)
                            Image(systemName: "chevron.right")
                                .font(.caption.weight(.bold))
                                .foregroundStyle(WalnutTheme.inkMuted.opacity(0.75))
                        }

                        HStack(spacing: 6) {
                            Circle()
                                .fill(store.hasAPIKey && store.keyState != .rejected ? WalnutTheme.sprout : WalnutTheme.caution)
                                .frame(width: 7, height: 7)
                            Text(heroSubtitle(for: nut))
                                .font(.subheadline)
                                .foregroundStyle(WalnutTheme.inkMuted)
                        }
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 4)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("About \(nut.name), \(heroSubtitle(for: nut))")

                if nut.overview.hasStructure {
                    structureStrip(for: nut)
                }

                if store.nuts.count > 1 {
                    HStack(spacing: 10) {
                        Button {
                            switchNut(step: -1)
                        } label: {
                            Image(systemName: "chevron.left")
                                .font(.caption.weight(.bold))
                                .foregroundStyle(WalnutTheme.inkMuted)
                                .frame(width: 28, height: 28)
                                .background(WalnutTheme.surface.opacity(0.85), in: Circle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Previous Nut")

                        HStack(spacing: 5) {
                            ForEach(store.nuts) { candidate in
                                Capsule()
                                    .fill(candidate.id == nut.id ? WalnutTheme.accent : WalnutTheme.border)
                                    .frame(width: candidate.id == nut.id ? 18 : 6, height: 6)
                            }
                        }
                        .accessibilityHidden(true)

                        Button {
                            switchNut(step: 1)
                        } label: {
                            Image(systemName: "chevron.right")
                                .font(.caption.weight(.bold))
                                .foregroundStyle(WalnutTheme.inkMuted)
                                .frame(width: 28, height: 28)
                                .background(WalnutTheme.surface.opacity(0.85), in: Circle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Next Nut")
                    }
                    .padding(.top, 2)
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, showCollapseButton ? 14 : 18)
            .padding(.horizontal, 16)

            if showCollapseButton {
                Button {
                    setHeaderExpanded(false)
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                } label: {
                    Image(systemName: "chevron.up")
                        .font(.caption.weight(.bold))
                        .foregroundStyle(WalnutTheme.inkMuted)
                        .frame(width: 30, height: 30)
                        .background(WalnutTheme.surface.opacity(0.85), in: Circle())
                }
                .buttonStyle(.plain)
                .padding(12)
                .accessibilityLabel("Collapse \(nut.name) card")
            }
        }
        .background(
            LinearGradient(
                colors: [WalnutTheme.stageTop, WalnutTheme.stageBottom],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            ),
            in: RoundedRectangle(cornerRadius: 28, style: .continuous)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 28, style: .continuous)
                .stroke(WalnutTheme.border, lineWidth: 1)
        )
        .simultaneousGesture(
            DragGesture(minimumDistance: 32)
                .onEnded { value in
                    if abs(value.translation.width) > abs(value.translation.height) * 1.25 {
                        guard store.nuts.count > 1 else { return }
                        if value.translation.width < -36 {
                            switchNut(step: 1)
                        } else if value.translation.width > 36 {
                            switchNut(step: -1)
                        }
                    } else if showCollapseButton && value.translation.height < -32 {
                        setHeaderExpanded(false)
                        UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    }
                }
        )
    }

    private func setHeaderExpanded(_ expanded: Bool) {
        guard isHeaderExpanded != expanded else { return }
        lastHeaderToggle = Date()
        withAnimation(reduceMotion ? nil : .spring(response: 0.34, dampingFraction: 0.84)) {
            isHeaderExpanded = expanded
        }
    }

    private func scrollJumpOverlayButton(
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Image(systemName: "arrow.down")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(WalnutTheme.ink)
                .frame(width: 40, height: 40)
                .background(.ultraThinMaterial, in: Circle())
                .overlay(
                    Circle()
                        .fill(WalnutTheme.surface.opacity(0.18))
                )
                .overlay(
                    Circle()
                        .strokeBorder(
                            LinearGradient(
                                colors: [
                                    Color.white.opacity(0.45),
                                    WalnutTheme.border.opacity(0.4),
                                    Color.white.opacity(0.08)
                                ],
                                startPoint: .topLeading,
                                endPoint: .bottomTrailing
                            ),
                            lineWidth: 0.9
                        )
                )
                .shadow(color: Color.black.opacity(0.18), radius: 10, x: 0, y: 4)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Jump to bottom")
    }

    private func handleScrollEdgeChange(_ edge: ChatScrollEdgeState, hasMessages: Bool) {
        let wasAway = isAwayFromBottom
        isAwayFromBottom = edge.isAwayFromBottom

        if !hasMessages || !edge.isAwayFromBottom || composerFocused {
            hideScrollJumpImmediately()
        } else if !wasAway && Date().timeIntervalSince(lastHeaderToggle) > 0.35 {
            showScrollJump = true
            if isUserScrolling {
                scrollJumpHideTask?.cancel()
            } else {
                scheduleScrollJumpHide()
            }
        }

        guard hasMessages, Date().timeIntervalSince(lastHeaderToggle) > 0.45 else { return }
        if !isHeaderExpanded && edge.isPulledPastTop {
            setHeaderExpanded(true)
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
        } else if isHeaderExpanded && edge.isScrolledDown {
            setHeaderExpanded(false)
        }
    }

    private func handleUserScrollActivity(_ isScrolling: Bool, hasMessages: Bool) {
        isUserScrolling = isScrolling
        guard hasMessages, !composerFocused else {
            hideScrollJumpImmediately()
            return
        }
        if isScrolling {
            scrollJumpHideTask?.cancel()
            if isAwayFromBottom && Date().timeIntervalSince(lastHeaderToggle) > 0.35 {
                showScrollJump = true
            }
        } else if showScrollJump {
            scheduleScrollJumpHide()
        }
    }

    private func scheduleScrollJumpHide() {
        scrollJumpHideTask?.cancel()
        scrollJumpHideTask = Task { @MainActor in
            try? await Task.sleep(nanoseconds: 2_200_000_000)
            guard !Task.isCancelled else { return }
            showScrollJump = false
        }
    }

    private func hideScrollJumpImmediately() {
        scrollJumpHideTask?.cancel()
        showScrollJump = false
    }

    private func structureStrip(for nut: NutRecord) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 7) {
                ForEach(nut.overview.collections) { item in
                    structurePill(
                        icon: "tray.full",
                        label: "\(item.rows) \(item.displayName)",
                        tint: WalnutTheme.accent,
                        background: WalnutTheme.accentSoft.opacity(0.8)
                    )
                }

                ForEach(nut.overview.skillNames, id: \.self) { skill in
                    let label = skill
                        .replacingOccurrences(of: "_", with: " ")
                        .replacingOccurrences(of: "-", with: " ")
                    structurePill(
                        icon: "wand.and.stars",
                        label: label,
                        tint: WalnutTheme.sprout,
                        background: WalnutTheme.sproutSoft.opacity(0.85)
                    )
                }

                if !nut.overview.memories.isEmpty {
                    let count = nut.overview.memories.count
                    structurePill(
                        icon: "bookmark.fill",
                        label: "\(count) \(count == 1 ? "memory" : "memories")",
                        tint: WalnutTheme.inkMuted,
                        background: WalnutTheme.surface.opacity(0.9)
                    )
                }
            }
            .padding(.horizontal, 2)
        }
    }

    private func structurePill(icon: String, label: String, tint: Color, background: Color) -> some View {
        Button {
            activeSheet = .about
        } label: {
            HStack(spacing: 5) {
                Image(systemName: icon)
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(tint)
                Text(label)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(WalnutTheme.ink)
                    .lineLimit(1)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(background, in: Capsule())
            .overlay(Capsule().stroke(WalnutTheme.border.opacity(0.75), lineWidth: 1))
        }
        .buttonStyle(.plain)
    }

    private func compactSubtitle(for nut: NutRecord) -> String {
        if !store.hasAPIKey {
            return "Connect AI to chat"
        }
        return nut.overview.brainLabel
    }

    private func heroSubtitle(for nut: NutRecord) -> String {
        if !store.hasAPIKey {
            return "Saved on iPhone · Tap to connect"
        }
        if store.didAutoHatchGizmo && nut.overview.messages.isEmpty {
            return "Your personal AI bot · \(nut.overview.brainLabel)"
        }
        return nut.overview.brainLabel
    }

    @ViewBuilder
    private func conversationSection(for nut: NutRecord) -> some View {
        let isThinking = store.sending?.belongs(to: nut) == true
        let failures = store.failed.filter { $0.belongs(to: nut) }
        if nut.overview.messages.isEmpty && !isThinking && failures.isEmpty {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 8) {
                    Image(systemName: store.hasAPIKey ? "sparkles" : "internaldrive")
                        .foregroundStyle(store.hasAPIKey ? WalnutTheme.sprout : WalnutTheme.accent)
                    Text(
                        store.hasAPIKey
                            ? "\(nut.name) is ready"
                            : "\(nut.fileName) is live on this iPhone"
                    )
                    .font(.system(.subheadline, design: .rounded).weight(.semibold))
                    .foregroundStyle(WalnutTheme.ink)
                }

                Text(
                    store.hasAPIKey
                        ? "Chats, photos, memories, and learned skills save directly inside \(nut.fileName) and travel with you across devices."
                        : "One portable .nut file holds \(nut.name)’s memories, chats, and skills. Add an API key in Settings to start chatting."
                )
                .font(.subheadline)
                .foregroundStyle(WalnutTheme.inkMuted)
                .fixedSize(horizontal: false, vertical: true)

                if store.hasAPIKey {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 8) {
                            ForEach(
                                [
                                    "Hi \(nut.name)! What can you do on my iPhone?",
                                    "Remember I sort bakery receipts under groceries",
                                    "Run a quick Lua check on my workspace"
                                ],
                                id: \.self
                            ) { suggestion in
                                Button {
                                    store.setDraft(suggestion, for: nut.id)
                                    sendCurrentDraft(for: nut)
                                } label: {
                                    Text(suggestion)
                                        .font(.caption.weight(.medium))
                                        .foregroundStyle(WalnutTheme.ink)
                                        .padding(.horizontal, 12)
                                        .padding(.vertical, 7)
                                        .background(WalnutTheme.surfaceElevated, in: Capsule())
                                        .overlay(Capsule().stroke(WalnutTheme.border, lineWidth: 1))
                                }
                                .buttonStyle(.plain)
                                .disabled(store.sendingNutID != nil)
                            }
                        }
                    }
                }

                VStack(alignment: .leading, spacing: 10) {
                    if !store.hasAPIKey {
                        Button {
                            activeSheet = .settings
                        } label: {
                            Label("Connect AI", systemImage: "key.fill")
                                .font(.system(.subheadline, design: .rounded).weight(.semibold))
                                .foregroundStyle(WalnutTheme.userBubbleText)
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 10)
                                .background(WalnutTheme.accent, in: Capsule())
                        }
                        .buttonStyle(.plain)
                    }

                    HStack(spacing: 10) {
                        Button {
                            confirmExportPrivacy = true
                        } label: {
                            HStack(spacing: 6) {
                                if isPreparingExport {
                                    ProgressView()
                                        .controlSize(.small)
                                } else {
                                    Image(systemName: "square.and.arrow.up")
                                }
                                Text("Save a copy")
                            }
                            .font(.system(.subheadline, design: .rounded).weight(.semibold))
                            .foregroundStyle(WalnutTheme.accent)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 9)
                            .background(WalnutTheme.accentSoft, in: Capsule())
                        }
                        .buttonStyle(.plain)
                        .disabled(isPreparingExport || !nut.overview.exportReady)

                        Button {
                            activeSheet = .about
                        } label: {
                            Text("About \(nut.name)")
                                .font(.system(.subheadline, design: .rounded).weight(.semibold))
                                .foregroundStyle(WalnutTheme.ink)
                                .padding(.horizontal, 14)
                                .padding(.vertical, 9)
                                .background(WalnutTheme.surfaceElevated, in: Capsule())
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.top, 2)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(16)
            .background(WalnutTheme.surface, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 20, style: .continuous)
                    .stroke(WalnutTheme.border, lineWidth: 1)
            )
        } else {
            LazyVStack(spacing: 12) {
                ForEach(nut.overview.messages) { message in
                    messageRow(message, nut: nut)
                        .id(message.id)
                }

                ForEach(failures) { failed in
                    outgoingRow(failed, nut: nut)
                    HStack {
                        Spacer()
                        Text("Not completed").foregroundStyle(WalnutTheme.inkMuted)
                        if store.keyState == .rejected {
                            Button("Fix key") { activeSheet = .settings }
                        }
                        Button("Retry") { store.submit(failed) }
                            .disabled(store.sending != nil)
                        Button("Dismiss") { store.discard(failed) }
                    }
                    .font(.subheadline)
                }
                if isThinking, let sending = store.sending {
                    outgoingRow(sending, nut: nut)
                    if !store.partialReply.isEmpty {
                        messageRow(NutMessage(id: -1, role: "assistant", text: store.partialReply, at: 0), nut: nut)
                    } else {
                        HStack(spacing: 8) {
                            WalnutAvatarView(appearance: nut.appearance, size: 28)
                                .frame(width: 28, height: 28)
                            Text(store.stopping ? "Stopping…" : (store.activity.isEmpty ? "Thinking…" : store.activity))
                                .font(.subheadline)
                                .foregroundStyle(WalnutTheme.inkMuted)
                            Spacer()
                        }
                    }
                    if let queued = store.queued {
                        pendingUserRow(text: queued.displayText, images: queued.photos.map(\.image))
                        HStack {
                            Spacer()
                            Text("Queued").foregroundStyle(WalnutTheme.inkMuted)
                            Button("Remove") { store.discard(queued) }
                        }
                        .font(.subheadline)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func outgoingRow(_ message: OutgoingMessage, nut: NutRecord) -> some View {
        if nut.overview.messages.last?.isUser != true || nut.overview.messages.last?.text != message.displayText {
            pendingUserRow(text: message.displayText, images: message.photos.map(\.image))
        }
    }

    private func pendingUserRow(text: String, images: [UIImage]) -> some View {
        HStack(alignment: .bottom, spacing: 8) {
            Spacer(minLength: 42)
            VStack(alignment: .trailing, spacing: 6) {
                if !images.isEmpty {
                    HStack(spacing: 6) {
                        ForEach(Array(images.enumerated()), id: \.offset) { _, image in
                            Image(uiImage: image)
                                .resizable()
                                .scaledToFill()
                                .frame(width: 112, height: 112)
                                .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                                .overlay(
                                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                                        .stroke(WalnutTheme.border, lineWidth: 1)
                                )
                        }
                    }
                }
                Text(text)
                    .font(.body)
                    .foregroundStyle(WalnutTheme.userBubbleText)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(
                        WalnutTheme.userBubble,
                        in: RoundedRectangle(cornerRadius: 18, style: .continuous)
                    )
            }
        }
    }

    private func messageRow(_ message: NutMessage, nut: NutRecord) -> some View {
        HStack(alignment: .bottom, spacing: 8) {
            if message.isUser {
                Spacer(minLength: 42)
                VStack(alignment: .trailing, spacing: 6) {
                    if !message.imageIds.isEmpty {
                        HStack(spacing: 6) {
                            ForEach(message.imageIds, id: \.self) { artifactID in
                                ArtifactPhotoView(store: store, nut: nut, artifactID: artifactID)
                            }
                        }
                    }
                    Text(message.text)
                        .font(.body)
                        .foregroundStyle(WalnutTheme.userBubbleText)
                        .textSelection(.enabled)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 10)
                        .background(
                            WalnutTheme.userBubble,
                            in: RoundedRectangle(cornerRadius: 18, style: .continuous)
                        )
                    if let timestamp = message.timestamp {
                        Text(timestamp.formatted(date: .omitted, time: .shortened))
                            .font(.caption2)
                            .foregroundStyle(WalnutTheme.inkMuted)
                    }
                }
            } else {
                WalnutAvatarView(appearance: nut.appearance, size: 28)
                    .frame(width: 28, height: 28)
                VStack(alignment: .leading, spacing: 4) {
                    MarkdownMessageView(text: message.text)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 10)
                        .background(
                            WalnutTheme.surface,
                            in: RoundedRectangle(cornerRadius: 18, style: .continuous)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 18, style: .continuous)
                                .stroke(WalnutTheme.border, lineWidth: 1)
                        )
                    if let timestamp = message.timestamp {
                        Text(timestamp.formatted(date: .omitted, time: .shortened))
                            .font(.caption2)
                            .foregroundStyle(WalnutTheme.inkMuted)
                    }
                }
                Spacer(minLength: 36)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(message.isUser ? "You" : nut.name): \(message.text)")
    }

    private func slashActionBar(for nut: NutRecord) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                slashChip(icon: "square.and.pencil", title: "New chat") {
                    store.setDraft("", for: nut.id)
                    Task { await store.startNewChat(for: nut) }
                }
                slashChip(icon: "photo", title: "Photo") {
                    store.setDraft("", for: nut.id)
                    isShowingPhotoPicker = true
                }
                if UIImagePickerController.isSourceTypeAvailable(.camera) {
                    slashChip(icon: "camera", title: "Camera") {
                        store.setDraft("", for: nut.id)
                        activeSheet = .camera
                    }
                }
                slashChip(icon: "square.and.arrow.up", title: "Save a copy") {
                    store.setDraft("", for: nut.id)
                    confirmExportPrivacy = true
                }
                slashChip(icon: "sparkles", title: "Brain") {
                    store.setDraft("", for: nut.id)
                    activeSheet = .about
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 6)
        }
    }

    private func slashChip(icon: String, title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: icon)
                .font(.caption.weight(.semibold))
                .foregroundStyle(WalnutTheme.ink)
                .padding(.horizontal, 11)
                .padding(.vertical, 6)
                .background(WalnutTheme.surface, in: Capsule())
                .overlay(Capsule().stroke(WalnutTheme.border, lineWidth: 1))
        }
        .buttonStyle(.plain)
    }

    private func composerBar(for nut: NutRecord) -> some View {
        let photos = store.pendingPhotos(for: nut.id)
        let hasText = !currentDraftText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        let canSend = hasText || !photos.isEmpty
        let isBusy = store.sendingNutID != nil
        let isSendingThisNut = store.sending?.belongs(to: nut) == true
        let glowing = isSendingThisNut && store.partialReply.isEmpty && !store.stopping && scenePhase == .active
        let stop = isSendingThisNut && !canSend
        let enabled = !store.stopping && (stop || (canSend && (!isBusy || (isSendingThisNut && store.queued == nil))))

        return VStack(spacing: 8) {
            if !photos.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(photos) { photo in
                            ZStack(alignment: .topTrailing) {
                                Image(uiImage: photo.image)
                                    .resizable()
                                    .scaledToFill()
                                    .frame(width: 64, height: 64)
                                    .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                                    .overlay(
                                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                                            .stroke(WalnutTheme.border, lineWidth: 1)
                                    )

                                Button {
                                    store.removePendingPhoto(photo.id, for: nut.id)
                                } label: {
                                    Image(systemName: "xmark.circle.fill")
                                        .font(.caption)
                                        .foregroundStyle(.white, WalnutTheme.ink.opacity(0.8))
                                }
                                .offset(x: 5, y: -5)
                                .accessibilityLabel("Remove photo")
                            }
                            .padding(.top, 5)
                            .padding(.trailing, 4)
                        }
                    }
                    .padding(.horizontal, 2)
                }
            }

            HStack(alignment: .bottom, spacing: 4) {
                Menu {
                    Button {
                        isShowingPhotoPicker = true
                    } label: {
                        Label("Photo Library", systemImage: "photo.on.rectangle")
                    }

                    if UIImagePickerController.isSourceTypeAvailable(.camera) {
                        Button {
                            activeSheet = .camera
                        } label: {
                            Label("Take Photo", systemImage: "camera")
                        }
                    }

                    Divider()

                    Button {
                        composerFocused = false
                        Task {
                            await store.startNewChat(for: nut)
                        }
                    } label: {
                        Label("New chat", systemImage: "square.and.pencil")
                    }

                    Button {
                        activeSheet = .about
                    } label: {
                        Label("About \(nut.name)", systemImage: "sparkles")
                    }

                    Button {
                        confirmExportPrivacy = true
                    } label: {
                        Label("Save a copy", systemImage: "square.and.arrow.up")
                    }
                    .disabled(isPreparingExport || !nut.overview.exportReady)
                } label: {
                    Image(systemName: "plus")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(WalnutTheme.ink)
                        .frame(width: 34, height: 34)
                        .background(WalnutTheme.surfaceElevated, in: Circle())
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Actions and attachments")

                TextField("Message \(nut.name)…", text: draftBinding, axis: .vertical)
                    .font(.body)
                    .foregroundStyle(WalnutTheme.ink)
                    .lineLimit(1...5)
                    .focused($composerFocused)
                    .padding(.vertical, 10)
                    .frame(minHeight: 44)

                Button {
                    if stop {
                        store.stopReply()
                    } else if store.hasAPIKey {
                        sendCurrentDraft(for: nut)
                    } else {
                        activeSheet = .settings
                    }
                } label: {
                    Image(systemName: stop ? "stop.fill" : (isSendingThisNut ? "arrow.up.to.line" : "arrow.up"))
                        .font(stop ? .footnote : .body.weight(.bold))
                        .foregroundStyle(enabled ? WalnutTheme.userBubbleText : WalnutTheme.inkMuted)
                        .frame(width: 34, height: 34)
                        .background(enabled ? WalnutTheme.accent : WalnutTheme.surfaceElevated, in: Circle())
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(!enabled)
                .accessibilityLabel(stop ? "Stop reply" : (isSendingThisNut ? "Queue message" : "Send to \(nut.name)"))
            }
            .background(WalnutTheme.surface, in: RoundedRectangle(cornerRadius: 22, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 22, style: .continuous)
                    .stroke(composerFocused ? WalnutTheme.accent.opacity(0.65) : WalnutTheme.border, lineWidth: 1)
            )
            .overlay {
                if glowing {
                    ComposerGlow(usingSkill: store.activity == "Running a skill…")
                        .transition(.opacity)
                }
            }
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.32), value: glowing)
        }
        .padding(.horizontal, 16)
        .padding(.top, 6)
        .padding(.bottom, 10)
        .background(WalnutTheme.canvas.opacity(0.96))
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
                .font(.footnote.weight(.medium))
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
        .background(background, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    }

    private var emptyFallbackView: some View {
        VStack(spacing: 16) {
            WalnutCreatureView(
                appearance: NutAppearance.from(seed: "000100000100"),
                mood: .resting,
                size: 160
            )
            Text("No Nuts found")
                .font(.system(.title3, design: .rounded).weight(.bold))
                .foregroundStyle(WalnutTheme.ink)
            if let error = store.errorMessage {
                Text(error)
                    .font(.footnote)
                    .foregroundStyle(WalnutTheme.inkMuted)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 28)
            }
            Button {
                activeSheet = .hatch
            } label: {
                Text("Hatch a Nut")
                    .font(.system(.headline, design: .rounded))
                    .foregroundStyle(WalnutTheme.userBubbleText)
                    .padding(.horizontal, 24)
                    .padding(.vertical, 12)
                    .background(WalnutTheme.accent, in: Capsule())
            }
        }
        .padding()
    }

    private func switchNut(step: Int) {
        withAnimation(reduceMotion ? nil : .spring(response: 0.32, dampingFraction: 0.78)) {
            store.switchRelative(step: step)
        }
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
    }

    private func sendCurrentDraft(for nut: NutRecord) {
        guard let message = store.captureDraft(for: nut) else { return }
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

private struct ArtifactPhotoView: View {
    @ObservedObject var store: NutStore
    let nut: NutRecord
    let artifactID: Int64

    @State private var image: UIImage?

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image)
                    .resizable()
                    .scaledToFill()
                    .frame(width: 140, height: 140)
                    .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .overlay(
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .stroke(WalnutTheme.border, lineWidth: 1)
                    )
            } else {
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .fill(WalnutTheme.surfaceElevated)
                    .frame(width: 140, height: 140)
                    .overlay(ProgressView().tint(WalnutTheme.accent))
            }
        }
        .task(id: "\(nut.id):\(artifactID)") {
            image = await store.loadArtifactImage(for: nut, artifactID: artifactID)
        }
    }
}

private struct MarkdownMessageView: View {
    let text: String

    private enum Block: Identifiable {
        case heading(id: Int, level: Int, text: String)
        case paragraph(id: Int, text: String)

        var id: Int {
            switch self {
            case .heading(let id, _, _): return id
            case .paragraph(let id, _): return id
            }
        }
    }

    private var blocks: [Block] {
        var result: [Block] = []
        var buffer: [String] = []
        var nextID = 0

        func flushParagraph() {
            guard !buffer.isEmpty else { return }
            result.append(.paragraph(id: nextID, text: buffer.joined(separator: "\n")))
            nextID += 1
            buffer.removeAll()
        }

        for rawLine in text.split(separator: "\n", omittingEmptySubsequences: false) {
            let line = String(rawLine)
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty {
                flushParagraph()
                continue
            }
            if trimmed.hasPrefix("### ") {
                flushParagraph()
                result.append(.heading(id: nextID, level: 3, text: String(trimmed.dropFirst(4))))
                nextID += 1
            } else if trimmed.hasPrefix("## ") {
                flushParagraph()
                result.append(.heading(id: nextID, level: 2, text: String(trimmed.dropFirst(3))))
                nextID += 1
            } else if trimmed.hasPrefix("# ") {
                flushParagraph()
                result.append(.heading(id: nextID, level: 1, text: String(trimmed.dropFirst(2))))
                nextID += 1
            } else if trimmed.hasPrefix("- ") {
                buffer.append("• " + trimmed.dropFirst(2))
            } else if trimmed.hasPrefix("* ") {
                buffer.append("• " + trimmed.dropFirst(2))
            } else {
                buffer.append(line)
            }
        }
        flushParagraph()
        return result
    }

    private func inlineText(_ source: String) -> Text {
        if let attributed = try? AttributedString(
            markdown: source,
            options: AttributedString.MarkdownParsingOptions(
                interpretedSyntax: .inlineOnlyPreservingWhitespace
            )
        ) {
            return Text(attributed)
        }
        return Text(source)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(blocks) { block in
                switch block {
                case .heading(_, let level, let content):
                    inlineText(content)
                        .font(
                            level <= 2
                                ? .system(.headline, design: .rounded).weight(.bold)
                                : .system(.subheadline, design: .rounded).weight(.semibold)
                        )
                        .foregroundStyle(WalnutTheme.ink)
                        .padding(.top, 2)
                case .paragraph(_, let content):
                    inlineText(content)
                        .font(.body)
                        .foregroundStyle(WalnutTheme.ink)
                }
            }
        }
        .textSelection(.enabled)
    }
}

private struct ChatScrollObserverModifier: ViewModifier {
    let onEdgeChange: (ChatScrollEdgeState) -> Void
    let onUserScrollActivity: (Bool) -> Void

    @ViewBuilder
    func body(content: Content) -> some View {
        if #available(iOS 18.0, *) {
            content
                .onScrollGeometryChange(for: ChatScrollEdgeState.self) { geo in
                    guard geo.containerSize.height > 0 else {
                        return ChatScrollEdgeState(
                            isAwayFromBottom: false,
                            isPulledPastTop: false,
                            isScrolledDown: false
                        )
                    }
                    let distanceFromBottom = geo.contentSize.height - geo.visibleRect.maxY
                    return ChatScrollEdgeState(
                        isAwayFromBottom: distanceFromBottom > 100,
                        isPulledPastTop: geo.visibleRect.minY < -24,
                        isScrolledDown: geo.visibleRect.minY > 44
                    )
                } action: { _, newState in
                    onEdgeChange(newState)
                }
                .onScrollPhaseChange { _, newPhase in
                    let active = newPhase == .tracking || newPhase == .interacting || newPhase == .decelerating
                    onUserScrollActivity(active)
                }
        } else {
            content
        }
    }
}

private struct NutSwipeAccessibilityModifier: ViewModifier {
    let enabled: Bool
    let onPrevious: () -> Void
    let onNext: () -> Void

    @ViewBuilder
    func body(content: Content) -> some View {
        if enabled {
            content
                .accessibilityAction(named: "Previous Nut", onPrevious)
                .accessibilityAction(named: "Next Nut", onNext)
        } else {
            content
        }
    }
}
