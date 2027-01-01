import Foundation
import Network
import SwiftUI
import UIKit
import UniformTypeIdentifiers

extension UTType {
    static let walnutNut = UTType(exportedAs: "fyi.aor.walnut.nut", conformingTo: .data)
}

struct NutExportDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.walnutNut] }

    let data: Data

    init(data: Data) {
        self.data = data
    }

    init(configuration: ReadConfiguration) throws {
        self.data = configuration.file.regularFileContents ?? Data()
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}

struct PendingPhoto: Identifiable {
    let id = UUID()
    let image: UIImage
    let jpegData: Data

    static func from(image: UIImage, maxDimension: CGFloat = 1600, quality: CGFloat = 0.78) -> PendingPhoto? {
        let resized = resizeIfNeeded(image, maxDimension: maxDimension)
        guard let data = resized.jpegData(compressionQuality: quality) else {
            return nil
        }
        return PendingPhoto(image: resized, jpegData: data)
    }

    static func from(data: Data) -> PendingPhoto? {
        guard let image = UIImage(data: data) else {
            return nil
        }
        return from(image: image)
    }

    private static func resizeIfNeeded(_ image: UIImage, maxDimension: CGFloat) -> UIImage {
        let size = image.size
        let longest = max(size.width, size.height)
        guard longest > maxDimension, longest > 0 else {
            return image
        }
        let scale = maxDimension / longest
        let target = CGSize(width: floor(size.width * scale), height: floor(size.height * scale))
        let format = UIGraphicsImageRendererFormat.default()
        format.scale = 1
        let renderer = UIGraphicsImageRenderer(size: target, format: format)
        return renderer.image { _ in
            image.draw(in: CGRect(origin: .zero, size: target))
        }
    }
}

struct NutRecord: Identifiable, Equatable, Sendable {
    let url: URL
    let overview: NutOverview

    var id: String { overview.id }
    var name: String { overview.name }
    var appearance: NutAppearance { NutAppearance.from(seed: overview.appearance) }
    var fileName: String { url.lastPathComponent }
}

struct OutgoingMessage: Identifiable {
    let id = UUID()
    let nut: NutRecord
    let session: String
    let text: String
    let photos: [PendingPhoto]

    var displayText: String { text.isEmpty ? "Please examine this photo." : text }

    func belongs(to record: NutRecord) -> Bool {
        nut.id == record.id && session == record.overview.activeSession
    }
}

struct IncomingNut: Identifiable {
    let url: URL
    let overview: NutOverview
    let existing: NutRecord?

    var id: URL { url }
    var name: String { overview.name }

    static func summary(_ overview: NutOverview) -> String {
        let chats = "\(overview.conversations) \(overview.conversations == 1 ? "chat" : "chats")"
        guard let last = overview.sessions.compactMap(\.updatedDate).max() else { return chats }
        return "\(chats), last used \(last.formatted(date: .abbreviated, time: .shortened))"
    }
}

enum KeyState: String {
    case unchecked
    case accepted
    case rejected
}

@MainActor
final class NutStore: ObservableObject {
    @Published private(set) var nuts: [NutRecord] = []
    @Published private(set) var activeNutID: String?
    @Published private(set) var isLoading = false
    @Published private(set) var offersDemos = false
    @Published private(set) var archivedChats: [String: Set<String>]
    @Published private(set) var tints: [String: Int] = [:]
    @Published private(set) var hasAPIKey = false
    @Published private(set) var apiKeyHint: String?
    @Published private(set) var keyState = KeyState.unchecked
    @Published private(set) var isCheckingKey = false
    @Published private(set) var isOffline = false
    @Published private(set) var availableModels: [String] = []
    @Published private(set) var preferredDefaultModel: String?
    @Published private(set) var preferredDefaultEffort: String = "low"
    @Published private(set) var isFetchingModels = false
    @Published private(set) var preparingRetry = false
    @Published private(set) var sending: OutgoingMessage?
    @Published private(set) var queued: OutgoingMessage?
    @Published private(set) var failed: [OutgoingMessage] = []
    @Published private(set) var activity = ""
    @Published private(set) var partialReply = ""
    @Published private(set) var partialPhotos: [ReplyPhoto] = []
    @Published private(set) var stopping = false
    private var progress: ChatProgress?
    var sendingNutID: String? { sending?.nut.id }
    @Published private(set) var pendingPhotosByNut: [String: [PendingPhoto]] = [:]
    @Published var errorMessage: String?
    @Published var collectionTitle: String {
        didSet {
            let trimmed = collectionTitle.trimmingCharacters(in: .whitespacesAndNewlines)
            let value = trimmed.isEmpty ? "My Nuts" : trimmed
            defaults.set(value, forKey: Keys.collectionTitle)
        }
    }

    private let fileManager: FileManager
    private let defaults: UserDefaults
    private var sessionOverrides: [String: String] = [:]
    private var artifactImageCache: [String: UIImage] = [:]
    private let network = NWPathMonitor()
    private var hasLoaded = false
    let nutsDirectory: URL

    private enum Keys {
        static let activeNutID = "walnut.activeNutID"
        static let collectionTitle = "walnut.collectionTitle"
        static let draftPrefix = "walnut.draft."
        static let tickPrefix = "walnut.tick."
        static let cachedModels = "walnut.cachedModels"
        static let keyState = "walnut.keyState"
        static let archivedChats = "walnut.archivedChats"
        static let tints = "walnut.tints"
        static let offeredDemos = "walnut.offeredDemos"
        static let defaultModel = "walnut.defaultModel"
        static let defaultEffort = "walnut.defaultEffort"
    }

    init(
        directory: URL? = nil,
        fileManager: FileManager = .default,
        defaults: UserDefaults = .standard
    ) {
        self.fileManager = fileManager
        self.defaults = defaults
        if let directory {
            self.nutsDirectory = directory
        } else {
            let base = fileManager.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
                ?? fileManager.temporaryDirectory
            self.nutsDirectory = base
                .appendingPathComponent("Walnut", isDirectory: true)
                .appendingPathComponent("Nuts", isDirectory: true)
        }
        let savedTitle = defaults.string(forKey: Keys.collectionTitle) ?? "My Nuts"
        self.collectionTitle = savedTitle.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? "My Nuts"
            : savedTitle
        self.availableModels = defaults.stringArray(forKey: Keys.cachedModels) ?? []
        self.keyState = defaults.string(forKey: Keys.keyState).flatMap(KeyState.init) ?? .unchecked
        let archives = defaults.dictionary(forKey: Keys.archivedChats) as? [String: [String]] ?? [:]
        self.archivedChats = archives.mapValues { Set($0) }
        self.tints = defaults.dictionary(forKey: Keys.tints) as? [String: Int] ?? [:]
        self.preferredDefaultModel = defaults.string(forKey: Keys.defaultModel)
        let savedEffort = defaults.string(forKey: Keys.defaultEffort) ?? "low"
        self.preferredDefaultEffort = ["low", "medium", "high"].contains(savedEffort) ? savedEffort : "low"
        if let bootstrapError = OpenAIKeychain.consumeBootstrapKeyIfPresent(fileManager: fileManager) {
            self.errorMessage = bootstrapError
        }
        refreshAPIStatus()
        network.pathUpdateHandler = { [weak self] path in
            let offline = path.status != .satisfied
            Task { @MainActor in self?.isOffline = offline }
        }
        network.start(queue: .global(qos: .utility))
    }

    var activeNut: NutRecord? {
        if let activeNutID, let found = nuts.first(where: { $0.id == activeNutID }) {
            return found
        }
        return nuts.first
    }

    var activeIndex: Int? {
        guard let active = activeNut else { return nil }
        return nuts.firstIndex(where: { $0.id == active.id })
    }

    var effectiveModels: [String] {
        availableModels.isEmpty
            ? ["gpt-6-luna", "gpt-6.1-terra", "gpt-6.2-sol", "gpt-6.3-astra"]
            : availableModels
    }

    var defaultModel: String? {
        let list = effectiveModels
        if let preferred = preferredDefaultModel, list.contains(preferred) {
            return preferred
        }
        return list[list.count / 2]
    }

    var defaultEffort: String {
        preferredDefaultEffort
    }

    func setDefaultModel(_ model: String) {
        preferredDefaultModel = model
        defaults.set(model, forKey: Keys.defaultModel)
    }

    func setDefaultEffort(_ effort: String) {
        guard ["low", "medium", "high"].contains(effort) else { return }
        preferredDefaultEffort = effort
        defaults.set(effort, forKey: Keys.defaultEffort)
    }

    func refreshAPIStatus() {
        if let key = OpenAIKeychain.loadAPIKey() {
            hasAPIKey = true
            apiKeyHint = OpenAIKeychain.maskedHint(for: key)
        } else {
            hasAPIKey = false
            apiKeyHint = nil
        }
    }

    var connectionLabel: String {
        guard hasAPIKey else { return "Not set" }
        switch keyState {
        case .unchecked: return "Key not checked"
        case .accepted: return "Connected"
        case .rejected: return "Key does not work"
        }
    }

    var isConnected: Bool { hasAPIKey && keyState == .accepted }

    private func setKeyState(_ state: KeyState) {
        keyState = state
        defaults.set(state.rawValue, forKey: Keys.keyState)
    }

    private static func isRejection(_ error: Error) -> Bool {
        error.localizedDescription.contains("(HTTP 401")
    }

    private func explain(_ error: Error) -> String {
        if Self.isRejection(error) { return "OpenAI does not accept your key. Fix the key, then retry." }
        if error is VoiceError { return error.localizedDescription }
        if isOffline { return "You are offline. Your message is saved. Tap Retry when you are back online." }
        let text = error.localizedDescription
        let lost = ["io:", "host not found", "timeout:", "Connection", "stream ended before completion"]
        return lost.contains { text.contains($0) }
            ? "The connection to OpenAI was lost. Your message is saved. Tap Retry."
            : text
    }

    private func acceptModels(_ models: [String]) {
        setKeyState(.accepted)
        guard !models.isEmpty else { return }
        availableModels = models
        defaults.set(models, forKey: Keys.cachedModels)
    }

    func connect(_ raw: String) async throws {
        let key = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        isCheckingKey = true
        defer { isCheckingKey = false }
        do {
            let models = try await Task.detached(priority: .userInitiated) {
                try RustBridge.fetchModels(apiKey: key)
            }.value
            try OpenAIKeychain.saveAPIKey(key)
            acceptModels(models)
        } catch where Self.isRejection(error) {
            throw RustBridgeError.failure("OpenAI does not accept this key. Check it and try again.")
        } catch is RustBridgeError {
            try OpenAIKeychain.saveAPIKey(key)
            setKeyState(.unchecked)
        }
        refreshAPIStatus()
    }

    func removeAPIKey() throws {
        try OpenAIKeychain.deleteAPIKey()
        setKeyState(.unchecked)
        refreshAPIStatus()
    }

    func refreshAvailableModels() async {
        guard let apiKey = OpenAIKeychain.loadAPIKey() else {
            refreshAPIStatus()
            return
        }
        guard !isFetchingModels else { return }
        isFetchingModels = true
        defer { isFetchingModels = false }
        do {
            acceptModels(try await Task.detached(priority: .utility) {
                try RustBridge.fetchModels(apiKey: apiKey)
            }.value)
        } catch where Self.isRejection(error) {
            setKeyState(.rejected)
        } catch {
            return
        }
    }

    func load() async {
        isLoading = true
        defer {
            isLoading = false
            hasLoaded = true
        }

        do {
            try ensureDirectory()
            var loaded = try await scanNuts(in: nutsDirectory)
            if loaded.isEmpty {
                let gizmoURL = nutsDirectory.appendingPathComponent("Gizmo.nut")
                let gizmoPath = gizmoURL.path
                let initialModel = defaultModel
                let initialEffort = defaultEffort
                let overview = try await Task.detached(priority: .userInitiated) {
                    try RustBridge.hatch(path: gizmoPath)
                    try? RustBridge.setSettings(path: gizmoPath, model: initialModel, effort: initialEffort)
                    return try RustBridge.inspect(path: gizmoPath)
                }.value
                loaded = [NutRecord(url: gizmoURL, overview: overview)]
                if !defaults.bool(forKey: Keys.offeredDemos), !DemoNut.all.isEmpty {
                    defaults.set(true, forKey: Keys.offeredDemos)
                    offersDemos = true
                }
            }
            assignTints(to: loaded)
            nuts = loaded
            let savedID = defaults.string(forKey: Keys.activeNutID)
            if let savedID, loaded.contains(where: { $0.id == savedID }) {
                activeNutID = savedID
            } else {
                activeNutID = loaded.first?.id
                if let activeNutID {
                    defaults.set(activeNutID, forKey: Keys.activeNutID)
                }
            }
            if hasAPIKey {
                Task {
                    await refreshAvailableModels()
                }
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func refreshNut(_ nut: NutRecord) async {
        let path = nut.url.path
        let session = sessionOverrides[nut.id]
        do {
            let overview = try await Task.detached(priority: .userInitiated) {
                try RustBridge.inspect(path: path, session: session)
            }.value
            if let index = nuts.firstIndex(where: { $0.url == nut.url }) {
                nuts[index] = NutRecord(url: nut.url, overview: overview)
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func select(_ nut: NutRecord) {
        activeNutID = nut.id
        defaults.set(nut.id, forKey: Keys.activeNutID)
    }

    func switchRelative(step: Int) {
        guard let current = activeIndex, nuts.indices.contains(current + step) else { return }
        select(nuts[current + step])
    }

    func tint(for nut: NutRecord) -> NutTint {
        NutTint.all[tints[nut.id] ?? nut.appearance.tintIndex]
    }

    private func assignTints(to records: [NutRecord]) {
        let count = NutTint.all.count
        var next: [String: Int] = [:]
        for record in records {
            if let kept = tints[record.id], (0..<count).contains(kept) { next[record.id] = kept }
        }
        for record in records where next[record.id] == nil {
            let first = record.appearance.tintIndex
            let order = (0..<count).map { (first + $0) % count }
            next[record.id] = order.first { !next.values.contains($0) } ?? first
        }
        tints = next
        defaults.set(next, forKey: Keys.tints)
    }

    func startNewChat(for nut: NutRecord) async {
        let fresh = "pocket-\(UUID().uuidString.prefix(8).lowercased())"
        sessionOverrides[nut.id] = fresh
        await refreshNut(nut)
    }

    func openSession(_ sessionID: String, for nut: NutRecord) async {
        sessionOverrides[nut.id] = sessionID
        await refreshNut(nut)
    }

    func edit(_ nut: NutRecord, _ op: String, _ values: [String: String]) async throws {
        let path = nut.url.path
        try await Task.detached(priority: .userInitiated) {
            try RustBridge.edit(path: path, op, values)
        }.value
        await refreshNut(nut)
    }

    func setArchived(_ archived: Bool, chat: String, for nut: NutRecord) {
        var ids = archivedChats[nut.id] ?? []
        if archived {
            ids.insert(chat)
        } else {
            ids.remove(chat)
        }
        saveArchive(ids, for: nut)
    }

    private func saveArchive(_ ids: Set<String>, for nut: NutRecord) {
        archivedChats[nut.id] = ids.isEmpty ? nil : ids
        defaults.set(archivedChats.mapValues { Array($0) }, forKey: Keys.archivedChats)
    }

    func deleteChat(_ session: NutSession, of nut: NutRecord) async throws {
        if (sessionOverrides[nut.id] ?? nut.overview.activeSession) == session.id {
            sessionOverrides[nut.id] = nil
        }
        failed.removeAll { $0.nut.id == nut.id && $0.session == session.id }
        try await edit(nut, "delete_chat", ["chat": session.id])
        setArchived(false, chat: session.id, for: nut)
        artifactImageCache = artifactImageCache.filter { !$0.key.hasPrefix("\(nut.id):") }
    }

    func retryFromHistory(_ message: NutMessage, in nut: NutRecord, text: String? = nil) async {
        guard sending == nil, !preparingRetry else { return }
        preparingRetry = true
        defer { preparingRetry = false }
        let source = nut.overview.activeSession
        let target = "pocket-\(UUID().uuidString.lowercased())"
        let path = nut.url.path
        do {
            let overview = try await Task.detached(priority: .userInitiated) {
                var values = ["chat": source, "message": String(message.id), "target": target]
                values["text"] = text
                try RustBridge.edit(path: path, "retry_message", values)
                return try RustBridge.inspect(path: path, session: target)
            }.value
            guard let index = nuts.firstIndex(where: { $0.id == nut.id }),
                  (sessionOverrides[nut.id] ?? nuts[index].overview.activeSession) == source,
                  let request = overview.messages.last, request.isUser else { return }
            sessionOverrides[nut.id] = target
            let branch = NutRecord(url: nut.url, overview: overview)
            nuts[index] = branch
            submit(OutgoingMessage(nut: branch, session: target, text: request.text, photos: []))
        } catch {
            report(error)
        }
    }

    func retry(_ message: NutMessage, in nut: NutRecord) {
        submit(OutgoingMessage(nut: nut, session: nut.overview.activeSession, text: message.text, photos: []))
    }

    func endTurn(in nut: NutRecord) async {
        do {
            try await edit(nut, "end_turn", ["chat": nut.overview.activeSession])
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func updateSettings(for nut: NutRecord, model: String?, effort: String?) async {
        let path = nut.url.path
        let session = sessionOverrides[nut.id]
        do {
            let overview = try await Task.detached(priority: .userInitiated) {
                try RustBridge.setSettings(path: path, model: model, effort: effort)
                return try RustBridge.inspect(path: path, session: session)
            }.value
            if let index = nuts.firstIndex(where: { $0.url == nut.url }) {
                nuts[index] = NutRecord(url: nut.url, overview: overview)
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func pendingPhotos(for nutID: String) -> [PendingPhoto] {
        pendingPhotosByNut[nutID] ?? []
    }

    func addPendingPhoto(_ photo: PendingPhoto, for nutID: String) {
        var list = pendingPhotosByNut[nutID] ?? []
        if list.count < 4 {
            list.append(photo)
            pendingPhotosByNut[nutID] = list
        }
    }

    func removePendingPhoto(_ photoID: UUID, for nutID: String) {
        var list = pendingPhotosByNut[nutID] ?? []
        list.removeAll { $0.id == photoID }
        pendingPhotosByNut[nutID] = list.isEmpty ? nil : list
    }

    func clearPendingPhotos(for nutID: String) {
        pendingPhotosByNut[nutID] = nil
    }

    static func tickKey(nut: String, message: Int64) -> String {
        "\(Keys.tickPrefix)\(nut).\(message)"
    }

    func loadedArtifactImage(for nut: NutRecord, artifactID: Int64) -> UIImage? {
        artifactImageCache["\(nut.id):\(artifactID)"]
    }

    func loadArtifactImage(for nut: NutRecord, artifactID: Int64) async -> UIImage? {
        let cacheKey = "\(nut.id):\(artifactID)"
        if let cached = artifactImageCache[cacheKey] {
            return cached
        }
        let path = nut.url.path
        let data: Data? = try? await Task.detached(priority: .utility) {
            try RustBridge.readArtifact(path: path, id: artifactID)
        }.value
        guard let data, let image = UIImage(data: data) else {
            return nil
        }
        artifactImageCache[cacheKey] = image
        return image
    }

    func captureDraft(for nut: NutRecord) -> OutgoingMessage? {
        guard !preparingRetry, (sessionOverrides[nut.id] ?? nut.overview.activeSession) == nut.overview.activeSession else { return nil }
        let message = OutgoingMessage(nut: nut, session: nut.overview.activeSession,
            text: draft(for: nut.id).trimmingCharacters(in: .whitespacesAndNewlines), photos: pendingPhotos(for: nut.id))
        guard !message.text.isEmpty || !message.photos.isEmpty,
              sending == nil || (sending?.belongs(to: nut) == true && queued == nil && !stopping) else { return nil }
        setDraft("", for: nut.id)
        clearPendingPhotos(for: nut.id)
        return message
    }

    func submit(_ message: OutgoingMessage) {
        if sending != nil {
            guard queued == nil, !stopping, sending?.session == message.session,
                  sendingNutID == message.nut.id else { return }
            queued = message
            return
        }
        failed.removeAll { $0.id == message.id }
        errorMessage = nil
        sending = message
        let live = ChatProgress()
        progress = live
        Task { await deliver(message, live: live) }
    }

    func say(_ text: String, to nut: NutRecord) {
        guard sending == nil else { return }
        submit(OutgoingMessage(nut: nut, session: nut.overview.activeSession, text: text, photos: []))
    }

    func stopReply() {
        stopping = true
        progress?.stop()
    }

    func discard(_ message: OutgoingMessage) {
        failed.removeAll { $0.id == message.id }
        if queued?.id == message.id { queued = nil }
    }

    private func deliver(_ message: OutgoingMessage, live: ChatProgress) async {
        let nut = message.nut
        let session = message.session
        let path = nut.url.path
        let text = message.text
        let photos = message.photos.map(\.jpegData)
        let key = OpenAIKeychain.loadAPIKey() ?? ""
        let poll = Task {
            while !Task.isCancelled {
                let label = live.activity
                if activity != label { activity = label }
                let value = live.text
                if partialReply != value { partialReply = value }
                let shown = live.photos
                if partialPhotos != shown { partialPhotos = shown }
                try? await Task.sleep(nanoseconds: 65_000_000)
            }
        }
        let result = await Task.detached(priority: .userInitiated) {
            let directory = FileManager.default.temporaryDirectory
                .appendingPathComponent("walnut-photos-\(UUID().uuidString)", isDirectory: true)
            defer { if !photos.isEmpty { try? FileManager.default.removeItem(at: directory) } }
            if !photos.isEmpty {
                try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            }
            let paths = try photos.enumerated().map { index, bytes in
                let url = directory.appendingPathComponent("photo-\(index + 1).jpg")
                try bytes.write(to: url, options: [.atomic])
                return url.path
            }
            return try RustBridge.chat(path: path, session: session, message: text, apiKey: key,
                                       progress: live, imagePaths: paths)
        }.result
        let refreshed = try? await Task.detached(priority: .userInitiated) {
            try RustBridge.inspect(path: path, session: session)
        }.value
        poll.cancel()
        if let refreshed, let index = nuts.firstIndex(where: { $0.id == nut.id }),
           (sessionOverrides[nut.id] ?? nuts[index].overview.activeSession) == session {
            nuts[index] = NutRecord(url: nut.url, overview: refreshed)
        }
        let next = queued
        let wasStopped = stopping
        queued = nil
        sending = nil
        progress = nil
        stopping = false
        partialReply = ""
        partialPhotos = []
        activity = ""
        switch result {
        case .success(let reply):
            if let next {
                if wasStopped || refreshed?.pendingQuestion != false || reply == "Turn paused waiting for approval or input." {
                    failed.append(next)
                } else {
                    submit(next)
                }
            }
        case .failure(let error):
            if refreshed?.unfinished != true { failed.append(message) }
            if let next { failed.append(next) }
            report(error, visibly: activeNutID == nut.id)
        }
    }

    func report(_ error: Error, visibly: Bool = true) {
        if Self.isRejection(error) { setKeyState(.rejected) }
        guard visibly else { return }
        errorMessage = explain(error)
    }

    func validateNewName(_ raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            return "Give your Nut a name."
        }
        if trimmed.count > 36 {
            return "Use 36 characters or fewer."
        }
        let forbidden = CharacterSet(charactersIn: "/\\:*?\"<>|.")
        if trimmed.rangeOfCharacter(from: forbidden) != nil {
            return "Avoid slashes, dots, or special file characters."
        }
        let lower = trimmed.lowercased()
        if hasNut(named: lower) {
            return "You already have a Nut named \(trimmed)."
        }
        return nil
    }

    func hasNut(named name: String) -> Bool {
        nuts.contains { $0.name.lowercased() == name.lowercased() }
    }

    func add(_ demos: [DemoNut]) async throws {
        try ensureDirectory()
        let model = defaultModel
        let effort = defaultEffort
        var first: NutRecord?
        for demo in demos where !hasNut(named: demo.name) {
            guard let file = demo.file else { continue }
            let staged = nutsDirectory.appendingPathComponent(".incoming-\(UUID().uuidString).nut")
            defer { discard(staged) }
            try await Task.detached(priority: .userInitiated) {
                try FileManager.default.copyItem(at: file, to: staged)
                try RustBridge.edit(path: staged.path, "separate", ["name": demo.name])
                try RustBridge.edit(path: staged.path, "set_appearance", ["value": demo.appearance])
                try? RustBridge.setSettings(path: staged.path, model: model, effort: effort)
            }.value
            let target = freeFile(named: demo.name)
            try fileManager.moveItem(at: staged, to: target)
            let record = NutRecord(url: target, overview: try RustBridge.inspect(path: target.path))
            add(record)
            first = first ?? record
        }
        if let first { select(first) }
    }

    private func freeFile(named name: String) -> URL {
        (1...).lazy
            .map { self.nutsDirectory.appendingPathComponent($0 == 1 ? "\(name).nut" : "\(name) \($0).nut") }
            .first { !self.fileManager.fileExists(atPath: $0.path) }!
    }

    func hatch(named rawName: String, appearance: String) async throws -> NutRecord {
        if let problem = validateNewName(rawName) {
            throw RustBridgeError.failure(problem)
        }
        let name = rawName.trimmingCharacters(in: .whitespacesAndNewlines)
        try ensureDirectory()
        let fileURL = nutsDirectory.appendingPathComponent("\(name).nut")
        let path = fileURL.path
        let initialModel = defaultModel
        let initialEffort = defaultEffort
        let overview = try await Task.detached(priority: .userInitiated) {
            try RustBridge.hatch(path: path)
            try? RustBridge.edit(path: path, "set_appearance", ["value": appearance])
            try? RustBridge.setSettings(path: path, model: initialModel, effort: initialEffort)
            return try RustBridge.inspect(path: path)
        }.value
        let record = NutRecord(url: fileURL, overview: overview)
        add(record)
        return record
    }

    private func add(_ record: NutRecord) {
        assignTints(to: nuts + [record])
        nuts.append(record)
        nuts.sort { lhs, rhs in
            if lhs.overview.born != rhs.overview.born {
                return lhs.overview.born < rhs.overview.born
            }
            return lhs.name.localizedCaseInsensitiveCompare(rhs.name) == .orderedAscending
        }
        select(record)
    }

    func read(file: URL) async throws -> IncomingNut {
        while !hasLoaded { try await Task.sleep(for: .milliseconds(50)) }
        let copy = fileManager.temporaryDirectory.appendingPathComponent("incoming-\(UUID().uuidString).nut")
        do {
            let overview = try await Task.detached(priority: .userInitiated) {
                let scoped = file.startAccessingSecurityScopedResource()
                defer { if scoped { file.stopAccessingSecurityScopedResource() } }
                var coordination: NSError?
                var copying: Error?
                NSFileCoordinator().coordinate(readingItemAt: file, error: &coordination) { url in
                    do { try FileManager.default.copyItem(at: url, to: copy) } catch { copying = error }
                }
                if let problem = coordination ?? copying { throw problem }
                return try RustBridge.inspect(path: copy.path)
            }.value
            return IncomingNut(url: copy, overview: overview, existing: nuts.first { $0.id == overview.id })
        } catch let error as RustBridgeError {
            discard(copy)
            let text = error.localizedDescription
            throw text.contains("not a database") || text.contains("expected a")
                ? RustBridgeError.failure("\(file.lastPathComponent) is not a Nut.")
                : error
        }
    }

    func discard(_ file: URL) {
        for suffix in ["", "-wal", "-shm"] {
            try? fileManager.removeItem(at: URL(fileURLWithPath: file.path + suffix))
        }
    }

    func open(_ incoming: IncomingNut, replacing old: NutRecord? = nil) async throws {
        defer { discard(incoming.url) }
        if let old, sendingNutID == old.id {
            throw RustBridgeError.failure("Wait for \(old.name) to finish replying first.")
        }
        let asCopy = incoming.existing != nil && old == nil
        let taken = Set(nuts.map { $0.name.lowercased() })
        let base = String(incoming.name.map { "/\\:.".contains($0) ? "-" : $0 })
        let name = asCopy
            ? (2...).lazy.map { "\(base) \($0)" }.first { !taken.contains($0.lowercased()) } ?? base
            : base
        let staged = nutsDirectory.appendingPathComponent(".incoming-\(UUID().uuidString).nut")
        defer { discard(staged) }
        let source = incoming.url.path
        do {
            try await Task.detached(priority: .userInitiated) {
                try RustBridge.export(sourcePath: source, targetPath: staged.path)
                if asCopy { try RustBridge.edit(path: staged.path, "separate", ["name": name]) }
            }.value
        } catch where error.localizedDescription.contains("pending work") {
            throw RustBridgeError.failure("\(incoming.name) has unfinished work or an active schedule. Finish it where the file comes from, then try again.")
        }
        let target: URL
        if let old {
            target = old.url
            for suffix in ["-wal", "-shm"] {
                try? fileManager.removeItem(at: URL(fileURLWithPath: old.url.path + suffix))
            }
            _ = try fileManager.replaceItemAt(old.url, withItemAt: staged)
            sessionOverrides[old.id] = nil
            failed.removeAll { $0.nut.id == old.id }
            artifactImageCache = artifactImageCache.filter { !$0.key.hasPrefix("\(old.id):") }
            nuts.removeAll { $0.id == old.id }
        } else {
            target = freeFile(named: name)
            try fileManager.moveItem(at: staged, to: target)
        }
        add(NutRecord(url: target, overview: try RustBridge.inspect(path: target.path)))
    }

    func compost(_ nut: NutRecord) throws {
        guard sendingNutID != nut.id else {
            throw RustBridgeError.failure("Wait for \(nut.name) to finish replying first.")
        }
        for suffix in ["", "-wal", "-shm"] {
            let candidate = URL(fileURLWithPath: nut.url.path + suffix)
            if fileManager.fileExists(atPath: candidate.path) {
                try fileManager.removeItem(at: candidate)
            }
        }
        saveArchive([], for: nut)
        setDraft("", for: nut.id)
        for key in defaults.dictionaryRepresentation().keys where key.hasPrefix("\(Keys.tickPrefix)\(nut.id).") {
            defaults.removeObject(forKey: key)
        }
        clearPendingPhotos(for: nut.id)
        failed.removeAll { $0.nut.id == nut.id }
        sessionOverrides.removeValue(forKey: nut.id)
        artifactImageCache = artifactImageCache.filter { !$0.key.hasPrefix("\(nut.id):") }
        nuts.removeAll { $0.id == nut.id }
        assignTints(to: nuts)
        if activeNutID == nut.id {
            activeNutID = nuts.first?.id
            if let activeNutID {
                defaults.set(activeNutID, forKey: Keys.activeNutID)
            } else {
                defaults.removeObject(forKey: Keys.activeNutID)
            }
        }
    }

    func prepareExport(for nut: NutRecord) async throws -> (NutExportDocument, String) {
        let sourcePath = nut.url.path
        let tempDir = fileManager.temporaryDirectory
            .appendingPathComponent("walnut-export-\(UUID().uuidString)", isDirectory: true)
        try fileManager.createDirectory(at: tempDir, withIntermediateDirectories: true)
        let targetURL = tempDir.appendingPathComponent("\(nut.name).nut")
        let targetPath = targetURL.path

        defer {
            try? fileManager.removeItem(at: tempDir)
        }

        let data: Data = try await Task.detached(priority: .userInitiated) {
            try RustBridge.export(sourcePath: sourcePath, targetPath: targetPath, share: true)
            return try Data(contentsOf: targetURL)
        }.value

        return (NutExportDocument(data: data), "\(nut.name).nut")
    }

    func draft(for nutID: String) -> String {
        defaults.string(forKey: Keys.draftPrefix + nutID) ?? ""
    }

    func setDraft(_ text: String, for nutID: String) {
        if text.isEmpty {
            defaults.removeObject(forKey: Keys.draftPrefix + nutID)
        } else {
            defaults.set(text, forKey: Keys.draftPrefix + nutID)
        }
        objectWillChange.send()
    }

    func hasDraft(for nutID: String) -> Bool {
        !draft(for: nutID).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private func ensureDirectory() throws {
        if !fileManager.fileExists(atPath: nutsDirectory.path) {
            try fileManager.createDirectory(at: nutsDirectory, withIntermediateDirectories: true)
        }
    }

    private func scanNuts(in directory: URL) async throws -> [NutRecord] {
        let items = try fileManager.contentsOfDirectory(
            at: directory,
            includingPropertiesForKeys: [.isRegularFileKey],
            options: [.skipsHiddenFiles]
        )
        let nutURLs = items.filter { $0.pathExtension.lowercased() == "nut" }
        return await Task.detached(priority: .userInitiated) {
            var records: [NutRecord] = []
            for url in nutURLs {
                if let overview = try? RustBridge.inspect(path: url.path) {
                    records.append(NutRecord(url: url, overview: overview))
                }
            }
            records.sort { lhs, rhs in
                if lhs.overview.born != rhs.overview.born {
                    return lhs.overview.born < rhs.overview.born
                }
                return lhs.name.localizedCaseInsensitiveCompare(rhs.name) == .orderedAscending
            }
            return records
        }.value
    }

    func runSelfVerification() async {
        let docs = fileManager.urls(for: .documentDirectory, in: .userDomainMask).first
            ?? fileManager.temporaryDirectory
        let markerURL = docs.appendingPathComponent("verify.result")
        var lines: [String] = []

        do {
            try fileManager.createDirectory(at: docs, withIntermediateDirectories: true)
            let sandboxDir = docs.appendingPathComponent("verify-nuts-\(UUID().uuidString)", isDirectory: true)
            try fileManager.createDirectory(at: sandboxDir, withIntermediateDirectories: true)
            defer {
                try? fileManager.removeItem(at: sandboxDir)
            }
            let suiteName = "fyi.aor.walnut.verify.\(UUID().uuidString)"
            guard let verifyDefaults = UserDefaults(suiteName: suiteName) else {
                throw RustBridgeError.failure("Could not create verification defaults.")
            }
            defer {
                verifyDefaults.removePersistentDomain(forName: suiteName)
            }

            let store = NutStore(directory: sandboxDir, fileManager: fileManager, defaults: verifyDefaults)
            await store.load()

            guard let gizmo = store.activeNut, gizmo.name == "Gizmo" else {
                throw RustBridgeError.failure("Auto-hatch did not create Gizmo.nut.")
            }
            guard gizmo.overview.format == 1, !gizmo.overview.appearance.isEmpty else {
                throw RustBridgeError.failure("Gizmo.nut has invalid format or appearance.")
            }
            lines.append("auto_hatch Gizmo id=\(gizmo.id) schema=\(gizmo.overview.schema) effort=\(gizmo.overview.effort)")

            let preparation = DraftPreparation()
            let input = DraftInput(path: gizmo.url.path, session: gizmo.overview.activeSession,
                                   text: "Remember how I sort bakery receipts", photos: [])
            let before = try Data(contentsOf: gizmo.url)
            let prepared = await preparation.prepare(input)
            let reused = await preparation.prepare(input)
            let cleared = await preparation.prepare(nil)
            guard prepared, reused, !cleared, await preparation.warmCount == 1,
                  try Data(contentsOf: gizmo.url) == before else {
                throw RustBridgeError.failure("Draft preparation failed the read-only or cooldown check.")
            }
            #if ECOGPT
            guard await preparation.modelLoaded else {
                throw RustBridgeError.failure("Could not load the bundled predictor.")
            }
            #endif
            lines.append("draft_preparation read_only=true cooldown=true")
            store.setDraft("Remember how I sort bakery receipts", for: gizmo.id)
            let hazel = try await store.hatch(named: "Hazel", appearance: NutAppearance.randomSeed())
            guard hazel.name == "Hazel", hazel.id != gizmo.id else {
                throw RustBridgeError.failure("Hazel.nut did not hatch with a distinct identity.")
            }
            guard store.tint(for: gizmo) != store.tint(for: hazel) else {
                throw RustBridgeError.failure("Two Nuts got the same color.")
            }
            lines.append("hatch Hazel id=\(hazel.id)")

            store.setDraft("Track Friday groceries", for: hazel.id)
            store.select(gizmo)
            guard store.activeNut?.id == gizmo.id else {
                throw RustBridgeError.failure("Switching back to Gizmo failed.")
            }
            guard store.draft(for: gizmo.id) == "Remember how I sort bakery receipts",
                  store.draft(for: hazel.id) == "Track Friday groceries" else {
                throw RustBridgeError.failure("Per-Nut drafts did not stay isolated.")
            }
            lines.append("switch_and_drafts isolated=true")

            let reloaded = NutStore(directory: sandboxDir, fileManager: fileManager, defaults: verifyDefaults)
            await reloaded.load()
            guard reloaded.nuts.count == 2,
                  reloaded.activeNut?.id == gizmo.id,
                  reloaded.draft(for: gizmo.id) == "Remember how I sort bakery receipts" else {
                throw RustBridgeError.failure("Persistence across reload failed.")
            }
            lines.append("reload_persistence count=\(reloaded.nuts.count) active=\(reloaded.activeNut?.name ?? "")")

            let unavailable = NutRecord(url: sandboxDir, overview: gizmo.overview)
            guard let first = store.captureDraft(for: unavailable) else {
                throw RustBridgeError.failure("Could not capture the first draft.")
            }
            store.submit(first)
            guard store.sending?.id == first.id, !store.hasDraft(for: gizmo.id) else {
                throw RustBridgeError.failure("Send did not clear the composer immediately.")
            }
            store.setDraft("Second message", for: gizmo.id)
            guard let second = store.captureDraft(for: unavailable) else {
                throw RustBridgeError.failure("Could not capture the second draft.")
            }
            store.submit(second)
            store.setDraft("Keep this follow-up", for: gizmo.id)
            guard store.queued?.id == second.id, store.captureDraft(for: gizmo) == nil else {
                throw RustBridgeError.failure("Queue did not protect the next draft.")
            }
            for _ in 0..<500 where store.sending != nil {
                try await Task.sleep(nanoseconds: 10_000_000)
            }
            guard store.failed.map(\.id) == [first.id, second.id], store.sending == nil,
                  store.queued == nil, store.draft(for: gizmo.id) == "Keep this follow-up" else {
                throw RustBridgeError.failure("Delivery failure lost a message or changed the next draft.")
            }
            lines.append("send cleared=true queued=true failure_preserved=true follow_up=true")

            let exportURL = docs.appendingPathComponent("verify-export-Gizmo.nut")
            if fileManager.fileExists(atPath: exportURL.path) {
                try fileManager.removeItem(at: exportURL)
            }
            let src = gizmo.url.path
            let dst = exportURL.path
            let exported = try await Task.detached(priority: .userInitiated) {
                try RustBridge.export(sourcePath: src, targetPath: dst)
                return try RustBridge.inspect(path: dst)
            }.value
            guard exported.id == gizmo.id,
                  exported.name == gizmo.name,
                  exported.format == gizmo.overview.format,
                  exported.schema == gizmo.overview.schema,
                  exported.appearance == gizmo.overview.appearance else {
                throw RustBridgeError.failure("Exported Nut identity did not match source.")
            }
            lines.append("export Gizmo copy=\(exportURL.lastPathComponent) bytes=\(exported.bytes)")

            guard let liveGizmo = activeNut else {
                throw RustBridgeError.failure("Primary app store has no active Nut.")
            }
            lines.append("live_nut name=\(liveGizmo.name) path=\(liveGizmo.fileName)")
            lines.append("ok")
        } catch {
            lines.append("error \(error.localizedDescription)")
        }

        let report = lines.joined(separator: "\n") + "\n"
        try? report.write(to: markerURL, atomically: true, encoding: .utf8)
    }
}
