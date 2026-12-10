import AppKit
import SwiftUI

/// 根据十六进制色值构造 SwiftUI Color。
extension Color {
    init(hex: String) {
        let cleaned = hex.trimmingCharacters(in: CharacterSet.alphanumerics.inverted)
        var int: UInt64 = 0
        Scanner(string: cleaned).scanHexInt64(&int)
        let a, r, g, b: UInt64
        switch cleaned.count {
        case 6:
            (a, r, g, b) = (255, (int >> 16) & 0xFF, (int >> 8) & 0xFF, int & 0xFF)
        case 8:
            (a, r, g, b) = ((int >> 24) & 0xFF, (int >> 16) & 0xFF, (int >> 8) & 0xFF, int & 0xFF)
        default:
            (a, r, g, b) = (255, 242, 92, 102)
        }
        self.init(
            .sRGB,
            red: Double(r) / 255.0,
            green: Double(g) / 255.0,
            blue: Double(b) / 255.0,
            opacity: Double(a) / 255.0
        )
    }
}

/// 适配深色与浅色毛玻璃外观的动态配色盘（对齐 Windows 版深曜石珊瑚红视觉体系）。
struct StudioPalette: Sendable {
    let isDark: Bool

    var bgCanvas: Color { isDark ? Color(hex: "#CC0D0F14") : Color(hex: "#DCF4F5F8") }
    var bgHeader: Color { isDark ? Color(hex: "#BF13161D") : Color(hex: "#E6FFFFFF") }
    var bgSurface: Color { isDark ? Color(hex: "#BD171A23") : Color(hex: "#E0FFFFFF") }
    var bgSurfaceElevated: Color { isDark ? Color.white.opacity(0.085) : Color.black.opacity(0.045) }
    var bgInput: Color { isDark ? Color(hex: "#A8101218") : Color(hex: "#F2F8FAFC") }
    var bgCard: Color { isDark ? Color.white.opacity(0.045) : Color.white.opacity(0.72) }
    var bgCardHover: Color { isDark ? Color.white.opacity(0.085) : Color.white.opacity(0.9) }
    var borderHairline: Color { isDark ? Color.white.opacity(0.12) : Color(hex: "#220F172A") }
    var accentCoral: Color { Color(hex: "#F25C66") }
    var accentCoralHover: Color { Color(hex: "#FF6F7A") }
    var accentCoralSubtle: Color { Color(hex: "#26F25C66") }
    var textPrimary: Color { isDark ? Color(hex: "#F3F5F9") : Color(hex: "#18181B") }
    var textSecondary: Color { isDark ? Color(hex: "#9DA5B6") : Color(hex: "#52525B") }
    var textMuted: Color { isDark ? Color(hex: "#6B7385") : Color(hex: "#71717A") }
    var successGreen: Color { Color(hex: "#59C98D") }
    var warningAmber: Color { Color(hex: "#E9B86B") }
}

/// 包装 macOS 原生 `NSVisualEffectView` 以实现系统级毛玻璃半透明背景。
struct VisualEffectGlassView: NSViewRepresentable {
    let material: NSVisualEffectView.Material
    let blendingMode: NSVisualEffectView.BlendingMode
    let isDark: Bool

    func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.material = material
        view.blendingMode = blendingMode
        view.state = .active
        view.appearance = NSAppearance(named: isDark ? .darkAqua : .aqua)
        return view
    }

    func updateNSView(_ nsView: NSVisualEffectView, context: Context) {
        nsView.material = material
        nsView.blendingMode = blendingMode
        nsView.appearance = NSAppearance(named: isDark ? .darkAqua : .aqua)
    }
}

/// 扁平毛玻璃胶囊按钮样式。
struct StudioPillButtonStyle: ButtonStyle {
    let palette: StudioPalette
    var isActive: Bool = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 12, weight: .medium))
            .foregroundStyle(isActive ? palette.accentCoral : palette.textPrimary)
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(
                        configuration.isPressed
                            ? palette.bgSurfaceElevated.opacity(1.4)
                            : (isActive ? palette.accentCoralSubtle : palette.bgSurfaceElevated)
                    )
            )
            .overlay(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .stroke(isActive ? palette.accentCoral.opacity(0.85) : palette.borderHairline, lineWidth: 1)
            )
            .opacity(configuration.isPressed ? 0.92 : 1.0)
    }
}

/// 珊瑚红强调主操作按钮样式。
struct StudioPrimaryCoralButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 12, weight: .semibold))
            .foregroundStyle(Color.white)
            .padding(.horizontal, 12)
            .padding(.vertical, 5)
            .background(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(configuration.isPressed ? Color(hex: "#C84650") : Color(hex: "#E6F25C66"))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .stroke(Color.white.opacity(0.24), lineWidth: 1)
            )
    }
}

/// 3×5 站位矩阵单元格按钮样式。
struct StudioMatrixCellButtonStyle: ButtonStyle {
    let palette: StudioPalette

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 11, weight: .medium))
            .foregroundStyle(palette.textPrimary)
            .frame(maxWidth: .infinity)
            .padding(.vertical, 5)
            .background(
                RoundedRectangle(cornerRadius: 5, style: .continuous)
                    .fill(configuration.isPressed ? palette.accentCoral : palette.bgCard)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 5, style: .continuous)
                    .stroke(configuration.isPressed ? palette.accentCoral : palette.borderHairline, lineWidth: 1)
            )
    }
}
