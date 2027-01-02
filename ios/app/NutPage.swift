import SwiftUI
import UIKit

private struct EdgeFade: View {
    let color: Color
    let insets: EdgeInsets

    var body: some View {
        VStack(spacing: 0) {
            fade(from: .top).frame(height: insets.top + 14)
            Spacer(minLength: 0)
            fade(from: .bottom).frame(height: insets.bottom + 14)
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private func fade(from edge: UnitPoint) -> some View {
        LinearGradient(
            stops: [.init(color: color, location: edge == .top ? 0.72 : 0.5), .init(color: color.opacity(0), location: 1)],
            startPoint: edge,
            endPoint: edge == .top ? .bottom : .top
        )
    }
}

private struct ScrollState: Equatable {
    let isAway: Bool
    let offset: CGFloat
    let contentHeight: CGFloat
    let bottomInset: CGFloat
    let fits: Bool

    func movedUp(from old: ScrollState) -> Bool {
        old.offset - offset > max(0, old.contentHeight - contentHeight) + 1
    }
}

struct NutPage: View {
    @ObservedObject var store: NutStore
    let opened: NutRecord
    let insets: EdgeInsets
    let height: CGFloat
    let isCurrent: Bool
    let isTyping: Bool
    let mood: CreatureMood
    let bounceCount: Int
    let onPet: () -> Void
    let onConnect: () -> Void
    let onPhoto: () -> Void
    let onDraft: (String) -> Void
    let onDismissKeyboard: () -> Void

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var follows = true
    @State private var isAwayFromBottom = false
    @State private var isDragging = false
    @State private var isJumping = false
    @State private var isStopping = false
    @State private var hasNewReply = false
    @State private var isCoasting = false
    @State private var jumpTask: Task<Void, Never>?
    @State private var fits = true
    @State private var turnHeight: CGFloat = 0
    @State private var selecting: NutMessage?
    @State private var editing: NutMessage?

    private let bottomID = "chat-bottom"
    private let turnID = "chat-turn"

    private var nut: NutRecord { store.nuts.first { $0.id == opened.id } ?? opened }
    private var isThinking: Bool { store.sending?.belongs(to: nut) == true }
    private var showsJump: Bool { isAwayFromBottom && !isJumping && !follows }
    private var failures: [OutgoingMessage] { store.failed.filter { $0.belongs(to: nut) } }

    static func isEmpty(_ nut: NutRecord, in store: NutStore) -> Bool {
        nut.overview.messages.isEmpty && store.sending?.belongs(to: nut) != true
            && !store.failed.contains { $0.belongs(to: nut) }
    }

    var body: some View {
        let empty = Self.isEmpty(nut, in: store)
        ZStack {
            (empty ? store.tint(for: nut).wash : WalnutTheme.canvas)
            if empty {
                emptyChat
                    .transition(reduceMotion ? .opacity : .scale(scale: 0.3, anchor: .top).combined(with: .opacity))
            } else {
                transcript
            }
        }
        .animation(reduceMotion ? .easeInOut(duration: 0.2) : .spring(response: 0.42, dampingFraction: 0.9), value: empty)
        .sheet(item: $editing) { message in
            MessageEditor(message: message) { text in
                editing = nil
                Task { await store.retryFromHistory(message, in: nut, text: text) }
            }
        }
        .sheet(item: $selecting) { message in
            NavigationStack {
                TextEditor(text: .constant(message.text))
                    .scrollContentBackground(.hidden)
                    .padding(.horizontal, 14)
                    .background(WalnutTheme.canvas)
                    .navigationTitle("Select text")
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar {
                        ToolbarItem(placement: .topBarTrailing) {
                            Button("Done", systemImage: "xmark") { selecting = nil }
                        }
                    }
            }
            .tint(WalnutTheme.ink)
        }
    }

    private var emptyChat: some View {
        ScrollView {
            VStack(spacing: 12) {
                WalnutCreatureView(
                    appearance: nut.appearance,
                    mood: mood,
                    size: isTyping ? 150 : 210,
                    animated: isCurrent,
                    bounceCount: isCurrent ? bounceCount : 0
                )
                .contentShape(Rectangle())
                .onTapGesture(perform: onPet)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("\(nut.name), \(nut.appearance.kind.name.lowercased()), \(mood.accessibilityDescription)")
                .accessibilityAddTraits(.isButton)
                .accessibilityAction(.default, onPet)

                Text(store.hasAPIKey ? "What are we working on?" : "\(nut.name) needs a brain")
                    .font(.system(.title, design: .rounded).weight(.bold))
                    .foregroundStyle(WalnutTheme.ink)
                    .multilineTextAlignment(.center)
                    .padding(.top, 8)

                if isTyping {
                    EmptyView()
                } else if store.hasAPIKey {
                    suggestion("Remember something for me") { onDraft("Remember that ") }
                    suggestion("Look at a photo", action: onPhoto)
                    suggestion("Start a list") { onDraft("Start a list of ") }
                } else {
                    Text("Add your OpenAI key to chat. Everything \(nut.name) learns stays on this iPhone.")
                        .foregroundStyle(WalnutTheme.inkMuted)
                        .multilineTextAlignment(.center)
                        .padding(.bottom, 8)
                    Button("Connect AI", action: onConnect)
                        .buttonStyle(PrimaryButtonStyle())
                }
            }
            .padding(.horizontal, 24)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, minHeight: max(0, height - insets.top - insets.bottom))
            .contentShape(Rectangle())
            .onTapGesture(perform: onDismissKeyboard)
            .animation(reduceMotion ? nil : .easeOut(duration: 0.25), value: isTyping)
        }
        .contentMargins(.top, insets.top, for: .scrollContent)
        .contentMargins(.bottom, insets.bottom, for: .scrollContent)
        .scrollEdgeEffectHidden(true, for: .all)
        .scrollDisabled(false)
        .scrollBounceBehavior(isTyping ? .always : .basedOnSize)
        .scrollDismissesKeyboard(.immediately)
    }

    private func suggestion(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .foregroundStyle(WalnutTheme.ink)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 20)
                .padding(.vertical, 11)
                .frame(minHeight: 48)
                .background(WalnutTheme.pill, in: Capsule())
        }
        .buttonStyle(.plain)
    }

    private var transcript: some View {
        let messages = nut.overview.messages
        let start = turnStart(in: messages)
        let room = height - insets.top - insets.bottom
        return ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(spacing: 22) {
                    ForEach(messages[..<start]) { message in
                        row(message)
                    }
                    turn(messages[start...])
                        .id(turnID)
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { turnHeight = $0 }
                    Color.clear.frame(height: 1).id(bottomID)
                }
                .padding(.horizontal, 18)
                .padding(.top, 12)
            }
            .contentMargins(.top, insets.top, for: .scrollContent)
            .contentMargins(.bottom, insets.bottom + 8, for: .scrollContent)
            .contentMargins(.top, insets.top, for: .scrollIndicators)
            .contentMargins(.bottom, insets.bottom, for: .scrollIndicators)
            .defaultScrollAnchor(.bottom, for: .initialOffset)
            .scrollEdgeEffectHidden(true, for: .all)
            .scrollIndicators(.visible)
            .scrollIndicatorsFlash(trigger: isCurrent)
            .scrollDisabled(isStopping)
            .scrollDismissesKeyboard(.interactively)
            .onScrollGeometryChange(for: ScrollState.self) { geometry in
                ScrollState(
                    isAway: geometry.contentSize.height + geometry.contentInsets.bottom - geometry.visibleRect.maxY > 90,
                    offset: geometry.contentOffset.y.rounded(),
                    contentHeight: geometry.contentSize.height,
                    bottomInset: geometry.contentInsets.bottom,
                    fits: geometry.contentSize.height + geometry.contentInsets.top + geometry.contentInsets.bottom <= geometry.visibleRect.height
                )
            } action: { old, new in
                if fits != new.fits { fits = new.fits }
                if isAwayFromBottom != new.isAway { isAwayFromBottom = new.isAway }
                if !new.isAway, hasNewReply { hasNewReply = false }
                if follows, !isJumping, new.isAway, new.movedUp(from: old) { follows = false }
                let keyboardMoved = old.bottomInset != new.bottomInset
                guard !isDragging, keyboardMoved && !old.isAway || follows && (keyboardMoved || old.contentHeight != new.contentHeight) else { return }
                if isThinking, turnHeight > room, new.contentHeight > old.contentHeight {
                    follows = false
                    proxy.scrollTo(turnID, anchor: .top)
                } else if !isJumping, !new.fits {
                    proxy.scrollTo(bottomID, anchor: .bottom)
                }
            }
            .onScrollPhaseChange { _, phase in
                isCoasting = phase == .decelerating
                if phase == .interacting { isJumping = false }
                if phase == .idle {
                    if isDragging { follows = !isAwayFromBottom && (isThinking || messages.last?.view == nil) }
                    isDragging = false
                } else if phase != .tracking, !isJumping {
                    isDragging = true
                }
            }
            .onChange(of: isAwayFromBottom) { _, isAway in
                guard isAway else { return }
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(300))
                    if isAwayFromBottom, follows, !isJumping, !isDragging { jump(proxy) }
                }
            }
            .onChange(of: messages.last?.id) { _, _ in
                if messages.last?.isUser == false, showsJump { hasNewReply = true }
                if messages.last?.view != nil, follows || isJumping { showView(proxy, room: room) }
            }
            .onChange(of: store.sending?.id) { _, _ in
                if isThinking { jump(proxy) }
            }
            .onChange(of: store.partialPhotos) { _, photos in
                if isThinking, !photos.isEmpty, follows || isJumping { jump(proxy) }
            }
            .onAppear {
                follows = true
                isJumping = false
                isStopping = false
                isCoasting = false
                isAwayFromBottom = false
            }
            .overlay {
                EdgeFade(color: WalnutTheme.canvas, insets: insets)
            }
            .overlay(alignment: .bottom) {
                if showsJump {
                    Button {
                        UIImpactFeedbackGenerator(style: .light).impactOccurred()
                        jump(proxy)
                    } label: {
                        Image(systemName: "arrow.down")
                            .font(.body.weight(.semibold))
                            .foregroundStyle(WalnutTheme.ink)
                            .frame(width: 44, height: 44)
                            .glassEffect(.regular.interactive(), in: .circle)
                            .contentShape(Circle())
                            .overlay(alignment: .topTrailing) {
                                if hasNewReply {
                                    Circle()
                                        .fill(store.tint(for: nut).fill)
                                        .stroke(WalnutTheme.canvas, lineWidth: 2)
                                        .frame(width: 13, height: 13)
                                }
                            }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Jump to the newest message")
                    .accessibilityValue(hasNewReply ? "New reply" : "")
                    .padding(.bottom, insets.bottom + 10)
                    .transition(.opacity)
                }
            }
            .animation(.easeOut(duration: 0.18), value: showsJump)
        }
        .id(nut.overview.activeSession)
    }

    private func showView(_ proxy: ScrollViewProxy, room: CGFloat) {
        jumpTask?.cancel()
        isJumping = false
        isStopping = false
        jumpTask = Task { @MainActor in
            for _ in 0..<3 {
                try? await Task.sleep(for: .milliseconds(40))
                guard !Task.isCancelled, !isDragging else { return }
                follows = false
                if turnHeight > room {
                    proxy.scrollTo(turnID, anchor: .top)
                } else {
                    scrollToBottom(proxy)
                }
            }
        }
    }

    private func scrollToBottom(_ proxy: ScrollViewProxy) {
        if !fits { proxy.scrollTo(bottomID, anchor: .bottom) }
    }

    private func jump(_ proxy: ScrollViewProxy) {
        jumpTask?.cancel()
        follows = true
        isDragging = false
        isJumping = true
        isStopping = true
        jumpTask = Task { @MainActor in
            for step in 0..<20 where step == 0 || isCoasting {
                try? await Task.sleep(for: .milliseconds(20))
            }
            guard !Task.isCancelled else { return }
            isStopping = false
            withAnimation(reduceMotion ? nil : .spring(response: 0.34, dampingFraction: 0.9)) {
                scrollToBottom(proxy)
            }
            try? await Task.sleep(for: .milliseconds(reduceMotion ? 20 : 450))
            for step in 0..<60 where isJumping && !Task.isCancelled && (step < 3 || isCoasting || isAwayFromBottom) {
                scrollToBottom(proxy)
                try? await Task.sleep(for: .milliseconds(30))
            }
            guard !Task.isCancelled else { return }
            isJumping = false
        }
    }

    private func turnStart(in messages: [NutMessage]) -> Int {
        if let sending = store.sending, sending.belongs(to: nut), messages.last?.text != sending.displayText {
            return messages.count
        }
        return messages.lastIndex(where: \.isUser) ?? messages.count
    }

    private func turn(_ messages: ArraySlice<NutMessage>) -> some View {
        VStack(spacing: 22) {
            ForEach(messages) { message in
                row(message)
            }
            if nut.overview.unfinished, !isThinking, let last = messages.last(where: \.isUser) {
                failureActions(retry: { store.retry(last, in: nut) }, dismiss: { Task { await store.endTurn(in: nut) } })
            }
            ForEach(failures) { failed in
                outgoing(failed)
                failureActions(retry: { store.submit(failed) }, dismiss: { store.discard(failed) })
            }
            if isThinking, let sending = store.sending {
                outgoing(sending)
                if !store.partialPhotos.isEmpty || !store.partialReply.isEmpty {
                    VStack(alignment: .leading, spacing: 14) {
                        if !store.partialPhotos.isEmpty {
                            ReplyPhotosView(store: store, nut: nut, photos: store.partialPhotos)
                        }
                        if !store.partialReply.isEmpty {
                            ChatTextView(text: store.partialReply)
                        }
                    }
                }
            }
        }
    }

    private func failureActions(retry: @escaping () -> Void, dismiss: @escaping () -> Void) -> some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 4) {
                failureLabel
                Spacer(minLength: 8)
                failureButtons(retry: retry, dismiss: dismiss)
            }
            VStack(alignment: .leading, spacing: 4) {
                failureLabel
                HStack(spacing: 4) { failureButtons(retry: retry, dismiss: dismiss) }
            }
            VStack(alignment: .leading, spacing: 4) {
                failureLabel
                failureButtons(retry: retry, dismiss: dismiss)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .font(.subheadline)
    }

    private var failureLabel: some View {
        Label("Not completed", systemImage: "exclamationmark.circle")
            .foregroundStyle(WalnutTheme.caution)
            .fixedSize()
    }

    @ViewBuilder
    private func failureButtons(retry: @escaping () -> Void, dismiss: @escaping () -> Void) -> some View {
        if store.keyState == .rejected {
            textButton("Fix key", action: onConnect)
        }
        textButton("Retry", action: retry)
            .disabled(store.sending != nil)
        textButton("Dismiss", action: dismiss)
    }

    private func textButton(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .fontWeight(.semibold)
                .fixedSize()
                .foregroundStyle(WalnutTheme.ink)
                .padding(.horizontal, 8)
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    @ViewBuilder
    private func outgoing(_ message: OutgoingMessage) -> some View {
        let last = nut.overview.messages.last
        if last?.isUser != true || last?.text != message.displayText {
            userRow(text: message.displayText) {
                ForEach(message.photos) { photo in
                    Image(uiImage: photo.image)
                        .resizable()
                        .scaledToFill()
                        .frame(width: 140, height: 140)
                        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
                }
            }
        }
    }

    @ViewBuilder
    private func row(_ message: NutMessage) -> some View {
        if message.isUser {
            userRow(text: message.text) {
                ForEach(message.imageIds, id: \.self) { artifactID in
                    ArtifactPhotoView(store: store, nut: nut, artifactID: artifactID)
                }
            }
            .contextMenu { menu(for: message) }
        } else {
            VStack(alignment: .leading, spacing: 14) {
                if let photos = message.layout?.photos, !photos.isEmpty {
                    ReplyPhotosView(store: store, nut: nut, photos: photos)
                }
                if !message.text.isEmpty {
                    ChatTextView(
                        text: message.text,
                        checklists: message.layout?.checklists ?? [],
                        tickKey: NutStore.tickKey(nut: nut.id, message: message.id)
                    )
                    .contentShape(Rectangle())
                    .contextMenu {
                        menu(for: message)
                    } preview: {
                        Text(message.text)
                            .lineLimit(8)
                            .padding(18)
                            .frame(width: 320, alignment: .leading)
                    }
                }
                if let calculator = message.layout?.calculator {
                    CalculatorView(path: nut.url.path, message: message.id, calculator: calculator)
                }
                if let view = message.view {
                    ReplyView(store: store, nut: nut, view: view, canSay: store.sending == nil && store.hasAPIKey) {
                        store.say($0, to: nut)
                    }
                    .id(view.id)
                }
            }
        }
    }

    @ViewBuilder
    private func menu(for message: NutMessage) -> some View {
        Section(message.timestamp?.formatted(date: .abbreviated, time: .shortened) ?? "") {
            Button("Copy", systemImage: "doc.on.doc") {
                UIPasteboard.general.string = message.text
            }
            if message.isUser {
                Button("Edit message", systemImage: "pencil") {
                    guard store.hasAPIKey else {
                        onConnect()
                        return
                    }
                    editing = message
                }
                .disabled(store.sending != nil || store.preparingRetry)
            }
            Button("Retry message", systemImage: "arrow.clockwise") {
                guard store.hasAPIKey else {
                    onConnect()
                    return
                }
                Task { await store.retryFromHistory(message, in: nut) }
            }
            .disabled(store.sending != nil || store.preparingRetry)
            .accessibilityHint("Resend this request in a new chat. Keep the original chat.")
            Button("Select text", systemImage: "text.cursor") { selecting = message }
            if !message.isUser {
                ShareLink(item: message.text)
                Button("Make this a skill", systemImage: "wand.and.stars") {
                    onDraft("Save how you did this as a skill. Always ")
                }
            }
        }
    }

    private func userRow(text: String, @ViewBuilder photos: () -> some View) -> some View {
        VStack(alignment: .trailing, spacing: 6) {
            ScrollView(.horizontal) {
                HStack(spacing: 6, content: photos)
            }
            .scrollIndicators(.hidden)
            .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
            .defaultScrollAnchor(.trailing)
            .fixedSize(horizontal: false, vertical: true)
            Text(text)
                .foregroundStyle(WalnutTheme.onTint)
                .padding(.horizontal, 15)
                .padding(.vertical, 10)
                .background(store.tint(for: nut).fill, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
                .accessibilityLabel("You: \(text)")
        }
        .padding(.leading, 56)
        .frame(maxWidth: .infinity, alignment: .trailing)
    }
}

private struct MessageEditor: View {
    let message: NutMessage
    let send: (String) -> Void

    @Environment(\.dismiss) private var dismiss
    @FocusState private var focused: Bool
    @State private var draft = ""

    var body: some View {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        NavigationStack {
            VStack(alignment: .leading, spacing: 12) {
                TextEditor(text: $draft)
                    .focused($focused)
                    .accessibilityIdentifier("edit-message")
                    .scrollContentBackground(.hidden)
                    .foregroundStyle(WalnutTheme.ink)
                if !message.imageIds.isEmpty {
                    Label("Attached photos stay with this message.", systemImage: "photo")
                }
                Text("Send to continue in a new chat. The original chat stays in your history.")
                    .font(.footnote)
                    .foregroundStyle(WalnutTheme.inkMuted)
            }
            .padding()
            .background(WalnutTheme.canvas)
            .navigationTitle("Edit message")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Send") { send(text) }
                        .disabled(text.isEmpty || text == message.text)
                }
            }
            .onAppear {
                draft = message.text
                focused = true
            }
        }
        .tint(WalnutTheme.ink)
    }
}

struct NutMosaic: View {
    @ObservedObject var store: NutStore
    let insets: EdgeInsets
    let hatch: () -> Void
    let select: (NutRecord) -> Void

    var body: some View {
        ScrollView {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 104), spacing: 10)], spacing: 10) {
                ForEach(store.nuts) { nut in
                    let selected = nut.id == store.activeNutID
                    let tint = store.tint(for: nut)
                    Button {
                        select(nut)
                    } label: {
                        VStack(spacing: 0) {
                            WalnutCreatureView(
                                appearance: nut.appearance, mood: selected ? .happy : .ready,
                                size: 96, animated: false
                            )
                            Text(nut.name)
                                .font(.system(.subheadline, design: .rounded).bold())
                                .foregroundStyle(WalnutTheme.ink)
                                .lineLimit(2, reservesSpace: true)
                                .multilineTextAlignment(.center)
                                .padding(.horizontal, 6)
                        }
                        .padding(.vertical, 8)
                        .frame(maxWidth: .infinity)
                        .background(tint.wash, in: RoundedRectangle(cornerRadius: 24))
                        .overlay {
                            if selected {
                                RoundedRectangle(cornerRadius: 24).strokeBorder(tint.fill, lineWidth: 2)
                            }
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Open \(nut.name)")
                    .accessibilityAddTraits(selected ? .isSelected : [])
                }
                Button(action: hatch) {
                    VStack(spacing: 0) {
                        Image(systemName: "plus")
                            .font(.system(size: 32, weight: .medium))
                            .frame(width: 96, height: 96)
                        Text("New Nut")
                            .font(.system(.subheadline, design: .rounded).bold())
                            .lineLimit(2, reservesSpace: true)
                            .padding(.horizontal, 6)
                    }
                    .foregroundStyle(WalnutTheme.inkMuted)
                    .padding(.vertical, 8)
                    .frame(maxWidth: .infinity)
                    .contentShape(RoundedRectangle(cornerRadius: 24))
                    .overlay {
                        RoundedRectangle(cornerRadius: 24)
                            .strokeBorder(WalnutTheme.inkMuted.opacity(0.5), style: StrokeStyle(lineWidth: 1.5, dash: [6, 5]))
                    }
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("mosaic-hatch")
            }
            .padding(16)
            .padding(.top, insets.top)
            .padding(.bottom, insets.bottom)
        }
        .background(WalnutTheme.canvas)
    }
}

struct HatchPage: View {
    let insets: EdgeInsets
    let height: CGFloat
    let isCurrent: Bool
    let onHatch: () -> Void
    let onDemos: () -> Void
    let onOpenFile: () -> Void

    var body: some View {
        ZStack {
            WalnutTheme.canvas
            VStack(spacing: 12) {
                HatchCreature(
                    appearance: NutAppearance.preview(name: ""),
                    restingMood: .resting,
                    size: 180,
                    showLimbs: false,
                    isCurrent: isCurrent
                )
                Text("Someone new?")
                    .font(.system(.title, design: .rounded).weight(.bold))
                    .foregroundStyle(WalnutTheme.ink)
                Text("Each Nut has its own memory and its own chats.")
                    .foregroundStyle(WalnutTheme.inkMuted)
                    .multilineTextAlignment(.center)
                    .padding(.bottom, 8)
                Button("Hatch a Nut", action: onHatch)
                    .buttonStyle(PrimaryButtonStyle())
                if !DemoNut.all.isEmpty {
                    Button("Add a demo Nut", action: onDemos)
                        .font(.headline)
                        .foregroundStyle(WalnutTheme.ink)
                        .frame(minHeight: 44)
                        .buttonStyle(.plain)
                }
                Button("Open a Nut from a file", action: onOpenFile)
                    .font(.headline)
                    .foregroundStyle(WalnutTheme.ink)
                    .frame(minHeight: 44)
                    .buttonStyle(.plain)
            }
            .padding(.horizontal, 40)
            .padding(.top, insets.top)
            .padding(.bottom, insets.bottom)
        }
    }
}

private struct ArtifactPhotoView: View {
    @ObservedObject var store: NutStore
    let nut: NutRecord
    let artifactID: Int64

    @State private var image: UIImage?

    var body: some View {
        ZStack {
            if let image {
                Image(uiImage: image)
                    .resizable()
                    .scaledToFill()
            } else {
                WalnutTheme.surfaceElevated
                ProgressView()
            }
        }
        .frame(width: 140, height: 140)
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        .accessibilityLabel("Photo")
        .task(id: "\(nut.id):\(artifactID)") {
            image = await store.loadArtifactImage(for: nut, artifactID: artifactID)
        }
    }
}
