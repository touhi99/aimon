import AppKit

enum LimitLevel {
    case calm, high, critical

    init(_ pct: Double) {
        self = pct >= 85 ? .critical : pct >= 60 ? .high : .calm
    }
}

struct BarGauge {
    let mark: String
    let week: Double?
    let session: Double?

    private static let side: CGFloat = 22
    private static let gap: CGFloat = 6
    private static let line: CGFloat = 2.25

    var key: String {
        mark + [week, session].map { $0.map { "\(Int($0.rounded()))" } ?? "-" }.joined(separator: "/")
    }

    static func image(_ gauges: [BarGauge]) -> NSImage {
        let width = CGFloat(gauges.count) * (side + gap) - gap
        return NSImage(size: NSSize(width: width, height: side), flipped: false) { _ in
            for (i, gauge) in gauges.enumerated() {
                gauge.draw(center: NSPoint(x: CGFloat(i) * (side + gap) + side / 2, y: side / 2))
            }
            return true
        }
    }

    private func draw(center: NSPoint) {
        drawRing(week, center: center, radius: 9.75)
        drawRing(session, center: center, radius: 6.5)
        let letter = NSAttributedString(string: mark, attributes: [
            .font: NSFont.systemFont(ofSize: 8, weight: .heavy), .foregroundColor: NSColor.labelColor,
        ])
        let size = letter.size()
        letter.draw(at: NSPoint(x: center.x - size.width / 2, y: center.y - size.height / 2))
    }

    private func drawRing(_ used: Double?, center: NSPoint, radius: CGFloat) {
        let track = NSBezierPath()
        track.appendArc(withCenter: center, radius: radius, startAngle: 0, endAngle: 360)
        track.lineWidth = Self.line
        NSColor.labelColor.withAlphaComponent(0.2).setStroke()
        track.stroke()
        guard let used, used > 0 else { return }
        let arc = NSBezierPath()
        arc.appendArc(withCenter: center, radius: radius,
                      startAngle: 90, endAngle: 90 - 360 * min(max(used, 3), 100) / 100, clockwise: true)
        arc.lineWidth = Self.line
        arc.lineCapStyle = .butt
        LimitLevel(used).barColor.setStroke()
        arc.stroke()
    }
}

extension LimitLevel {
    private static let calmGreen = NSColor(name: nil) { appearance in
        appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            ? NSColor(red: 0.20, green: 0.83, blue: 0.60, alpha: 1)
            : NSColor(red: 0.02, green: 0.50, blue: 0.33, alpha: 1)
    }

    var barColor: NSColor {
        switch self {
        case .calm: Self.calmGreen
        case .high: .systemOrange
        case .critical: .systemRed
        }
    }
}
