import SwiftUI

enum NutKind: UInt8, CaseIterable, Identifiable, Sendable {
    case walnut, pistachio, acorn, peanut, cashew, almond, hazelnut, pecan, coconut

    var id: UInt8 { rawValue }
    var name: String { String(describing: self).capitalized }
    var body: NutBody? { NutBody.all[self] }

    private static let marker = "6b6e"

    init(seed: String) {
        let tag = seed.dropFirst(16).prefix(6).lowercased()
        let value = tag.hasPrefix(Self.marker) ? UInt8(tag.dropFirst(4), radix: 16) : nil
        self = value.flatMap(NutKind.init(rawValue:)) ?? .walnut
    }

    func tagging(_ seed: String) -> String {
        seed.prefix(16) + Self.marker + String(format: "%02x", rawValue) + seed.dropFirst(22)
    }
}

struct NutMark: Sendable {
    let path: Path
    let color: Color
    let width: CGFloat?

    static func fill(_ path: String, _ hex: UInt32, _ opacity: Double = 1) -> NutMark {
        NutMark(path: Path(svg: path), color: NutAppearance.rgb(hex).opacity(opacity), width: nil)
    }

    static func line(_ path: String, _ hex: UInt32, _ width: CGFloat, _ opacity: Double = 1) -> NutMark {
        NutMark(path: Path(svg: path), color: NutAppearance.rgb(hex).opacity(opacity), width: width)
    }

    func applying(_ transform: CGAffineTransform) -> NutMark {
        NutMark(path: path.applying(transform), color: color, width: width)
    }

    func draw(in context: GraphicsContext) {
        if let width {
            context.stroke(path, with: .color(color), style: StrokeStyle(lineWidth: width, lineCap: .round, lineJoin: .round))
        } else {
            context.fill(path, with: .color(color))
        }
    }
}

struct NutBody: Sendable {
    let palette: [UInt32]
    let shell: Path
    let marks: [NutMark]
    let fringe: [NutMark]
    let face: CGPoint
    let faceScale: CGFloat
    let arms: [CGPoint]
    let stance: CGFloat
    let sprout: CGPoint

    init(
        palette: [UInt32], width: CGFloat, shell: String, marks: [NutMark], fringe: [NutMark] = [],
        face: (CGFloat, CGFloat, CGFloat), arms: [(CGFloat, CGFloat)],
        stance: CGFloat = 120, sprout: (CGFloat, CGFloat) = (118, 54)
    ) {
        let slim = Self.slim(width)
        self.palette = palette
        self.shell = Path(svg: shell).applying(slim)
        self.marks = marks.map { $0.applying(slim) }
        self.fringe = fringe.map { $0.applying(slim) }
        self.face = CGPoint(x: face.0, y: face.1).applying(slim)
        faceScale = face.2
        self.arms = arms.map { CGPoint(x: $0.0, y: $0.1).applying(slim) }
        self.stance = stance
        self.sprout = CGPoint(x: sprout.0, y: sprout.1).applying(slim)
    }

    static func slim(_ width: CGFloat) -> CGAffineTransform {
        CGAffineTransform(a: width, b: 0, c: 0, d: 0.92, tx: 120 * (1 - width), ty: 48 * 0.08)
    }

    static let all: [NutKind: NutBody] = [
        .pistachio: NutBody(
            palette: [0xFFF3D6, 0xF0DAB0, 0xCFA873, 0xA9804E, 0xFFF8E6, 0x5E3A1C], width: 0.85,
            shell: "M84 55C97 47 108 57 120 57C132 57 143 47 156 55C184 70 201 108 199 147C197 189 160 213 120 213C80 213 43 189 41 147C39 108 56 70 84 55Z",
            marks: [
                .line("M60 104C54 124 55 144 62 160M180 104C186 124 185 144 178 160M76 178C84 190 92 196 102 202M164 178C156 190 148 196 138 202", 0xA9804E, 4, 0.5),
                .fill("M120 54C150 54 174 82 173 114C171 150 145 186 120 206C95 186 69 150 67 114C66 82 90 54 120 54Z", 0xA3C93A),
                .fill("M120 60C140 62 156 86 155 114C153 142 138 168 120 184C100 168 80 142 78 114C77 86 96 62 120 60Z", 0xC3DF57),
                .line("M120 58C117 68 117 76 119 86M120 176L120 190", 0x6E9424, 4, 0.8),
                .line("M92 84C95 77 99 73 104 70", 0xF3FBC4, 7, 0.8),
                .line("M90 54C72 72 64 94 66 116C69 152 95 188 120 207C145 188 171 152 174 116C176 94 168 72 150 54", 0x5E3A1C, 13),
                .line("M86 56C68 74 60 96 62 118C66 154 94 190 120 209C146 190 174 154 178 118C180 96 172 74 154 56", 0xFFF3D6, 7)
            ],
            face: (120, 121, 0.74), arms: [(47, 148), (193, 148)]
        ),
        .acorn: NutBody(
            palette: [0xF2B063, 0xDA8A3E, 0xA9591F, 0x8A4517, 0xFFD08A, 0x45200D], width: 0.83,
            shell: "M120 48C172 48 207 76 206 101C205 115 196 120 188 116C191 154 171 189 135 204C128 207 124 213 120 215C116 213 112 207 105 204C69 189 49 154 52 116C44 120 35 115 34 101C33 76 68 48 120 48Z",
            marks: [
                .line("M70 134C69 150 73 164 80 174", 0xFFE0AE, 8, 0.75),
                .fill("M120 46C172 46 209 76 208 101C207 117 196 121 186 115C148 101 92 101 54 115C44 121 33 117 32 101C31 76 68 46 120 46Z", 0x8F5A30),
                .fill("M36 92C76 78 164 78 204 92C208 112 198 120 186 115C148 101 92 101 54 115C42 120 32 112 36 92Z", 0x6B3E1D, 0.45),
                .line("M92 52C106 70 126 88 150 102M124 50C142 66 166 88 190 108M66 62C82 82 98 94 114 102M46 78C56 92 66 102 78 106M154 54C166 66 184 80 202 88M148 52C134 70 114 88 90 102M116 50C98 66 74 88 50 108M174 62C158 82 142 94 126 102M194 78C184 92 174 102 162 106M86 54C74 66 56 80 38 88", 0x4E2A12, 3.6, 0.85),
                .line("M54 115C92 101 148 101 186 115", 0x45200D, 6.5),
                .line("M62 74C70 66 78 62 86 59", 0xD59A62, 6, 0.7)
            ],
            face: (120, 149, 0.9), arms: [(58, 152), (182, 152)], sprout: (118, 52)
        ),
        .peanut: NutBody(
            palette: [0xFBDDA0, 0xEBBE78, 0xC78B45, 0xA66E30, 0xFFE9BE, 0x5C3717], width: 0.76,
            shell: "M120 48C153 48 177 68 177 97C177 116 167 124 170 138C173 151 186 157 186 176C186 201 158 213 120 213C82 213 54 201 54 176C54 157 67 151 70 138C73 124 63 116 63 97C63 68 87 48 120 48Z",
            marks: [
                .line("M78 70C96 64 144 64 162 70M104 52C98 58 95 64 94 70M136 52C142 58 145 64 146 70M120 50L120 68", 0xA66E30, 4, 0.55),
                .line("M74 144C100 152 140 152 166 144M58 168C92 178 148 178 182 168M60 192C94 202 146 202 180 192M92 148C86 168 88 190 96 210M120 150L120 212M148 148C154 168 152 190 144 210M68 152C64 168 66 184 74 200M172 152C176 168 174 184 166 200", 0xA66E30, 4, 0.55),
                .line("M73 92C74 84 77 78 82 74", 0xFFF6DD, 7, 0.8)
            ],
            face: (120, 103, 0.8), arms: [(65, 156), (175, 156)]
        ),
        .cashew: NutBody(
            palette: [0xFFF0C8, 0xF7D998, 0xDDAE62, 0xBB8740, 0xFFF7E0, 0x684019], width: 0.82,
            shell: "M130 48C172 48 205 92 205 138C205 186 164 213 114 213C72 213 38 199 36 170C34 147 54 135 76 136C94 136 101 124 96 106C87 76 98 48 130 48Z",
            marks: [
                .line("M104 78C102 90 108 102 107 114C106 128 98 138 86 142", 0xBB8740, 5, 0.45),
                .line("M164 66C172 72 178 80 182 88M78 190C86 194 94 195 102 195M150 190C160 186 168 180 174 172", 0xBB8740, 4, 0.5),
                .line("M115 70C117 64 121 61 126 60M50 164C52 157 58 152 65 150", 0xFFFDF2, 8, 0.9)
            ],
            face: (153, 124, 0.82), arms: [(42, 160), (199, 150)], stance: 114, sprout: (126, 53)
        ),
        .almond: NutBody(
            palette: [0xF3AC5C, 0xDD8839, 0xAE571B, 0x8C4214, 0xFFCB85, 0x4A220D], width: 0.8,
            shell: "M120 47C134 49 153 72 168 97C184 124 193 148 187 174C180 201 152 213 120 213C88 213 60 201 53 174C47 148 56 124 72 97C87 72 106 49 120 47Z",
            marks: [
                .line("M120 58C117 70 116 80 117 92M104 72C98 82 94 92 92 102M136 70C142 80 146 92 148 104M76 116C70 126 67 136 66 146M166 116C171 126 174 138 174 148M72 178C76 188 82 196 90 202M104 190C108 198 112 202 118 206M152 200C158 196 164 190 168 182M136 192C134 198 132 202 129 205", 0x8C4214, 4, 0.55),
                .line("M62 164L62 164M178 166L178 166M84 186L84 186M158 180L158 180M150 84L150 84", 0x8C4214, 6, 0.5),
                .line("M84 98C88 90 92 84 97 78M76 112L76 112", 0xFFE0B0, 8, 0.75)
            ],
            face: (120, 142, 0.9), arms: [(57, 150), (183, 150)]
        ),
        .hazelnut: NutBody(
            palette: [0xDE8448, 0xBC5B26, 0x7E3213, 0x5F220C, 0xF2A66C, 0x3C160A], width: 0.86,
            shell: "M120 47C132 60 152 63 171 79C193 98 204 121 202 147C199 187 162 213 120 213C78 213 41 187 38 147C36 121 47 98 69 79C88 63 108 60 120 47Z",
            marks: [
                .line("M100 72C84 90 74 112 72 138M140 72C156 90 166 112 168 138M176 88C188 104 193 124 192 144", 0x5F220C, 4, 0.5),
                .fill("M120 44C132 58 152 62 170 77L160 80L152 76L146 84L137 78L130 89L120 80L110 89L103 78L94 84L88 76L80 80L70 77C88 62 108 58 120 44Z", 0xE6BE8C),
                .fill("M50 186C64 178 76 181 86 176C98 180 108 174 120 177C132 174 142 180 154 176C164 181 176 178 190 186C176 206 148 216 120 216C92 216 64 206 50 186Z", 0xD9AC78),
                .line("M50 186C64 178 76 181 86 176C98 180 108 174 120 177C132 174 142 180 154 176C164 181 176 178 190 186", 0x3C160A, 5),
                .line("M84 190L90 198M104 188L107 200M120 187L120 201M136 188L133 200M156 190L150 198", 0x9C6B3C, 4, 0.6),
                .line("M58 112C62 102 68 95 75 89M53 126L53 126", 0xFFD3AC, 8, 0.7)
            ],
            face: (120, 133, 0.92), arms: [(44, 146), (196, 146)]
        ),
        .pecan: NutBody(
            palette: [0xE58447, 0xC45A26, 0x8A3413, 0x6B220B, 0xFFB27A, 0x3F150A], width: 0.82,
            shell: "M120 58C125 47 142 44 157 54C181 70 194 106 192 142C190 184 166 213 143 213C132 213 126 205 120 211C114 205 108 213 97 213C74 213 50 184 48 142C46 106 59 70 83 54C98 44 115 47 120 58Z",
            marks: [
                .fill("M109 52C106 74 106 94 110 110C116 115 124 115 130 110C134 94 134 74 131 52L120 60Z", 0x6B220B),
                .fill("M109 214C106 200 107 186 111 174C117 170 123 170 129 174C133 186 134 200 131 214L120 209Z", 0x6B220B),
                .line("M120 62L120 107M120 178L120 206", 0xC45A26, 6),
                .line("M88 66C76 82 82 92 74 104C66 118 70 126 64 138M152 66C164 82 158 92 166 104C174 118 170 126 176 138M66 158C72 170 70 178 80 190C84 196 86 200 92 204M174 158C168 170 170 178 160 190C156 196 154 200 148 204", 0x6B220B, 5.5, 0.8),
                .line("M94 68C90 78 92 86 90 96M145 68C149 78 147 86 149 96M58 128C60 118 62 110 66 100M92 184C94 192 96 196 100 200", 0xFFC392, 5, 0.65)
            ],
            face: (120, 141, 0.88), arms: [(53, 150), (187, 150)], sprout: (118, 60)
        ),
        .coconut: NutBody(
            palette: [0xB98254, 0x946036, 0x5F371B, 0x472510, 0xD9A878, 0x321808], width: 0.85,
            shell: "M120 50C170 50 204 87 204 132C204 181 168 213 120 213C72 213 36 181 36 132C36 87 70 50 120 50Z",
            marks: [
                .line("M92 62C72 80 58 104 54 132M148 62C168 80 182 104 186 132M58 150C62 172 74 190 90 202M182 150C178 172 166 190 150 202M108 192L110 206M130 190L128 207M84 176L92 192M158 176L150 192M70 104L64 122M172 106L178 124", 0x472510, 4, 0.6),
                .line("M80 78C70 90 62 102 58 114M164 80C172 90 180 104 183 114M100 196L104 208M142 194L138 207M66 166L74 182M176 168L168 182M120 196L120 208", 0xD9A878, 3.5, 0.6),
                .line("M97 77L103 73M137 73L143 77M118 89L122 89", 0x472510, 15),
                .line("M98 78L102 75M138 75L142 78M119 90L121 90", 0x2A1206, 9)
            ],
            fringe: [
                .line("M70 72C62 68 58 62 58 56M50 92C42 90 36 86 32 80M38 120C30 120 24 118 19 113M172 74C180 70 184 65 186 58M192 94C200 92 206 87 209 81M203 124C211 124 217 121 221 116M58 182C54 188 49 191 43 192M182 184C186 190 191 193 197 193", 0x6E4423, 4.2)
            ],
            face: (120, 142, 0.92), arms: [(41, 146), (199, 146)], sprout: (118, 54)
        )
    ]
}

extension Path {
    init(svg: String) {
        self.init()
        let scanner = Scanner(string: svg)
        scanner.charactersToBeSkipped = CharacterSet(charactersIn: " ,")
        var command: Character = "M"
        func point() -> CGPoint? {
            guard let x = scanner.scanDouble(), let y = scanner.scanDouble() else { return nil }
            return CGPoint(x: x, y: y)
        }
        while !scanner.isAtEnd {
            if let letter = scanner.scanCharacters(from: .letters)?.last { command = letter }
            if command == "Z" {
                closeSubpath()
                continue
            }
            guard let first = point() else { return }
            switch command {
            case "M": move(to: first)
            case "L": addLine(to: first)
            case "C":
                guard let second = point(), let end = point() else { return }
                addCurve(to: end, control1: first, control2: second)
            default: return
            }
        }
    }
}
