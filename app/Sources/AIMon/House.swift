import AppKit
import SwiftUI

let emerald = Color(red: 0.20, green: 0.83, blue: 0.60)

extension Color {
    init(hex: UInt32) {
        self.init(
            red: Double((hex >> 16) & 0xff) / 255,
            green: Double((hex >> 8) & 0xff) / 255,
            blue: Double(hex & 0xff) / 255
        )
    }

    static let hBg = Color(hex: 0x0d1017)
    static let hSide = Color(hex: 0x090b10)
    static let hCardTop = Color(hex: 0x161b26)
    static let hCardBot = Color(hex: 0x11151f)
    static let hLine = Color.white.opacity(0.075)
    static let hLineStrong = Color.white.opacity(0.14)
    static let hInk = Color(hex: 0xf3f5f8)
    static let hSoft = Color(hex: 0xb6bfce)
    static let hMut = Color(hex: 0x768096)
    static let hSky = Color(hex: 0x38bdf8)
    static let hViolet = Color(hex: 0xa78bfa)
    static let hAmber = Color(hex: 0xfbbf24)
    static let hOrange = Color(hex: 0xfb923c)
    static let hRose = Color(hex: 0xfb7185)
}

struct HousePanel: ViewModifier {
    var radius: CGFloat = 18
    var accent: Color?

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
        content
            .background(
                LinearGradient(
                    colors: [Color.hCardTop, Color.hCardBot],
                    startPoint: .top,
                    endPoint: .bottom
                ),
                in: shape
            )
            .overlay(
                shape.strokeBorder(
                    LinearGradient(
                        colors: [
                            (accent ?? Color.white).opacity(accent == nil ? 0.11 : 0.42),
                            (accent ?? Color.white).opacity(accent == nil ? 0.04 : 0.14),
                        ],
                        startPoint: .top,
                        endPoint: .bottom
                    ),
                    lineWidth: accent == nil ? 1 : 1.2
                )
            )
            .shadow(color: Color.black.opacity(0.28), radius: 14, y: 6)
    }
}

extension View {
    func housePanel(_ radius: CGFloat = 18, accent: Color? = nil) -> some View {
        modifier(HousePanel(radius: radius, accent: accent))
    }
}

struct HouseRing<Center: View>: View {
    var value: Double
    var colors: [Color] = [emerald, Color.hSky]
    var size: CGFloat = 148
    var stroke: CGFloat = 12
    @ViewBuilder var center: Center

    var body: some View {
        let clamped = max(0.015, min(1, value))
        ZStack {
            Circle().stroke(Color.white.opacity(0.065), lineWidth: stroke)
            Circle()
                .trim(from: 0, to: clamped)
                .stroke(
                    AngularGradient(
                        colors: colors,
                        center: .center,
                        startAngle: .degrees(0),
                        endAngle: .degrees(360 * clamped)
                    ),
                    style: StrokeStyle(lineWidth: stroke, lineCap: .round)
                )
                .rotationEffect(.degrees(-90))
                .shadow(color: (colors.first ?? emerald).opacity(0.35), radius: 8)
            center
        }
        .frame(width: size, height: size)
    }
}

struct Glow: View {
    var color: Color = emerald
    var secondary: Color = .hSky

    var body: some View {
        ZStack {
            RadialGradient(
                colors: [color.opacity(0.11), .clear],
                center: UnitPoint(x: 0.18, y: -0.10),
                startRadius: 0,
                endRadius: 520
            )
            RadialGradient(
                colors: [secondary.opacity(0.07), .clear],
                center: UnitPoint(x: 0.88, y: 0.02),
                startRadius: 0,
                endRadius: 420
            )
        }
        .allowsHitTesting(false)
    }
}

struct StatusDot: View {
    var color: Color
    var size: CGFloat = 8
    var glowing: Bool = false

    var body: some View {
        ZStack {
            if glowing {
                Circle()
                    .fill(color.opacity(0.24))
                    .frame(width: size * 2.1, height: size * 2.1)
            }
            Circle()
                .fill(color)
                .frame(width: size, height: size)
                .shadow(color: glowing ? color.opacity(0.75) : .clear, radius: 4)
        }
        .frame(width: size * 2.1, height: size * 2.1)
    }
}

struct AppMark: View {
    var size: CGFloat = 1024

    var body: some View {
        let s = size
        ZStack {
            RoundedRectangle(cornerRadius: s * 0.225, style: .continuous)
                .fill(
                    LinearGradient(
                        colors: [Color(hex: 0x162226), Color(hex: 0x080b10)],
                        startPoint: .top,
                        endPoint: .bottom
                    )
                )
            RadialGradient(
                colors: [emerald.opacity(0.30), .clear],
                center: .center,
                startRadius: 0,
                endRadius: s * 0.44
            )
            .clipShape(RoundedRectangle(cornerRadius: s * 0.225, style: .continuous))
            Circle()
                .stroke(Color.white.opacity(0.09), lineWidth: s * 0.085)
                .frame(width: s * 0.56, height: s * 0.56)
            Circle()
                .trim(from: 0, to: 0.72)
                .stroke(
                    AngularGradient(
                        colors: [emerald, Color.hSky, Color.hAmber],
                        center: .center,
                        startAngle: .degrees(0),
                        endAngle: .degrees(260)
                    ),
                    style: StrokeStyle(lineWidth: s * 0.085, lineCap: .round)
                )
                .rotationEffect(.degrees(-90))
                .frame(width: s * 0.56, height: s * 0.56)
                .shadow(color: emerald.opacity(0.55), radius: s * 0.03)
            Circle()
                .fill(emerald)
                .frame(width: s * 0.12, height: s * 0.12)
                .shadow(color: emerald, radius: s * 0.04)
        }
        .frame(width: s, height: s)
    }
}

struct Label13: View {
    let text: String
    var trailing: String?

    init(_ text: String, trailing: String? = nil) {
        self.text = text
        self.trailing = trailing
    }

    var body: some View {
        HStack {
            Text(text)
                .font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(Color.hMut)
            Spacer()
            if let trailing {
                Text(trailing)
                    .font(.system(size: 11.5))
                    .foregroundStyle(Color.hMut)
            }
        }
    }
}

struct SectionTitle: View {
    let text: String
    var count: Int?
    var tint: Color = .hMut

    var body: some View {
        HStack(spacing: 8) {
            Text(text.uppercased())
                .font(.system(size: 11, weight: .semibold))
                .tracking(0.8)
                .foregroundStyle(Color.hMut)
            if let count {
                Text("\(count)")
                    .font(.system(size: 11, weight: .semibold))
                    .monospacedDigit()
                    .foregroundStyle(tint)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 1)
                    .background(tint.opacity(0.14), in: Capsule())
            }
        }
    }
}

struct Pill: View {
    let text: String
    var tint: Color = .hSoft
    var icon: String?

    var body: some View {
        HStack(spacing: 4.5) {
            if let icon {
                Image(systemName: icon)
                    .font(.system(size: 10, weight: .semibold))
            }
            if !text.isEmpty {
                Text(text).lineLimit(1)
            }
        }
        .font(.system(size: 11.5, weight: .medium))
        .monospacedDigit()
        .foregroundStyle(tint)
        .padding(.horizontal, text.isEmpty ? 7 : 8.5)
        .frame(height: 23)
        .background(tint.opacity(0.13), in: Capsule())
        .overlay(Capsule().strokeBorder(tint.opacity(0.18), lineWidth: 0.7))
    }
}

struct ActionChip: View {
    let label: String
    let icon: String
    var tint: Color = .hInk
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                Image(systemName: icon)
                    .font(.system(size: 11, weight: .semibold))
                Text(label)
                    .font(.system(size: 12, weight: .medium))
            }
            .foregroundStyle(tint)
            .padding(.horizontal, 11)
            .frame(height: 28)
            .background(
                (hover ? tint.opacity(0.18) : Color.white.opacity(0.06)),
                in: RoundedRectangle(cornerRadius: 8, style: .continuous)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .strokeBorder(tint.opacity(hover ? 0.45 : 0.14), lineWidth: 1)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.fullArea)
        .onHover { hover = $0 }
    }
}

struct FullAreaButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .contentShape(Rectangle())
            .opacity(!isEnabled ? 0.5 : configuration.isPressed ? 0.75 : 1)
    }
}

extension ButtonStyle where Self == FullAreaButtonStyle {
    static var fullArea: FullAreaButtonStyle { FullAreaButtonStyle() }
}

struct LoadNote: View {
    @ObservedObject var store: Store
    let key: String
    let waiting: String
    let retry: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Text(store.failedLoads.contains(key) ? "Could not be read." : waiting).foregroundStyle(Color.hMut)
            if store.failedLoads.contains(key) {
                Button("Try again", action: retry).buttonStyle(.fullArea).foregroundStyle(Color.hInk)
            }
        }
        .font(.system(size: 13)).padding(.vertical, 8)
    }
}

struct CloseButton: View {
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: "xmark")
                .font(.system(size: 11, weight: .bold))
                .foregroundStyle(Color.hSoft)
                .frame(width: 26, height: 26)
                .background(Color.white.opacity(0.07), in: Circle())
                .contentShape(Circle())
        }
        .buttonStyle(.fullArea)
    }
}

struct HoverRow: ViewModifier {
    var on: Bool
    @State private var hover = false

    func body(content: Content) -> some View {
        content
            .background(
                Color.white.opacity(on ? 0.08 : hover ? 0.045 : 0),
                in: RoundedRectangle(cornerRadius: 10, style: .continuous)
            )
            .contentShape(Rectangle())
            .onHover { hover = $0 }
    }
}

extension View {
    func hoverRow(_ on: Bool = false) -> some View {
        modifier(HoverRow(on: on))
    }
}

@MainActor
enum AppIconCache {
    private static var icons: [String: NSImage] = [:]

    static func icon(for path: String) -> NSImage {
        if let cached = icons[path] {
            return cached
        }
        let img = NSWorkspace.shared.icon(forFile: path)
        img.size = NSSize(width: 32, height: 32)
        icons[path] = img
        return img
    }
}
