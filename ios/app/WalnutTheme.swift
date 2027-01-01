import SwiftUI
import UIKit

enum WalnutTheme {
    private static func dynamic(light: UInt32, dark: UInt32, alpha: CGFloat = 1.0) -> Color {
        Color(uiColor: UIColor { traits in
            let hex = traits.userInterfaceStyle == .dark ? dark : light
            let red = CGFloat((hex >> 16) & 0xFF) / 255.0
            let green = CGFloat((hex >> 8) & 0xFF) / 255.0
            let blue = CGFloat(hex & 0xFF) / 255.0
            return UIColor(red: red, green: green, blue: blue, alpha: alpha)
        })
    }

    static let canvas = dynamic(light: 0xF7F1E7, dark: 0x17120F)
    static let surface = dynamic(light: 0xFFFBF5, dark: 0x241C17)
    static let surfaceElevated = dynamic(light: 0xEFE6D8, dark: 0x30251F)
    static let stageTop = dynamic(light: 0xFFF7E9, dark: 0x2B211A)
    static let stageBottom = dynamic(light: 0xF2E5D1, dark: 0x1E1712)
    static let ink = dynamic(light: 0x251811, dark: 0xF6EFE5)
    static let inkMuted = dynamic(light: 0x6E5849, dark: 0xB8A697)
    static let accent = dynamic(light: 0xBC5D2A, dark: 0xE69A4F)
    static let accentSoft = dynamic(light: 0xF6E1CD, dark: 0x3D2A1D)
    static let sprout = dynamic(light: 0x4E8E2E, dark: 0x86CE58)
    static let sproutSoft = dynamic(light: 0xE6F2DC, dark: 0x24331D)
    static let border = dynamic(light: 0xDECDB9, dark: 0x3B2E26)
    static let userBubble = dynamic(light: 0x9F4B22, dark: 0xB55E2F)
    static let userBubbleText = Color(red: 1.0, green: 0.98, blue: 0.95)
    static let caution = dynamic(light: 0x9C5519, dark: 0xF0AD59)
    static let cautionSoft = dynamic(light: 0xFBF0DE, dark: 0x362717)
}
