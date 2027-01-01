import AVFoundation
import SwiftUI

struct VoiceError: LocalizedError {
    let errorDescription: String?

    init(_ text: String) {
        errorDescription = text
    }
}

final class VoiceMeter: @unchecked Sendable {
    private let lock = NSLock()
    private var target = 0.0
    private var shown = 0.0
    private var lastRead = 0.0

    func hear(_ level: Double) {
        lock.withLock { target = level }
    }

    func level(at time: TimeInterval) -> Double {
        lock.withLock {
            let step = min(0.2, max(0, time - lastRead))
            lastRead = time
            shown += (target - shown) * (1 - exp(-step * (target > shown ? 18 : 6)))
            return shown
        }
    }
}

private actor Microphone {
    private let engine = AVAudioEngine()
    private let meter: VoiceMeter
    private var observers: [NSObjectProtocol] = []
    private var isOpen = false

    init(meter: VoiceMeter) {
        self.meter = meter
    }

    func start(feed: AsyncStream<Data>.Continuation) throws {
        do {
            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.record, mode: .default, options: .allowBluetoothHFP)
            try? session.setAllowHapticsAndSystemSoundsDuringRecording(true)
            try session.setActive(true)
            isOpen = true
            try listen(feed: feed)
        } catch {
            throw VoiceError("Walnut could not start the microphone. Try again.")
        }
        let center = NotificationCenter.default
        observers = [
            center.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil) { [weak self] _ in
                Task { await self?.restart(feed: feed) }
            },
            center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: nil) { _ in
                feed.finish()
            }
        ]
    }

    func stop() {
        guard isOpen else { return }
        isOpen = false
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        meter.hear(0)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func restart(feed: AsyncStream<Data>.Continuation) {
        guard isOpen else { return }
        do {
            try listen(feed: feed)
        } catch {
            feed.finish()
        }
    }

    private func listen(feed: AsyncStream<Data>.Continuation) throws {
        let input = engine.inputNode
        input.removeTap(onBus: 0)
        let source = input.outputFormat(forBus: 0)
        guard source.sampleRate > 0, source.channelCount > 0,
              let target = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 24_000, channels: 1, interleaved: true),
              let converter = AVAudioConverter(from: source, to: target)
        else { throw VoiceError("No microphone") }
        input.installTap(
            onBus: 0,
            bufferSize: AVAudioFrameCount(source.sampleRate / 10),
            format: source,
            block: Self.tap(converter: converter, meter: meter, feed: feed)
        )
        engine.prepare()
        try engine.start()
    }

    private static func tap(
        converter: AVAudioConverter,
        meter: VoiceMeter,
        feed: AsyncStream<Data>.Continuation
    ) -> AVAudioNodeTapBlock {
        { buffer, _ in
            let ratio = converter.outputFormat.sampleRate / buffer.format.sampleRate
            let capacity = AVAudioFrameCount((Double(buffer.frameLength) * ratio).rounded(.up)) + 16
            guard let output = AVAudioPCMBuffer(pcmFormat: converter.outputFormat, frameCapacity: capacity) else { return }
            var pending: AVAudioPCMBuffer? = buffer
            converter.convert(to: output, error: nil) { _, status in
                defer { pending = nil }
                status.pointee = pending == nil ? .noDataNow : .haveData
                return pending
            }
            guard output.frameLength > 0, let samples = output.int16ChannelData?[0] else { return }
            let pcm = UnsafeBufferPointer(start: samples, count: Int(output.frameLength))
            let power = pcm.reduce(0.0) { $0 + pow(Double($1) / 32_768, 2) } / Double(pcm.count)
            meter.hear(min(1, max(0, (10 * log10(power + 1e-9) + 50) / 38)))
            feed.yield(Data(buffer: pcm))
        }
    }
}

@MainActor
final class VoiceInput: ObservableObject {
    enum Phase {
        case idle
        case starting
        case listening
        case finishing
    }

    @Published private(set) var phase = Phase.idle
    @Published private(set) var heard = ""

    let meter = VoiceMeter()

    private static let longestRecording = 5 * 60 * 24_000 * 2
    private static let supported = Set("""
        af ar az be bg bs ca cs cy da de el en es et fa fi fr gl he hi hr hu hy id is it ja kk kn ko lt lv
        mi mk mr ms ne nl no pl pt ro ru sk sl sr sv sw ta th tl tr uk ur vi zh
        """.split(whereSeparator: \.isWhitespace).map(String.init))
    private lazy var microphone = Microphone(meter: meter)
    private var feed: AsyncStream<Data>.Continuation?
    private var task: Task<Void, Never>?
    private var deadline: Task<Void, Never>?
    private var sends = false

    var isActive: Bool { phase != .idle }

    private static var languages: [String] {
        let region = Locale.current.region.map { Locale.Language(identifier: "und-\($0.identifier)").maximalIdentifier }
        let keyboards = UITextInputMode.activeInputModes.compactMap(\.primaryLanguage)
        let codes = (Locale.preferredLanguages + keyboards + [region].compactMap { $0 }).compactMap { name -> String? in
            let code = Locale.Language(identifier: name).languageCode?.identifier(.alpha2)
            return code == "nb" || code == "nn" ? "no" : code
        }
        var seen = Set<String>()
        return codes.filter { supported.contains($0) && seen.insert($0).inserted }
    }

    static func isAllowed() async -> Bool {
        await AVAudioApplication.requestRecordPermission()
    }

    func start(
        apiKey: String,
        keywords: [String],
        onEnd: @escaping (_ text: String, _ send: Bool, _ error: Error?) -> Void
    ) {
        guard phase == .idle else { return }
        phase = .starting
        heard = ""
        sends = false
        let (audio, feed) = AsyncStream.makeStream(of: Data.self)
        self.feed = feed
        let previous = task
        task = Task {
            await previous?.value
            var failure: Error?
            do {
                heard = try await transcribe(audio, feed: feed, apiKey: apiKey, keywords: keywords)
            } catch {
                failure = error is VoiceError ? error : VoiceError("Voice input lost its connection. Try again.")
            }
            deadline?.cancel()
            await microphone.stop()
            guard !Task.isCancelled else { return }
            let text = heard.trimmingCharacters(in: .whitespacesAndNewlines)
            phase = .idle
            heard = ""
            onEnd(text, sends, failure)
        }
    }

    func finish(sending: Bool) {
        guard phase == .starting || phase == .listening, let feed else { return }
        sends = sending
        phase = .finishing
        Task {
            try? await Task.sleep(for: .milliseconds(250))
            feed.finish()
        }
    }

    func cancel() {
        guard isActive else { return }
        task?.cancel()
        phase = .idle
        heard = ""
    }

    private func transcribe(
        _ audio: AsyncStream<Data>,
        feed: AsyncStream<Data>.Continuation,
        apiKey: String,
        keywords: [String]
    ) async throws -> String {
        try Task.checkCancellation()
        let base = ProcessInfo.processInfo.environment["OPENAI_BASE_URL"] ?? "https://api.openai.com/v1"
        let address = base.replacingOccurrences(of: "http", with: "ws", options: .anchored)
        guard let url = URL(string: address + "/realtime?intent=transcription") else {
            throw VoiceError("The OpenAI address is not valid.")
        }
        var request = URLRequest(url: url)
        request.setValue("Bearer \(apiKey)", forHTTPHeaderField: "Authorization")
        let socket = URLSession.shared.webSocketTask(with: request)
        return try await withTaskCancellationHandler {
            defer { socket.cancel(with: .normalClosure, reason: nil) }
            socket.resume()
            expire(socket, after: 12)
            try await microphone.start(feed: feed)
            try Task.checkCancellation()
            if phase == .starting { phase = .listening }
            var transcription: [String: Any] = [
                "model": "gpt-live-transcribe",
                "delay": "medium",
                "keywords": keywords.filter { $0.rangeOfCharacter(from: CharacterSet(charactersIn: "<>\r\n")) == nil }
            ]
            let languages = Self.languages
            if !languages.isEmpty { transcription["languages"] = languages }
            try await send([
                "type": "session.update",
                "session": [
                    "type": "transcription",
                    "audio": ["input": [
                        "format": ["type": "audio/pcm", "rate": 24_000],
                        "transcription": transcription,
                        "turn_detection": NSNull()
                    ]]
                ]
            ], to: socket)
            return try await receive(from: socket, sending: audio)
        } onCancel: {
            socket.cancel(with: .goingAway, reason: nil)
        }
    }

    private func receive(from socket: URLSessionWebSocketTask, sending audio: AsyncStream<Data>) async throws -> String {
        var upload: Task<Void, Error>?
        defer { upload?.cancel() }
        while true {
            let message = try await socket.receive()
            try Task.checkCancellation()
            guard case .string(let json) = message else { continue }
            let event = try JSONDecoder().decode(ServerEvent.self, from: Data(json.utf8))
            switch event.type {
            case "session.updated":
                deadline?.cancel()
                upload = Task { try await stream(audio, to: socket) }
            case "conversation.item.input_audio_transcription.delta":
                heard += event.delta ?? ""
            case "conversation.item.input_audio_transcription.completed":
                return event.transcript ?? heard
            case "conversation.item.input_audio_transcription.failed", "error":
                switch event.error?.code {
                case "input_audio_buffer_commit_empty": return ""
                case "invalid_api_key": throw VoiceError("OpenAI does not accept this key (HTTP 401).")
                default: throw VoiceError(event.error?.message ?? "OpenAI could not transcribe this recording.")
                }
            default:
                continue
            }
        }
    }

    private func stream(_ audio: AsyncStream<Data>, to socket: URLSessionWebSocketTask) async throws {
        var bytes = 0
        for await chunk in audio {
            try await send(["type": "input_audio_buffer.append", "audio": chunk.base64EncodedString()], to: socket)
            bytes += chunk.count
            if bytes > Self.longestRecording { break }
        }
        try Task.checkCancellation()
        if phase == .listening { phase = .finishing }
        await microphone.stop()
        expire(socket, after: 12)
        try await send(["type": "input_audio_buffer.commit"], to: socket)
    }

    private func send(_ event: [String: Any], to socket: URLSessionWebSocketTask) async throws {
        let json = try JSONSerialization.data(withJSONObject: event)
        try await socket.send(.string(String(decoding: json, as: UTF8.self)))
    }

    private func expire(_ socket: URLSessionWebSocketTask, after seconds: Double) {
        deadline?.cancel()
        deadline = Task {
            try? await Task.sleep(for: .seconds(seconds))
            guard !Task.isCancelled else { return }
            socket.cancel(with: .goingAway, reason: nil)
        }
    }
}

private struct ServerEvent: Decodable {
    struct Failure: Decodable {
        let code: String?
        let message: String?
    }

    let type: String
    let delta: String?
    let transcript: String?
    let error: Failure?
}

struct HoldButtonStyle: PrimitiveButtonStyle {
    let canHold: Bool
    let onHold: () -> Void
    let onSlide: (CGFloat) -> Void
    let onRelease: () -> Void

    func makeBody(configuration: Configuration) -> some View {
        HoldButton(configuration: configuration, style: self)
    }
}

private struct HoldButton: View {
    let configuration: PrimitiveButtonStyleConfiguration
    let style: HoldButtonStyle

    @GestureState private var isPressed = false
    @State private var isHeld = false

    var body: some View {
        configuration.label
            .gesture(
                DragGesture(minimumDistance: 0, coordinateSpace: .global)
                    .updating($isPressed) { _, pressed, _ in pressed = true }
                    .onChanged { value in
                        if isHeld { style.onSlide(value.translation.width) }
                    }
                    .onEnded { value in
                        if isHeld {
                            isHeld = false
                            style.onRelease()
                        } else if abs(value.translation.width) < 44, abs(value.translation.height) < 44 {
                            configuration.trigger()
                        }
                    }
            )
            .task(id: isPressed) {
                guard isPressed else {
                    if isHeld {
                        isHeld = false
                        style.onRelease()
                    }
                    return
                }
                guard style.canHold else { return }
                try? await Task.sleep(for: .milliseconds(300))
                guard !Task.isCancelled else { return }
                isHeld = true
                style.onHold()
            }
    }
}

struct VoiceRim: View {
    private static let spread: CGFloat = 14

    let meter: VoiceMeter
    let color: Color
    let radius: CGFloat
    let isActive: Bool

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private static let waves: [(crests: Double, speed: Double, reach: Double, opacity: Double)] = [
        (5, 1.7, 1, 0.2),
        (8, -2.3, 0.65, 0.35)
    ]

    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / 30, paused: reduceMotion || !isActive)) { timeline in
            Canvas { context, size in
                let time = timeline.date.timeIntervalSinceReferenceDate
                let reach = reduceMotion ? 0 : 2 + meter.level(at: time) * (Self.spread - 4)
                let rim = Self.rim(of: CGRect(origin: .zero, size: size).insetBy(dx: Self.spread, dy: Self.spread), radius: radius)
                var edge = Path()
                edge.addLines(rim.map(\.point))
                edge.closeSubpath()
                for wave in Self.waves {
                    var path = edge
                    path.addLines(rim.enumerated().map { index, step in
                        let angle = Double(index) / Double(rim.count) * 2 * .pi * wave.crests + time * wave.speed
                        let lift = reach * wave.reach * (0.5 + 0.5 * sin(angle))
                        return CGPoint(x: step.point.x + step.normal.dx * lift, y: step.point.y + step.normal.dy * lift)
                    })
                    path.closeSubpath()
                    context.fill(path, with: .color(color.opacity(wave.opacity)), style: FillStyle(eoFill: true))
                }
                context.stroke(edge, with: .color(color), lineWidth: 2)
            }
        }
        .padding(-Self.spread)
        .opacity(isActive ? 1 : 0)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private static func rim(of rect: CGRect, radius: CGFloat) -> [(point: CGPoint, normal: CGVector)] {
        let radius = min(radius, rect.width / 2, rect.height / 2)
        let core = rect.insetBy(dx: radius, dy: radius)
        let corners = [
            CGPoint(x: core.minX, y: core.minY), CGPoint(x: core.maxX, y: core.minY),
            CGPoint(x: core.maxX, y: core.maxY), CGPoint(x: core.minX, y: core.maxY)
        ]
        let sides = [CGVector(dx: 0, dy: -1), CGVector(dx: 1, dy: 0), CGVector(dx: 0, dy: 1), CGVector(dx: -1, dy: 0)]
        var steps: [(CGPoint, CGVector)] = []
        for side in 0..<4 {
            let normal = sides[side]
            let along = sides[(side + 1) % 4]
            let from = corners[side]
            let to = corners[(side + 1) % 4]
            for distance in stride(from: 0, to: side % 2 == 0 ? core.width : core.height, by: 3) {
                steps.append((CGPoint(x: from.x + normal.dx * radius + along.dx * distance,
                                      y: from.y + normal.dy * radius + along.dy * distance), normal))
            }
            for angle in stride(from: 0, to: CGFloat.pi / 2, by: 3 / max(radius, 3)) {
                let direction = CGVector(dx: normal.dx * cos(angle) + along.dx * sin(angle),
                                         dy: normal.dy * cos(angle) + along.dy * sin(angle))
                steps.append((CGPoint(x: to.x + direction.dx * radius, y: to.y + direction.dy * radius), direction))
            }
        }
        return steps
    }
}
