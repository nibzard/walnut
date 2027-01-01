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

struct NutPage: View {
    @ObservedObject var store: NutStore
    let nut: NutRecord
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
    @State private var followsTurn = false
    @State private var isAwayFromBottom = false
    @State private var keepsBottom = false

    private let bottomID = "chat-bottom"
    private let turnID = "chat-turn"

    private var isThinking: Bool { store.sending?.belongs(to: nut) == true }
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
                .accessibilityLabel("\(nut.name), \(mood.accessibilityDescription)")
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
        return ScrollViewReader { proxy in
            ScrollView {
                VStack(spacing: 22) {
                    LazyVStack(spacing: 22) {
                        ForEach(messages[..<start]) { message in
                            row(message)
                        }
                    }
                    turn(messages[start...])
                        .frame(
                            maxWidth: .infinity,
                            minHeight: followsTurn ? max(0, height - insets.top - insets.bottom - 24) : nil,
                            alignment: .top
                        )
                        .id(turnID)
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
            .scrollDisabled(false)
            .scrollDismissesKeyboard(.interactively)
            .onScrollGeometryChange(for: Bool.self) { geometry in
                geometry.contentSize.height + geometry.contentInsets.bottom - geometry.visibleRect.maxY > 90
            } action: { _, away in
                isAwayFromBottom = away
            }
            .onChange(of: isTyping) { _, typing in
                keepsBottom = typing && !isAwayFromBottom
            }
            .onChange(of: insets.bottom) { old, new in
                guard new > old, keepsBottom else { return }
                withAnimation(reduceMotion ? nil : .easeOut(duration: 0.25)) {
                    proxy.scrollTo(bottomID, anchor: .bottom)
                }
            }
            .onAppear {
                if isThinking { follow(proxy) }
            }
            .onChange(of: store.sending?.id) { _, _ in
                if isThinking { follow(proxy) }
            }
            .onChange(of: nut.overview.activeSession) { _, _ in
                followsTurn = false
                DispatchQueue.main.async { proxy.scrollTo(bottomID, anchor: .bottom) }
            }
            .overlay {
                EdgeFade(color: WalnutTheme.canvas, insets: insets)
            }
            .overlay(alignment: .bottom) {
                if isAwayFromBottom {
                    Button {
                        withAnimation(reduceMotion ? nil : .spring(response: 0.34, dampingFraction: 0.9)) {
                            proxy.scrollTo(bottomID, anchor: .bottom)
                        }
                    } label: {
                        Image(systemName: "arrow.down")
                            .font(.body.weight(.semibold))
                            .foregroundStyle(WalnutTheme.ink)
                            .frame(width: 44, height: 44)
                            .glassEffect(.regular.interactive(), in: .circle)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Jump to the newest message")
                    .padding(.bottom, insets.bottom + 10)
                    .transition(.opacity)
                }
            }
            .animation(.easeOut(duration: 0.18), value: isAwayFromBottom)
        }
    }

    private func follow(_ proxy: ScrollViewProxy) {
        followsTurn = true
        DispatchQueue.main.async {
            withAnimation(reduceMotion ? nil : .spring(response: 0.4, dampingFraction: 0.92)) {
                proxy.scrollTo(turnID, anchor: .top)
            }
        }
    }

    private func turnStart(in messages: [NutMessage]) -> Int {
        if let sending = store.sending, sending.belongs(to: nut) {
            let recorded = messages.last?.isUser == true && messages.last?.text == sending.displayText
            return messages.count - (recorded ? 1 : 0)
        }
        guard followsTurn else { return messages.count }
        return messages.lastIndex(where: \.isUser) ?? messages.count
    }

    private func turn(_ messages: ArraySlice<NutMessage>) -> some View {
        VStack(spacing: 22) {
            ForEach(messages) { message in
                row(message)
            }
            ForEach(failures) { failed in
                outgoing(failed)
                failureActions(failed)
            }
            if isThinking, let sending = store.sending {
                outgoing(sending)
                if !store.partialReply.isEmpty {
                    ChatTextView(text: store.partialReply)
                }
            }
        }
    }

    private func failureActions(_ failed: OutgoingMessage) -> some View {
        HStack(spacing: 4) {
            Label("Not completed", systemImage: "exclamationmark.circle")
                .foregroundStyle(WalnutTheme.caution)
            Spacer(minLength: 8)
            if store.keyState == .rejected {
                textButton("Fix key", action: onConnect)
            }
            textButton("Retry") { store.submit(failed) }
                .disabled(store.sending != nil)
            textButton("Dismiss") { store.discard(failed) }
        }
        .font(.subheadline)
    }

    private func textButton(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .fontWeight(.semibold)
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
            ChatTextView(text: message.text)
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
    }

    @ViewBuilder
    private func menu(for message: NutMessage) -> some View {
        Section(message.timestamp?.formatted(date: .abbreviated, time: .shortened) ?? "") {
            Button("Copy", systemImage: "doc.on.doc") {
                UIPasteboard.general.string = message.text
            }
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

struct HatchPage: View {
    let insets: EdgeInsets
    let height: CGFloat
    let isCurrent: Bool
    let onHatch: () -> Void

    var body: some View {
        ZStack {
            WalnutTheme.canvas
            VStack(spacing: 12) {
                WalnutCreatureView(
                    appearance: NutAppearance.preview(name: ""),
                    mood: .resting,
                    size: 180,
                    showLimbs: false,
                    animated: isCurrent
                )
                .accessibilityHidden(true)
                Text("Someone new?")
                    .font(.system(.title, design: .rounded).weight(.bold))
                    .foregroundStyle(WalnutTheme.ink)
                Text("Each Nut has its own memory and its own chats.")
                    .foregroundStyle(WalnutTheme.inkMuted)
                    .multilineTextAlignment(.center)
                    .padding(.bottom, 8)
                Button("Hatch a Nut", action: onHatch)
                    .buttonStyle(PrimaryButtonStyle())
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
