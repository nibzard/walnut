import SwiftUI
import UIKit

enum WalnutTheme {
    static func dynamic(light: UInt32, dark: UInt32, deepens: Bool = false) -> Color {
        Color(uiColor: UIColor { traits in
            let hex = traits.userInterfaceStyle == .dark ? dark : light
            let scale = deepens && traits.accessibilityContrast == .high ? 0.72 / 255.0 : 1 / 255.0
            return UIColor(
                red: CGFloat((hex >> 16) & 0xFF) * scale,
                green: CGFloat((hex >> 8) & 0xFF) * scale,
                blue: CGFloat(hex & 0xFF) * scale,
                alpha: 1
            )
        })
    }

    static let canvas = dynamic(light: 0xF7F1E7, dark: 0x17120F)
    static let surface = dynamic(light: 0xFFFBF5, dark: 0x241C17)
    static let surfaceElevated = dynamic(light: 0xEFE6D8, dark: 0x30251F)
    static let pill = dynamic(light: 0xFFFBF5, dark: 0x3A2E27)
    static let ink = dynamic(light: 0x251811, dark: 0xF6EFE5)
    static let inkMuted = dynamic(light: 0x6E5849, dark: 0xB8A697)
    static let glow = dynamic(light: 0xBC5D2A, dark: 0xE69A4F)
    static let sprout = dynamic(light: 0x4E8E2E, dark: 0x86CE58)
    static let sproutSoft = dynamic(light: 0xE6F2DC, dark: 0x24331D)
    static let border = dynamic(light: 0xDECDB9, dark: 0x3B2E26)
    static let onTint = Color(red: 1.0, green: 0.98, blue: 0.95)
    static let caution = dynamic(light: 0x9C5519, dark: 0xF0AD59)
    static let cautionSoft = dynamic(light: 0xFBF0DE, dark: 0x362717)
}

struct NutTint: Equatable, Sendable {
    let name: String
    let fill: Color
    let wash: Color

    private init(_ name: String, light: UInt32, dark: UInt32, washLight: UInt32, washDark: UInt32) {
        self.name = name
        fill = WalnutTheme.dynamic(light: light, dark: dark, deepens: true)
        wash = WalnutTheme.dynamic(light: washLight, dark: washDark)
    }

    static let all = [
        NutTint("Russet", light: 0x784731, dark: 0x82533E, washLight: 0xEFE7DC, washDark: 0x241A15),
        NutTint("Ochre", light: 0x6C501F, dark: 0x765B30, washLight: 0xEFE7DB, washDark: 0x221B13),
        NutTint("Pine", light: 0x25624B, dark: 0x366D56, washLight: 0xEAE8DE, washDark: 0x1B1D18),
        NutTint("Slate", light: 0x295A7B, dark: 0x396684, washLight: 0xEBE8E1, washDark: 0x1B1C1D),
        NutTint("Fig", light: 0x714462, dark: 0x7B506D, washLight: 0xEFE7DF, washDark: 0x23191A)
    ]
}

struct PrimaryButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.headline)
            .multilineTextAlignment(.center)
            .foregroundStyle(WalnutTheme.canvas)
            .padding(.horizontal, 28)
            .padding(.vertical, 12)
            .frame(minHeight: 50)
            .background(WalnutTheme.ink.opacity(isEnabled ? 1 : 0.35), in: Capsule())
            .opacity(configuration.isPressed ? 0.75 : 1)
    }
}
