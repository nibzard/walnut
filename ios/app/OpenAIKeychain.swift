import Foundation
import Security

enum OpenAIKeychain {
    private static let service = "fyi.aor.walnut.openai"
    private static let account = "api_key"
    private static let bootstrapFileName = ".openai-bootstrap-key"
    private static let fallbackFileName = ".host-openai-key"

    private static var fallbackURL: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        return base
            .appendingPathComponent("Walnut", isDirectory: true)
            .appendingPathComponent(fallbackFileName)
    }

    static func loadAPIKey() -> String? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne
        ]
        var result: AnyObject?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecSuccess,
           let data = result as? Data,
           let key = String(data: data, encoding: .utf8)
        {
            let trimmed = key.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty {
                return trimmed
            }
        }
        if let raw = try? String(contentsOf: fallbackURL, encoding: .utf8) {
            let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty {
                return trimmed
            }
        }
        return nil
    }

    static func saveAPIKey(_ raw: String) throws {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw RustBridgeError.failure("Enter an OpenAI API key.")
        }
        guard let data = trimmed.data(using: .utf8) else {
            throw RustBridgeError.failure("Invalid API key text.")
        }
        let baseQuery: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account
        ]
        let attributes: [String: Any] = [
            kSecValueData as String: data,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        ]
        let updateStatus = SecItemUpdate(baseQuery as CFDictionary, attributes as CFDictionary)
        if updateStatus == errSecSuccess {
            try? FileManager.default.removeItem(at: fallbackURL)
            return
        }
        if updateStatus == errSecItemNotFound {
            var addQuery = baseQuery
            addQuery[kSecValueData as String] = data
            addQuery[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            let addStatus = SecItemAdd(addQuery as CFDictionary, nil)
            if addStatus == errSecSuccess {
                try? FileManager.default.removeItem(at: fallbackURL)
                return
            }
            if addStatus == errSecMissingEntitlement {
                try saveFallbackKey(data)
                return
            }
            throw RustBridgeError.failure("Could not save OpenAI key to Keychain (status \(addStatus)).")
        }
        if updateStatus == errSecMissingEntitlement {
            try saveFallbackKey(data)
            return
        }
        throw RustBridgeError.failure("Could not update OpenAI key in Keychain (status \(updateStatus)).")
    }

    static func deleteAPIKey() throws {
        try? FileManager.default.removeItem(at: fallbackURL)
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account
        ]
        let status = SecItemDelete(query as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound || status == errSecMissingEntitlement else {
            throw RustBridgeError.failure("Could not remove OpenAI key from Keychain (status \(status)).")
        }
    }

    private static func saveFallbackKey(_ data: Data) throws {
        let fm = FileManager.default
        let dir = fallbackURL.deletingLastPathComponent()
        try fm.createDirectory(at: dir, withIntermediateDirectories: true)
        var url = fallbackURL
        try data.write(to: url, options: [.atomic])
        try fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
        var resourceValues = URLResourceValues()
        resourceValues.isExcludedFromBackup = true
        try? url.setResourceValues(resourceValues)
    }

    static func maskedHint(for key: String) -> String {
        let trimmed = key.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.count > 8 else {
            return "••••"
        }
        let prefix = trimmed.prefix(3)
        let suffix = trimmed.suffix(4)
        return "\(prefix)…\(suffix)"
    }

    static func consumeBootstrapKeyIfPresent(fileManager: FileManager = .default) -> String? {
        let base = fileManager.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? fileManager.temporaryDirectory
        let url = base
            .appendingPathComponent("Walnut", isDirectory: true)
            .appendingPathComponent(bootstrapFileName)
        guard fileManager.fileExists(atPath: url.path) else {
            return nil
        }
        defer {
            try? fileManager.removeItem(at: url)
        }
        guard let raw = try? String(contentsOf: url, encoding: .utf8) else {
            return "Could not read bootstrap key file."
        }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return nil
        }
        do {
            try saveAPIKey(trimmed)
            return nil
        } catch {
            return error.localizedDescription
        }
    }
}
