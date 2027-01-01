import SwiftUI

enum CreatureMood: Equatable, Sendable {
    case ready
    case curious
    case happy
    case puzzled
    case resting

    var accessibilityDescription: String {
        switch self {
        case .ready: return "awake and ready"
        case .curious: return "listening closely"
        case .happy: return "smiling happily"
        case .puzzled: return "looking puzzled"
        case .resting: return "resting peacefully"
        }
    }
}

struct NutAppearance: Equatable, Sendable {
    let kind: NutKind
    let shellHighlight: Color
    let shellBody: Color
    let shellShadow: Color
    let shellRidge: Color
    let seamGlow: Color
    let outline: Color
    let blush: Color
    let leafLight: Color
    let leafDark: Color
    let leafOutline: Color
    let sproutStyle: Int
    let hasFreckles: Bool
    let tiltSign: Double
    let tintIndex: Int

    static func from(seed: String) -> NutAppearance {
        let bytes = parseBytes(seed)
        let paletteIndex = Int(bytes[0]) % 5
        let blushIndex = Int(bytes[1]) % 4
        let leafIndex = Int(bytes[2]) % 3
        let sproutStyle = Int(bytes[3]) % 3
        let hasFreckles = (bytes[4] % 5) < 2
        let tiltSign = (bytes[5] % 2 == 0) ? -1.0 : 1.0

        let shellPalettes: [(UInt32, UInt32, UInt32, UInt32, UInt32, UInt32)] = [
            (0xF3B66B, 0xDB9148, 0xA8542A, 0x8C3F1E, 0xFFCB7D, 0x452110),
            (0xF7C67E, 0xE29E4F, 0xB3642C, 0x914A1F, 0xFFD996, 0x472411),
            (0xEB9F66, 0xCF733D, 0x944120, 0x7A3217, 0xFFBE85, 0x3D1B0E),
            (0xDDA072, 0xB97146, 0x824426, 0x6A331A, 0xF3BE92, 0x37190E),
            (0xF3BD67, 0xD88D38, 0xA25620, 0x854217, 0xFFD488, 0x42200F)
        ]

        let blushes: [UInt32] = [0xFF9675, 0xFFA87E, 0xF48283, 0xF79A74]
        let leaves: [(UInt32, UInt32, UInt32)] = [
            (0x9BE068, 0x63AE3D, 0x264625),
            (0x8FD17A, 0x52994A, 0x214225),
            (0xAEDF5B, 0x6FB133, 0x2B4A21)
        ]

        let kind = NutKind(seed: seed)
        let walnut = shellPalettes[paletteIndex]
        let shell = kind.body?.palette ?? [walnut.0, walnut.1, walnut.2, walnut.3, walnut.4, walnut.5]
        let leaf = leaves[leafIndex]

        return NutAppearance(
            kind: kind,
            shellHighlight: rgb(shell[0]),
            shellBody: rgb(shell[1]),
            shellShadow: rgb(shell[2]),
            shellRidge: rgb(shell[3]),
            seamGlow: rgb(shell[4]),
            outline: rgb(shell[5]),
            blush: rgb(blushes[blushIndex]),
            leafLight: rgb(leaf.0),
            leafDark: rgb(leaf.1),
            leafOutline: rgb(leaf.2),
            sproutStyle: sproutStyle,
            hasFreckles: hasFreckles,
            tiltSign: tiltSign,
            tintIndex: Int(bytes[6]) % NutTint.all.count
        )
    }

    static func randomSeed() -> String {
        (0..<16).map { _ in String(format: "%02x", UInt8.random(in: 0...255)) }.joined()
    }

    static func preview(name: String) -> NutAppearance {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            return from(seed: "000100000100")
        }
        var hash: UInt64 = 14695981039346656037
        for byte in trimmed.lowercased().utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 1099511628211
        }
        return from(seed: String(format: "%016llx", hash))
    }

    private static func parseBytes(_ seed: String) -> [UInt8] {
        var result: [UInt8] = []
        let chars = Array(seed)
        var index = 0
        while index + 1 < chars.count && result.count < 8 {
            let pair = String([chars[index], chars[index + 1]])
            if let value = UInt8(pair, radix: 16) {
                result.append(value)
            }
            index += 2
        }
        if result.isEmpty {
            var hash: UInt64 = 5381
            for byte in seed.utf8 {
                hash = ((hash << 5) &+ hash) &+ UInt64(byte)
            }
            for shift in 0..<8 {
                result.append(UInt8((hash >> (shift * 8)) & 0xFF))
            }
        }
        while result.count < 8 {
            let previous = result[result.count - 1]
            result.append(previous ^ UInt8((result.count * 37) & 0xFF))
        }
        return result
    }

    static func rgb(_ hex: UInt32) -> Color {
        Color(
            red: Double((hex >> 16) & 0xFF) / 255.0,
            green: Double((hex >> 8) & 0xFF) / 255.0,
            blue: Double(hex & 0xFF) / 255.0
        )
    }
}

struct HatchCreature: View {
    let appearance: NutAppearance
    let restingMood: CreatureMood
    let size: CGFloat
    var showLimbs = true
    var isCurrent = true

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var taps = 0

    private var mood: CreatureMood {
        switch taps {
        case 0: restingMood
        case 1: .ready
        case 2: .curious
        case 3...5: .happy
        case 6...7: .puzzled
        default: .resting
        }
    }

    var body: some View {
        let knockedOut = taps == 8
        Button {
            taps = knockedOut ? 0 : taps + 1
        } label: {
            WalnutCreatureView(
                appearance: appearance, mood: mood, size: size, showLimbs: showLimbs,
                animated: isCurrent && !knockedOut, bounceCount: taps,
                crossedEyes: knockedOut, sproutScale: taps >= 3 && !knockedOut ? 1.22 : 1
            )
            .rotationEffect(.degrees(knockedOut && !reduceMotion ? 75 : 0))
            .animation(reduceMotion ? nil : .bouncy, value: knockedOut)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Pet the Nut")
        .accessibilityValue(knockedOut ? "Playing dead" : mood.accessibilityDescription)
        .sensoryFeedback(.impact(weight: .light), trigger: taps) { _, count in count > 0 }
        .onChange(of: isCurrent) { _, active in if !active { taps = 0 } }
        .task(id: taps) {
            guard taps > 0 else { return }
            try? await Task.sleep(for: .seconds(3))
            guard !Task.isCancelled else { return }
            taps = 0
        }
    }
}

struct WalnutCreatureView: View {
    let appearance: NutAppearance
    let mood: CreatureMood
    var size: CGFloat = 176
    var showLimbs: Bool = true
    var animated: Bool = true
    var bounceCount: Int = 0
    var crossedEyes = false
    var sproutScale: CGFloat = 1

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var tapScale: CGFloat = 1.0
    @State private var tapRotation: Double = 0.0

    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / 30.0, paused: reduceMotion || !animated)) { timeline in
            let phase = reduceMotion ? 0.0 : timeline.date.timeIntervalSinceReferenceDate
            Canvas { context, canvasSize in
                drawCreature(in: context, canvasSize: canvasSize, time: phase)
            }
            .frame(width: size, height: size)
            .scaleEffect(tapScale)
            .rotationEffect(.degrees(tapRotation))
        }
        .onChange(of: bounceCount) { _, _ in
            guard !reduceMotion else { return }
            withAnimation(.spring(response: 0.22, dampingFraction: 0.45)) {
                tapScale = 1.08
                tapRotation = appearance.tiltSign * 5.5
            }
            Task { @MainActor in
                try? await Task.sleep(nanoseconds: 170_000_000)
                withAnimation(.spring(response: 0.36, dampingFraction: 0.52)) {
                    tapScale = 1.0
                    tapRotation = 0.0
                }
            }
        }
    }

    private func drawCreature(in context: GraphicsContext, canvasSize: CGSize, time: TimeInterval) {
        let scale = min(canvasSize.width, canvasSize.height) / 240.0
        let breath = reduceMotion ? 0.0 : sin(time * 2.15)
        let gentleSway = reduceMotion ? 0.0 : sin(time * 1.4 + 0.6)
        let happyBounce = (mood == .happy && !reduceMotion) ? abs(sin(time * 5.2)) * -5.5 : 0.0
        let bobY = breath * -3.2 + happyBounce
        let bodyTilt = (appearance.tiltSign * 4.2) + gentleSway * 1.8 + (mood == .puzzled ? 4.5 : 0.0)
        let blinkAmount = computeBlink(time: time)

        var root = context
        root.translateBy(x: (canvasSize.width - 240.0 * scale) * 0.5, y: (canvasSize.height - 240.0 * scale) * 0.5)
        root.scaleBy(x: scale, y: scale)

        let shadowScale = 1.0 - max(0, -bobY) * 0.015
        let shadowRect = CGRect(
            x: 120.0 - 60.0 * shadowScale,
            y: 214.0 - 9.0 * shadowScale,
            width: 120.0 * shadowScale,
            height: 18.0 * shadowScale
        )
        root.fill(
            Path(ellipseIn: shadowRect),
            with: .radialGradient(
                Gradient(colors: [
                    Color(red: 0.22, green: 0.11, blue: 0.05).opacity(0.28),
                    Color(red: 0.22, green: 0.11, blue: 0.05).opacity(0.0)
                ]),
                center: CGPoint(x: 120, y: 214),
                startRadius: 6,
                endRadius: 62 * shadowScale
            )
        )

        if showLimbs {
            drawFeet(in: root, breath: breath, time: time)
        }

        var bodyContext = root
        bodyContext.translateBy(x: 120, y: 132 + bobY)
        bodyContext.rotate(by: .degrees(bodyTilt))
        bodyContext.translateBy(x: -120, y: -132)

        if !showLimbs {
            bodyContext.translateBy(x: 120, y: 212)
            bodyContext.scaleBy(x: 1.08, y: 1.08)
            bodyContext.translateBy(x: -120, y: -200)
        }

        if showLimbs {
            drawArms(in: bodyContext, breath: breath, time: time)
        }

        drawSprout(in: bodyContext, sway: gentleSway, breath: breath)
        var faceContext = bodyContext
        if let body = appearance.kind.body {
            drawBody(body, in: bodyContext)
            faceContext.translateBy(x: body.face.x, y: body.face.y)
            faceContext.scaleBy(x: body.faceScale, y: body.faceScale)
            faceContext.translateBy(x: -142.5, y: -137)
        } else {
            let slim = NutBody.slim(0.84)
            let face = CGPoint(x: 142.5, y: 137).applying(slim)
            var shellContext = bodyContext
            shellContext.concatenate(slim)
            drawShell(in: shellContext)
            faceContext.translateBy(x: face.x, y: face.y)
            faceContext.scaleBy(x: 0.9, y: 0.9)
            faceContext.translateBy(x: -142.5, y: -137)
        }
        drawFace(in: faceContext, blink: blinkAmount, time: time)
    }

    private func drawBody(_ body: NutBody, in context: GraphicsContext) {
        context.fill(
            body.shell,
            with: .radialGradient(
                Gradient(colors: [appearance.shellHighlight, appearance.shellBody, appearance.shellShadow]),
                center: CGPoint(x: 98, y: 96),
                startRadius: 12,
                endRadius: 140
            )
        )
        var clipped = context
        clipped.clip(to: body.shell)
        body.marks.forEach { $0.draw(in: clipped) }
        context.stroke(
            body.shell,
            with: .color(appearance.outline),
            style: StrokeStyle(lineWidth: 5.8, lineCap: .round, lineJoin: .round)
        )
        body.fringe.forEach { $0.draw(in: context) }
    }

    private func computeBlink(time: TimeInterval) -> Double {
        if mood == .resting {
            return 1.0
        }
        if reduceMotion {
            return 0.0
        }
        let period = 3.9
        let cycle = time.truncatingRemainder(dividingBy: period)
        let blinkStart = 3.55
        let blinkDuration = 0.16
        if cycle >= blinkStart && cycle <= blinkStart + blinkDuration {
            let progress = (cycle - blinkStart) / blinkDuration
            return sin(progress * .pi)
        }
        return 0.0
    }

    private func drawFeet(in context: GraphicsContext, breath: Double, time: TimeInterval) {
        let step = (mood == .happy && !reduceMotion) ? sin(time * 5.2) * 3.5 : breath * 0.8
        let stance = appearance.kind.body?.stance ?? 120

        for side in [-1.0, 1.0] {
            var legContext = context
            legContext.translateBy(x: stance + side * 21, y: step * -side)
            legContext.scaleBy(x: side, y: 1)
            let leg = Path(svg: "M-9 176L-9 207C-9 214 -6 217 0 217L10 217C18 217 18 207 11 205C9 204 9 202 9 199L9 176Z")
            legContext.fill(
                leg,
                with: .linearGradient(
                    Gradient(colors: [appearance.shellShadow, appearance.shellBody]),
                    startPoint: CGPoint(x: 0, y: 196),
                    endPoint: CGPoint(x: 0, y: 216)
                )
            )
            legContext.stroke(
                leg,
                with: .color(appearance.outline),
                style: StrokeStyle(lineWidth: 5, lineCap: .round, lineJoin: .round)
            )
        }
    }

    private func drawArms(in context: GraphicsContext, breath: Double, time: TimeInterval) {
        let wave = reduceMotion ? 0.0 : sin(time * 5.6)
        let leftAngle: Double
        let rightAngle: Double

        switch mood {
        case .ready:
            leftAngle = -14.0 + breath * 5.0
            rightAngle = 14.0 - breath * 5.0
        case .curious:
            leftAngle = -36.0 + breath * 3.0
            rightAngle = 12.0 - breath * 3.0
        case .happy:
            leftAngle = 54.0 + wave * 12.0
            rightAngle = -54.0 - wave * 12.0
        case .puzzled:
            leftAngle = -42.0 + breath * 4.0
            rightAngle = 6.0
        case .resting:
            leftAngle = 10.0
            rightAngle = -10.0
        }

        let anchors = appearance.kind.body?.arms ?? [CGPoint(x: 47, y: 145), CGPoint(x: 193, y: 145)].map { $0.applying(NutBody.slim(0.84)) }
        drawSingleArm(in: context, anchor: anchors[0], isLeft: true, angle: leftAngle)
        drawSingleArm(in: context, anchor: anchors[1], isLeft: false, angle: rightAngle)
    }

    private func drawSingleArm(in context: GraphicsContext, anchor: CGPoint, isLeft: Bool, angle: Double) {
        var armContext = context
        armContext.translateBy(x: anchor.x, y: anchor.y)
        armContext.rotate(by: .degrees(angle))

        let direction: CGFloat = isLeft ? -1.0 : 1.0
        var path = Path()
        path.move(to: CGPoint(x: 0, y: -7))
        path.addCurve(
            to: CGPoint(x: direction * 26, y: 12),
            control1: CGPoint(x: direction * 15, y: -8),
            control2: CGPoint(x: direction * 27, y: 1)
        )
        path.addCurve(
            to: CGPoint(x: direction * 13, y: 21),
            control1: CGPoint(x: direction * 25, y: 20),
            control2: CGPoint(x: direction * 18, y: 23)
        )
        path.addCurve(
            to: CGPoint(x: 0, y: 8),
            control1: CGPoint(x: direction * 7, y: 18),
            control2: CGPoint(x: direction * 3, y: 13)
        )
        path.closeSubpath()

        armContext.fill(
            path,
            with: .linearGradient(
                Gradient(colors: [
                    isLeft ? appearance.shellShadow : appearance.shellBody,
                    appearance.shellShadow
                ]),
                startPoint: CGPoint(x: 0, y: -8),
                endPoint: CGPoint(x: direction * 24, y: 20)
            )
        )
        armContext.stroke(
            path,
            with: .color(appearance.outline),
            style: StrokeStyle(lineWidth: 5.5, lineCap: .round, lineJoin: .round)
        )
    }

    private func drawSprout(in context: GraphicsContext, sway: Double, breath: Double) {
        var sproutContext = context
        let root = appearance.kind.body?.sprout ?? CGPoint(x: 118, y: 54)
        sproutContext.translateBy(x: root.x, y: root.y)
        sproutContext.scaleBy(x: sproutScale, y: sproutScale)
        sproutContext.rotate(by: .degrees(sway * 5.0 + breath * 2.0))
        sproutContext.translateBy(x: -118, y: -54)

        var stem = Path()
        stem.move(to: CGPoint(x: 118, y: 57))
        if appearance.sproutStyle == 2 {
            stem.addCurve(
                to: CGPoint(x: 131, y: 27),
                control1: CGPoint(x: 110, y: 42),
                control2: CGPoint(x: 119, y: 25)
            )
        } else {
            stem.addQuadCurve(to: CGPoint(x: 132, y: 29), control: CGPoint(x: 115, y: 39))
        }
        sproutContext.stroke(
            stem,
            with: .color(appearance.outline),
            style: StrokeStyle(lineWidth: 6.0, lineCap: .round, lineJoin: .round)
        )

        var mainLeaf = Path()
        mainLeaf.move(to: CGPoint(x: 122, y: 41))
        mainLeaf.addQuadCurve(to: CGPoint(x: 185, y: 17), control: CGPoint(x: 137, y: 7))
        mainLeaf.addQuadCurve(to: CGPoint(x: 122, y: 41), control: CGPoint(x: 168, y: 56))
        mainLeaf.closeSubpath()

        sproutContext.fill(
            mainLeaf,
            with: .linearGradient(
                Gradient(colors: [appearance.leafLight, appearance.leafDark]),
                startPoint: CGPoint(x: 130, y: 14),
                endPoint: CGPoint(x: 178, y: 48)
            )
        )
        sproutContext.stroke(
            mainLeaf,
            with: .color(appearance.leafOutline),
            style: StrokeStyle(lineWidth: 5.2, lineCap: .round, lineJoin: .round)
        )

        var vein = Path()
        vein.move(to: CGPoint(x: 132, y: 37))
        vein.addQuadCurve(to: CGPoint(x: 169, y: 23), control: CGPoint(x: 150, y: 27))
        sproutContext.stroke(
            vein,
            with: .color(Color.white.opacity(0.45)),
            style: StrokeStyle(lineWidth: 2.6, lineCap: .round)
        )

        if appearance.sproutStyle == 1 {
            var twinLeaf = Path()
            twinLeaf.move(to: CGPoint(x: 117, y: 43))
            twinLeaf.addQuadCurve(to: CGPoint(x: 82, y: 23), control: CGPoint(x: 108, y: 17))
            twinLeaf.addQuadCurve(to: CGPoint(x: 117, y: 43), control: CGPoint(x: 91, y: 47))
            twinLeaf.closeSubpath()
            sproutContext.fill(
                twinLeaf,
                with: .linearGradient(
                    Gradient(colors: [appearance.leafLight, appearance.leafDark]),
                    startPoint: CGPoint(x: 85, y: 22),
                    endPoint: CGPoint(x: 116, y: 44)
                )
            )
            sproutContext.stroke(
                twinLeaf,
                with: .color(appearance.leafOutline),
                style: StrokeStyle(lineWidth: 4.5, lineCap: .round, lineJoin: .round)
            )
        }
    }

    private func shellSilhouette() -> Path {
        var path = Path()
        path.move(to: CGPoint(x: 120, y: 49))
        path.addCurve(
            to: CGPoint(x: 178, y: 76),
            control1: CGPoint(x: 133, y: 63),
            control2: CGPoint(x: 152, y: 51)
        )
        path.addCurve(
            to: CGPoint(x: 201, y: 123),
            control1: CGPoint(x: 196, y: 92),
            control2: CGPoint(x: 197, y: 108)
        )
        path.addCurve(
            to: CGPoint(x: 120, y: 212),
            control1: CGPoint(x: 213, y: 169),
            control2: CGPoint(x: 174, y: 212)
        )
        path.addCurve(
            to: CGPoint(x: 40, y: 133),
            control1: CGPoint(x: 70, y: 212),
            control2: CGPoint(x: 31, y: 177)
        )
        path.addCurve(
            to: CGPoint(x: 64, y: 75),
            control1: CGPoint(x: 43, y: 114),
            control2: CGPoint(x: 42, y: 94)
        )
        path.addCurve(
            to: CGPoint(x: 120, y: 49),
            control1: CGPoint(x: 84, y: 58),
            control2: CGPoint(x: 104, y: 63)
        )
        path.closeSubpath()
        return path
    }

    private func drawShell(in context: GraphicsContext) {
        let shell = shellSilhouette()

        context.fill(
            shell,
            with: .radialGradient(
                Gradient(colors: [
                    appearance.shellHighlight,
                    appearance.shellBody,
                    appearance.shellShadow
                ]),
                center: CGPoint(x: 146, y: 96),
                startRadius: 12,
                endRadius: 132
            )
        )

        var clipped = context
        clipped.clip(to: shell)

        var leftShade = Path()
        leftShade.move(to: CGPoint(x: 117, y: 52))
        leftShade.addCurve(
            to: CGPoint(x: 82, y: 138),
            control1: CGPoint(x: 75, y: 82),
            control2: CGPoint(x: 102, y: 110)
        )
        leftShade.addQuadCurve(to: CGPoint(x: 114, y: 210), control: CGPoint(x: 66, y: 179))
        leftShade.addCurve(
            to: CGPoint(x: 38, y: 132),
            control1: CGPoint(x: 66, y: 207),
            control2: CGPoint(x: 31, y: 175)
        )
        leftShade.addCurve(
            to: CGPoint(x: 117, y: 52),
            control1: CGPoint(x: 43, y: 85),
            control2: CGPoint(x: 60, y: 72)
        )
        leftShade.closeSubpath()
        clipped.fill(leftShade, with: .color(appearance.shellShadow.opacity(0.72)))

        var rimLight = Path()
        rimLight.move(to: CGPoint(x: 192, y: 145))
        rimLight.addCurve(
            to: CGPoint(x: 134, y: 206),
            control1: CGPoint(x: 196, y: 178),
            control2: CGPoint(x: 168, y: 204)
        )
        clipped.stroke(
            rimLight,
            with: .color(appearance.seamGlow.opacity(0.45)),
            style: StrokeStyle(lineWidth: 8.0, lineCap: .round)
        )

        var seam = Path()
        seam.move(to: CGPoint(x: 120, y: 51))
        seam.addCurve(
            to: CGPoint(x: 86, y: 142),
            control1: CGPoint(x: 77, y: 87),
            control2: CGPoint(x: 106, y: 109)
        )
        seam.addQuadCurve(to: CGPoint(x: 118, y: 212), control: CGPoint(x: 70, y: 181))
        clipped.stroke(
            seam,
            with: .color(appearance.outline),
            style: StrokeStyle(lineWidth: 14.0, lineCap: .round, lineJoin: .round)
        )
        clipped.stroke(
            seam,
            with: .color(appearance.seamGlow),
            style: StrokeStyle(lineWidth: 5.8, lineCap: .round, lineJoin: .round)
        )

        var ridges = Path()
        ridges.move(to: CGPoint(x: 68, y: 94))
        ridges.addCurve(
            to: CGPoint(x: 56, y: 137),
            control1: CGPoint(x: 56, y: 107),
            control2: CGPoint(x: 67, y: 121)
        )
        ridges.move(to: CGPoint(x: 133, y: 74))
        ridges.addCurve(
            to: CGPoint(x: 167, y: 102),
            control1: CGPoint(x: 140, y: 91),
            control2: CGPoint(x: 160, y: 77)
        )
        ridges.move(to: CGPoint(x: 177, y: 170))
        ridges.addCurve(
            to: CGPoint(x: 141, y: 196),
            control1: CGPoint(x: 169, y: 190),
            control2: CGPoint(x: 148, y: 178)
        )
        clipped.stroke(
            ridges,
            with: .color(appearance.shellRidge.opacity(0.62)),
            style: StrokeStyle(lineWidth: 4.8, lineCap: .round)
        )

        var highlightArc = Path()
        highlightArc.move(to: CGPoint(x: 112, y: 96))
        highlightArc.addQuadCurve(to: CGPoint(x: 120, y: 80), control: CGPoint(x: 113, y: 86))
        clipped.stroke(
            highlightArc,
            with: .color(appearance.seamGlow.opacity(0.85)),
            style: StrokeStyle(lineWidth: 5.0, lineCap: .round)
        )

        let gloss = Path(ellipseIn: CGRect(x: 144, y: 76, width: 22, height: 11))
        var glossContext = clipped
        glossContext.translateBy(x: 155, y: 81.5)
        glossContext.rotate(by: .degrees(24))
        glossContext.translateBy(x: -155, y: -81.5)
        glossContext.fill(gloss, with: .color(Color.white.opacity(0.28)))

        context.stroke(
            shell,
            with: .color(appearance.outline),
            style: StrokeStyle(lineWidth: 5.8, lineCap: .round, lineJoin: .round)
        )
    }

    private func drawFace(in context: GraphicsContext, blink: Double, time: TimeInterval) {
        let faceInk = Color(red: 0.19, green: 0.09, blue: 0.05)
        let catchlight = Color(red: 1.0, green: 0.98, blue: 0.93)

        let blushOpacity = mood == .happy ? 0.88 : 0.68
        for center in [CGPoint(x: 112, y: 152), CGPoint(x: 173, y: 152)] {
            let rect = CGRect(x: center.x - 13, y: center.y - 8, width: 26, height: 16)
            context.fill(
                Path(ellipseIn: rect),
                with: .radialGradient(
                    Gradient(colors: [
                        appearance.blush.opacity(blushOpacity),
                        appearance.blush.opacity(0.0)
                    ]),
                    center: center,
                    startRadius: 2,
                    endRadius: 14
                )
            )
        }

        if appearance.hasFreckles {
            let dots = [
                CGPoint(x: 105, y: 150), CGPoint(x: 111, y: 155),
                CGPoint(x: 174, y: 155), CGPoint(x: 180, y: 150)
            ]
            for dot in dots {
                context.fill(
                    Path(ellipseIn: CGRect(x: dot.x - 1.5, y: dot.y - 1.5, width: 3.0, height: 3.0)),
                    with: .color(appearance.shellRidge.opacity(0.55))
                )
            }
        }

        let gazeX: CGFloat
        let gazeY: CGFloat
        switch mood {
        case .curious:
            gazeX = 0.5
            gazeY = 3.0
        case .puzzled:
            gazeX = -2.2
            gazeY = -1.5
        case .happy:
            gazeX = 0.0
            gazeY = -1.5
        case .ready:
            gazeX = reduceMotion ? 0.0 : CGFloat(sin(time * 0.7) * 1.4)
            gazeY = 0.0
        case .resting:
            gazeX = 0.0
            gazeY = 1.0
        }

        let eyeCenters = [CGPoint(x: 120, y: 132), CGPoint(x: 165, y: 132)]
        for center in eyeCenters {
            if crossedEyes {
                var cross = Path()
                for offset: CGFloat in [-8, 8] {
                    cross.move(to: CGPoint(x: center.x - 8, y: center.y + offset))
                    cross.addLine(to: CGPoint(x: center.x + 8, y: center.y - offset))
                }
                context.stroke(cross, with: .color(faceInk), style: StrokeStyle(lineWidth: 5, lineCap: .round))
                continue
            }
            if mood == .happy && blink < 0.2 {
                var happyArc = Path()
                happyArc.move(to: CGPoint(x: center.x - 10, y: center.y + 3))
                happyArc.addQuadCurve(
                    to: CGPoint(x: center.x + 10, y: center.y + 3),
                    control: CGPoint(x: center.x, y: center.y - 11)
                )
                context.stroke(
                    happyArc,
                    with: .color(faceInk),
                    style: StrokeStyle(lineWidth: 5.2, lineCap: .round)
                )
            } else if blink > 0.72 {
                var closedLid = Path()
                closedLid.move(to: CGPoint(x: center.x - 10, y: center.y + 1))
                closedLid.addQuadCurve(
                    to: CGPoint(x: center.x + 10, y: center.y + 1),
                    control: CGPoint(x: center.x, y: center.y + 8)
                )
                context.stroke(
                    closedLid,
                    with: .color(faceInk),
                    style: StrokeStyle(lineWidth: 4.8, lineCap: .round)
                )
            } else {
                let openFactor = CGFloat(1.0 - blink * 0.78)
                let rx: CGFloat = 9.5
                let ry: CGFloat = max(2.2, 12.2 * openFactor)
                let eyeRect = CGRect(
                    x: center.x - rx + gazeX * 0.4,
                    y: center.y - ry + gazeY * 0.4,
                    width: rx * 2,
                    height: ry * 2
                )
                context.fill(Path(ellipseIn: eyeRect), with: .color(faceInk))

                if openFactor > 0.45 {
                    let mainSpark = CGRect(
                        x: center.x + 0.5 + gazeX * 0.6,
                        y: center.y - ry * 0.62 + gazeY * 0.5,
                        width: 6.4,
                        height: 6.4
                    )
                    context.fill(Path(ellipseIn: mainSpark), with: .color(catchlight))
                    let miniSpark = CGRect(
                        x: center.x - 4.8 + gazeX * 0.4,
                        y: center.y + ry * 0.22 + gazeY * 0.4,
                        width: 3.0,
                        height: 3.0
                    )
                    context.fill(Path(ellipseIn: miniSpark), with: .color(catchlight.opacity(0.75)))
                }
            }
        }

        drawBrows(in: context, faceInk: faceInk)
        drawMouth(in: context, faceInk: faceInk)
    }

    private func drawBrows(in context: GraphicsContext, faceInk: Color) {
        var leftBrow = Path()
        var rightBrow = Path()

        switch mood {
        case .ready:
            leftBrow.move(to: CGPoint(x: 112, y: 114))
            leftBrow.addQuadCurve(to: CGPoint(x: 127, y: 113), control: CGPoint(x: 119, y: 110))
            rightBrow.move(to: CGPoint(x: 158, y: 113))
            rightBrow.addQuadCurve(to: CGPoint(x: 173, y: 114), control: CGPoint(x: 166, y: 110))
        case .curious:
            leftBrow.move(to: CGPoint(x: 112, y: 115))
            leftBrow.addQuadCurve(to: CGPoint(x: 128, y: 112), control: CGPoint(x: 120, y: 110))
            rightBrow.move(to: CGPoint(x: 157, y: 112))
            rightBrow.addQuadCurve(to: CGPoint(x: 173, y: 115), control: CGPoint(x: 165, y: 110))
        case .happy:
            leftBrow.move(to: CGPoint(x: 111, y: 111))
            leftBrow.addQuadCurve(to: CGPoint(x: 128, y: 110), control: CGPoint(x: 119, y: 105))
            rightBrow.move(to: CGPoint(x: 157, y: 110))
            rightBrow.addQuadCurve(to: CGPoint(x: 174, y: 111), control: CGPoint(x: 166, y: 105))
        case .puzzled:
            leftBrow.move(to: CGPoint(x: 110, y: 110))
            leftBrow.addQuadCurve(to: CGPoint(x: 128, y: 107), control: CGPoint(x: 118, y: 102))
            rightBrow.move(to: CGPoint(x: 157, y: 115))
            rightBrow.addQuadCurve(to: CGPoint(x: 173, y: 112), control: CGPoint(x: 165, y: 115))
        case .resting:
            leftBrow.move(to: CGPoint(x: 113, y: 118))
            leftBrow.addQuadCurve(to: CGPoint(x: 127, y: 118), control: CGPoint(x: 120, y: 116))
            rightBrow.move(to: CGPoint(x: 158, y: 118))
            rightBrow.addQuadCurve(to: CGPoint(x: 172, y: 118), control: CGPoint(x: 165, y: 116))
        }

        let style = StrokeStyle(lineWidth: 3.6, lineCap: .round)
        context.stroke(leftBrow, with: .color(faceInk.opacity(0.72)), style: style)
        context.stroke(rightBrow, with: .color(faceInk.opacity(0.72)), style: style)
    }

    private func drawMouth(in context: GraphicsContext, faceInk: Color) {
        var mouth = Path()
        switch mood {
        case .ready:
            mouth.move(to: CGPoint(x: 134, y: 151))
            mouth.addQuadCurve(to: CGPoint(x: 152, y: 149), control: CGPoint(x: 143, y: 161))
            context.stroke(
                mouth,
                with: .color(faceInk),
                style: StrokeStyle(lineWidth: 4.6, lineCap: .round)
            )
        case .curious:
            let tinyO = Path(ellipseIn: CGRect(x: 139, y: 149, width: 9, height: 10))
            context.fill(tinyO, with: .color(faceInk.opacity(0.9)))
            let shine = Path(ellipseIn: CGRect(x: 141.5, y: 151.5, width: 3.2, height: 3.2))
            context.fill(shine, with: .color(appearance.blush.opacity(0.7)))
        case .happy:
            mouth.move(to: CGPoint(x: 131, y: 148))
            mouth.addQuadCurve(to: CGPoint(x: 155, y: 148), control: CGPoint(x: 143, y: 167))
            mouth.closeSubpath()
            context.fill(mouth, with: .color(faceInk))
            let tongue = Path(ellipseIn: CGRect(x: 138, y: 153, width: 10, height: 6))
            var clippedMouth = context
            clippedMouth.clip(to: mouth)
            clippedMouth.fill(tongue, with: .color(appearance.blush))
            context.stroke(
                mouth,
                with: .color(faceInk),
                style: StrokeStyle(lineWidth: 3.6, lineCap: .round, lineJoin: .round)
            )
        case .puzzled:
            mouth.move(to: CGPoint(x: 134, y: 155))
            mouth.addCurve(
                to: CGPoint(x: 152, y: 152),
                control1: CGPoint(x: 139, y: 150),
                control2: CGPoint(x: 146, y: 158)
            )
            context.stroke(
                mouth,
                with: .color(faceInk),
                style: StrokeStyle(lineWidth: 4.4, lineCap: .round)
            )
        case .resting:
            mouth.move(to: CGPoint(x: 137, y: 153))
            mouth.addQuadCurve(to: CGPoint(x: 149, y: 153), control: CGPoint(x: 143, y: 158))
            context.stroke(
                mouth,
                with: .color(faceInk.opacity(0.8)),
                style: StrokeStyle(lineWidth: 4.0, lineCap: .round)
            )
        }
    }
}

struct WalnutAvatarView: View {
    let appearance: NutAppearance
    var size: CGFloat = 38
    var mood: CreatureMood = .ready
    var animated: Bool = true

    var body: some View {
        WalnutCreatureView(
            appearance: appearance,
            mood: mood,
            size: size,
            showLimbs: false,
            animated: animated
        )
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}
