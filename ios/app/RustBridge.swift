import Foundation

struct ReplyPhoto: Codable, Identifiable, Equatable, Sendable {
    let id: Int64
    let label: String
}

struct ReplyCalculator: Codable, Equatable, Sendable {
    let skill: String
    let value: Int64
    let description: String
}

struct ReplyLayout: Codable, Equatable, Sendable {
    let photos: [ReplyPhoto]
    let checklists: [Int]
    let calculator: ReplyCalculator?
}

struct CalculatorRow: Identifiable, Equatable, Sendable {
    let id: Int
    let name: String
    let amount: String

    static let units: Set<String> = ["g", "kg", "ml", "l", "tsp", "tbsp", "cup", "cups", "cm", "mm", "in", "oz", "lb", "min"]

    init(id: Int, column: String, value: String) {
        var words = column.split(whereSeparator: { $0 == "_" || $0 == " " }).map(String.init)
        var amount = value
        if words.count > 1, let unit = words.last, Self.units.contains(unit.lowercased()) {
            words.removeLast()
            amount += " \(unit)"
        }
        self.id = id
        self.name = words.joined(separator: " ").sentenceCased
        self.amount = amount
    }
}

struct NutMessage: Decodable, Identifiable, Equatable, Sendable {
    let id: Int64
    let role: String
    let text: String
    let at: Int64
    let imageIds: [Int64]
    let layout: ReplyLayout?
    let view: NutView?

    enum CodingKeys: String, CodingKey {
        case id
        case role
        case text
        case at
        case imageIds = "image_ids"
        case layout
        case view
    }

    init(id: Int64, role: String, text: String, at: Int64, imageIds: [Int64] = [], layout: ReplyLayout? = nil, view: NutView? = nil) {
        self.id = id
        self.role = role
        self.text = text
        self.at = at
        self.imageIds = imageIds
        self.layout = layout
        self.view = view
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(Int64.self, forKey: .id)
        role = try c.decode(String.self, forKey: .role)
        text = try c.decode(String.self, forKey: .text)
        at = try c.decode(Int64.self, forKey: .at)
        imageIds = (try? c.decodeIfPresent([Int64].self, forKey: .imageIds)) ?? []
        layout = try? c.decodeIfPresent(ReplyLayout.self, forKey: .layout)
        view = try? c.decodeIfPresent(NutView.self, forKey: .view)
    }

    var isUser: Bool {
        role == "user"
    }

    var timestamp: Date? {
        at > 0 ? Date(timeIntervalSince1970: TimeInterval(at)) : nil
    }
}

struct NutCollection: Codable, Identifiable, Equatable, Sendable {
    let name: String
    let rows: Int64

    var id: String { name }

    var displayName: String {
        name.replacingOccurrences(of: "_", with: " ")
            .replacingOccurrences(of: "-", with: " ")
    }
}

struct NutSession: Codable, Identifiable, Hashable, Sendable {
    let id: String
    let title: String
    let messages: Int64
    let updatedAt: Int64

    enum CodingKeys: String, CodingKey {
        case id
        case title
        case messages
        case updatedAt = "updated_at"
    }

    var updatedDate: Date? {
        updatedAt > 0 ? Date(timeIntervalSince1970: TimeInterval(updatedAt)) : nil
    }
}

struct NutOverview: Decodable, Equatable, Sendable {
    let id: String
    let name: String
    let format: Int64
    let schema: Int64
    let born: Int64
    let appearance: String
    let bytes: Int64
    let conversations: Int64
    let customSkills: Int64
    let files: Int64
    let exportReady: Bool
    let model: String
    let effort: String
    let activeSession: String
    let memories: [String]
    let skillNames: [String]
    let collections: [NutCollection]
    let sessions: [NutSession]
    let messages: [NutMessage]
    let unfinished: Bool
    let pendingQuestion: Bool

    enum CodingKeys: String, CodingKey {
        case id
        case name
        case format
        case schema
        case born
        case appearance
        case bytes
        case conversations
        case customSkills = "custom_skills"
        case files
        case exportReady = "export_ready"
        case model
        case effort
        case activeSession = "active_session"
        case memories
        case skillNames = "skill_names"
        case collections
        case sessions
        case messages
        case unfinished
        case pendingQuestion = "pending_question"
    }

    var bornDate: Date {
        Date(timeIntervalSince1970: TimeInterval(born))
    }
}

enum BrainAlias {
    struct Profile {
        let name: String
        let tagline: String
        let icon: String
    }

    static func modelProfile(for id: String) -> Profile {
        let lower = id.lowercased()
        if lower.contains("luna") || lower.contains("nano") {
            return Profile(name: "Zippy", tagline: "Quick wit, light on its feet", icon: "bolt.fill")
        }
        if lower.contains("mini") {
            return Profile(name: "Breezy", tagline: "Snappy everyday helper", icon: "wind")
        }
        if lower.contains("terra") {
            return Profile(name: "Steady", tagline: "Grounded, brisk, reliable", icon: "leaf.fill")
        }
        if lower.contains("sol") {
            return Profile(name: "Bright", tagline: "Sharp everyday brain", icon: "sun.max.fill")
        }
        if lower.contains("astra") || lower.contains("pro") {
            return Profile(name: "Galaxy", tagline: "Heavy lifter, big thoughts", icon: "sparkles")
        }
        return Profile(name: id, tagline: "Custom model", icon: "cpu")
    }

    static func effortTagline(for effort: String) -> String {
        switch effort.lowercased() {
        case "medium": return "Thinks twice before answering"
        case "high": return "Takes its time for deep mulling"
        default: return "Fast and light"
        }
    }
}

enum RustBridgeError: LocalizedError, Sendable {
    case failure(String)

    var errorDescription: String? {
        switch self {
        case .failure(let message):
            return message
        }
    }
}

final class ChatProgress: @unchecked Sendable {
    let handle = walnut_progress_new()!
    deinit { walnut_progress_free(handle) }

    func stop() { walnut_progress_stop(handle) }

    var text: String { RustBridge.takeString(walnut_progress_text(handle)) ?? "" }
    var photos: [ReplyPhoto] {
        let json = RustBridge.takeString(walnut_progress_photos(handle)) ?? ""
        return (try? JSONDecoder().decode([ReplyPhoto].self, from: Data(json.utf8))) ?? []
    }
    var activity: String { RustBridge.takeString(walnut_progress_activity(handle)) ?? "" }
}

enum RustBridge {
    fileprivate static func takeString(_ pointer: UnsafeMutablePointer<CChar>?) -> String? {
        guard let pointer else {
            return nil
        }
        defer { walnut_string_free(pointer) }
        return String(cString: pointer)
    }

    static func hatch(path: String) throws {
        var errorPointer: UnsafeMutablePointer<CChar>?
        let status = path.withCString { cPath in
            walnut_hatch(cPath, &errorPointer)
        }
        let message = takeString(errorPointer)
        if status != 0 {
            throw RustBridgeError.failure(message ?? "Could not hatch Nut (code \(status)).")
        }
    }

    static func inspect(path: String, session: String? = nil) throws -> NutOverview {
        var jsonPointer: UnsafeMutablePointer<CChar>?
        var errorPointer: UnsafeMutablePointer<CChar>?
        let status: Int32 = path.withCString { cPath in
            if let session, !session.isEmpty {
                return session.withCString { cSession in
                    walnut_inspect_session_json(cPath, cSession, &jsonPointer, &errorPointer)
                }
            }
            return walnut_inspect_json(cPath, &jsonPointer, &errorPointer)
        }
        let jsonString = takeString(jsonPointer)
        let errorMessage = takeString(errorPointer)
        if status != 0 {
            throw RustBridgeError.failure(errorMessage ?? "Could not inspect Nut (code \(status)).")
        }
        guard let jsonString, let data = jsonString.data(using: .utf8) else {
            throw RustBridgeError.failure("Empty response while inspecting Nut.")
        }
        do {
            return try JSONDecoder().decode(NutOverview.self, from: data)
        } catch {
            throw RustBridgeError.failure("Could not decode Nut details: \(error.localizedDescription)")
        }
    }

    static func export(sourcePath: String, targetPath: String, share: Bool = false) throws {
        var errorPointer: UnsafeMutablePointer<CChar>?
        let status = sourcePath.withCString { cSource in
            targetPath.withCString { cTarget in
                share ? walnut_share(cSource, cTarget, &errorPointer) : walnut_export(cSource, cTarget, &errorPointer)
            }
        }
        let message = takeString(errorPointer)
        if status != 0 {
            throw RustBridgeError.failure(message ?? "Could not export Nut (code \(status)).")
        }
    }

    static func edit(path: String, _ op: String, _ values: [String: String] = [:]) throws {
        let data = try JSONEncoder().encode(values.merging(["op": op]) { $1 })
        var errorPointer: UnsafeMutablePointer<CChar>?
        let status = path.withCString { cPath in
            String(decoding: data, as: UTF8.self).withCString { walnut_edit(cPath, $0, &errorPointer) }
        }
        let message = takeString(errorPointer)
        if status != 0 {
            throw RustBridgeError.failure(message?.sentenceCased ?? "Could not change this Nut (code \(status)).")
        }
    }

    static func chat(
        path: String,
        session: String? = nil,
        message: String,
        apiKey: String,
        progress: ChatProgress,
        imagePaths: [String] = []
    ) throws -> String {
        var replyPointer: UnsafeMutablePointer<CChar>?
        var errorPointer: UnsafeMutablePointer<CChar>?
        let imagesJSON: String?
        if imagePaths.isEmpty {
            imagesJSON = nil
        } else {
            let encoded = try JSONEncoder().encode(imagePaths)
            imagesJSON = String(data: encoded, encoding: .utf8)
        }
        let status: Int32 = path.withCString { cPath in
            message.withCString { cMessage in
                apiKey.withCString { cKey in
                    let callWithSession: (UnsafePointer<CChar>?) -> Int32 = { cSession in
                        if let imagesJSON {
                            return imagesJSON.withCString { cImages in
                                walnut_chat_live(progress.handle, cPath, cSession, cMessage, cKey, cImages, &replyPointer, &errorPointer)
                            }
                        }
                        return walnut_chat_live(progress.handle, cPath, cSession, cMessage, cKey, nil, &replyPointer, &errorPointer)
                    }
                    if let session, !session.isEmpty {
                        return session.withCString { callWithSession($0) }
                    }
                    return callWithSession(nil)
                }
            }
        }
        let reply = takeString(replyPointer)
        let errorMessage = takeString(errorPointer)
        if status != 0 {
            throw RustBridgeError.failure(errorMessage ?? "Chat request failed (code \(status)).")
        }
        return reply ?? ""
    }

    static func setSettings(path: String, model: String?, effort: String?) throws {
        var errorPointer: UnsafeMutablePointer<CChar>?
        let status: Int32 = path.withCString { cPath in
            let withEffort: (UnsafePointer<CChar>?) -> Int32 = { cModel in
                if let effort, !effort.isEmpty {
                    return effort.withCString { cEffort in
                        walnut_set_settings(cPath, cModel, cEffort, &errorPointer)
                    }
                }
                return walnut_set_settings(cPath, cModel, nil, &errorPointer)
            }
            if let model, !model.isEmpty {
                return model.withCString { withEffort($0) }
            }
            return withEffort(nil)
        }
        let errorMessage = takeString(errorPointer)
        if status != 0 {
            throw RustBridgeError.failure(errorMessage ?? "Could not save Nut settings (code \(status)).")
        }
    }

    static func fetchModels(apiKey: String) throws -> [String] {
        var jsonPointer: UnsafeMutablePointer<CChar>?
        var errorPointer: UnsafeMutablePointer<CChar>?
        let status = apiKey.withCString { cKey in
            walnut_fetch_models_json(cKey, &jsonPointer, &errorPointer)
        }
        let jsonString = takeString(jsonPointer)
        let errorMessage = takeString(errorPointer)
        if status != 0 {
            throw RustBridgeError.failure(errorMessage ?? "Could not fetch models (code \(status)).")
        }
        guard let jsonString, let data = jsonString.data(using: .utf8) else {
            throw RustBridgeError.failure("Empty model list.")
        }
        return try JSONDecoder().decode([String].self, from: data)
    }

    static func calculate(path: String, skill: String, value: Int64) throws -> [CalculatorRow] {
        var jsonPointer: UnsafeMutablePointer<CChar>?
        var errorPointer: UnsafeMutablePointer<CChar>?
        let status = path.withCString { cPath in
            skill.withCString { walnut_calculate(cPath, $0, value, &jsonPointer, &errorPointer) }
        }
        let json = takeString(jsonPointer)
        let message = takeString(errorPointer)
        guard status == 0, let json else {
            throw RustBridgeError.failure(message?.sentenceCased ?? "Could not calculate (code \(status)).")
        }
        return try JSONDecoder().decode([[String]].self, from: Data(json.utf8)).enumerated().compactMap { index, cell in
            cell.count == 2 ? CalculatorRow(id: index, column: cell[0], value: cell[1]) : nil
        }
    }

    static func redraw(path: String, view: Int64, values: ViewRow) throws -> String {
        let input = String(decoding: try JSONEncoder().encode(values), as: UTF8.self)
        var jsonPointer: UnsafeMutablePointer<CChar>?
        var errorPointer: UnsafeMutablePointer<CChar>?
        let status = path.withCString { cPath in
            input.withCString { walnut_redraw(cPath, view, $0, &jsonPointer, &errorPointer) }
        }
        let json = takeString(jsonPointer)
        let message = takeString(errorPointer)
        guard status == 0, let json else {
            throw RustBridgeError.failure(message?.sentenceCased ?? "Could not draw this view (code \(status)).")
        }
        return json
    }

    static func readArtifact(path: String, id: Int64) throws -> Data {
        var bytesPointer: UnsafeMutablePointer<UInt8>?
        var length: Int = 0
        var errorPointer: UnsafeMutablePointer<CChar>?
        let status = path.withCString { cPath in
            walnut_read_artifact(cPath, id, &bytesPointer, &length, &errorPointer)
        }
        let errorMessage = takeString(errorPointer)
        if status != 0 {
            throw RustBridgeError.failure(errorMessage ?? "Could not read attachment (code \(status)).")
        }
        guard let bytesPointer else {
            return Data()
        }
        defer { walnut_bytes_free(bytesPointer, length) }
        return Data(bytes: bytesPointer, count: length)
    }
}

extension String {
    var sentenceCased: String { prefix(1).uppercased() + dropFirst() }
}
