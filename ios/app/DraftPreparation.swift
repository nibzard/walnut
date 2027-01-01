import Foundation

struct DraftInput: Equatable, Sendable {
    let path: String
    let session: String
    let text: String
    let photos: [UUID]
}

actor DraftPreparation {
    private var lastPath = ""
    private var lastSession = ""
    private var lastWarm = TimeInterval.zero
    #if ECOGPT
    private lazy var model = Bundle.main.url(
        forResource: "params", withExtension: "json", subdirectory: "PreemptivePrompter"
    ).flatMap { try? PreemptivePrompter(weightsURL: $0) }
    private var reader: PreemptivePrompter.Session?
    private var previous: DraftInput?
    private var lastEdit = TimeInterval.zero
    #endif

    private(set) var warmCount = 0

    #if ECOGPT
    var modelLoaded: Bool { model != nil }
    #endif

    func prepare(_ input: DraftInput?) async -> Bool {
        guard !Task.isCancelled else { return false }
        guard let input else {
            #if ECOGPT
            reader = nil
            previous = nil
            #endif
            return false
        }
        let now = ProcessInfo.processInfo.systemUptime
        guard lastPath != input.path || lastSession != input.session || now - lastWarm > 10 else { return true }
        if !ready(input, now: now) {
            do {
                try await Task.sleep(nanoseconds: 300_000_000)
            } catch { return false }
        }
        guard !Task.isCancelled else { return false }
        if walnut_prefetch(input.path, input.session) == 1 {
            warmCount += 1
            lastPath = input.path
            lastSession = input.session
            lastWarm = now
            return true
        }
        return false
    }

    private func ready(_ input: DraftInput, now: TimeInterval) -> Bool {
        #if ECOGPT
        if let model, input.text.utf16.count <= 2048 {
            if previous?.path != input.path || previous?.session != input.session ||
                previous?.photos != input.photos || now - lastEdit > 5 {
                reader = model.session()
                try? reader?.files(ready: input.photos.count, afterMilliseconds: 0)
            }
            previous = input
            let elapsed = Int((now - lastEdit) * 1000)
            lastEdit = now
            let old = reader?.text ?? ""
            let prefix = input.text.hasPrefix(old) ? old : ""
            let range = NSRange(location: prefix.utf16.count, length: old.utf16.count - prefix.utf16.count)
            let suffix = String(input.text.dropFirst(prefix.count))
            do {
                try reader?.edit(range, with: suffix, source: suffix.count > 1 ? .pasted : .typed,
                                 afterMilliseconds: elapsed)
                return (reader?.predict().typed ?? 0) >= 0.5
            } catch {
                reader = nil
                previous = nil
            }
        }
        #endif
        return input.text.last.map { "?!.".contains($0) } ?? false
    }
}
