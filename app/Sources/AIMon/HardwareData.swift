import Foundation
import SwiftUI

struct HardwareHistory: Codable, Equatable {
    struct Point: Codable, Equatable {
        var ts: Int
        var system_w: Double?
        var gpu_w: Double?
        var apps_w: Double?
        var cpu_pct: Double?
        var mem_used: Double?
        var mem_compressed: Double?
        var read_rate: Double?
        var write_rate: Double?
        var battery_pct: Double?
        var date: Date { Date(timeIntervalSince1970: Double(ts)) }
    }
    struct App: Codable, Equatable, Identifiable {
        var name: String
        var gpu_j: Double
        var cpu_j: Double
        var mem: Double
        var written: Double
        var id: String { name }
    }
    struct FanRun: Codable, Equatable, Identifiable {
        var start: Int
        var stop: Int
        var peak_rpm: Double
        var mean_w: Double
        var cause: String?
        var model: String?
        var id: Int { start }
        var span: String { "\(Fmt.clock(start)) to \(Fmt.clock(stop))" }
        var who: String {
            guard let cause else { return "no single app" }
            return model.map { "\(cause) running \($0)" } ?? cause
        }
    }
    struct Energy: Codable, Equatable {
        var system_j: Double
        var gpu_j: Double
        var apps_j: Double
    }
    var from: Int
    var to: Int
    var step: Int
    var energy: Energy
    var points: [Point]
    var apps: [App]
    var fans: [FanRun]
}

enum HardwareTile: String, CaseIterable, Identifiable {
    case heat, gpu, cpu, memory, ssd, battery
    var id: String { rawValue }
    var label: String {
        switch self {
        case .heat: "Heat"
        case .gpu: "GPU"
        case .cpu: "CPU"
        case .memory: "Memory"
        case .ssd: "SSD"
        case .battery: "Battery"
        }
    }
    var icon: String {
        switch self {
        case .heat: "thermometer.medium"
        case .gpu: "cube.transparent"
        case .cpu: "cpu"
        case .memory: "memorychip"
        case .ssd: "internaldrive"
        case .battery: "battery.75percent"
        }
    }
    var tint: Color {
        switch self {
        case .heat, .gpu: .hOrange
        case .cpu: .hSky
        case .memory: .hViolet
        case .ssd: Color(hex: 0x2dd4bf)
        case .battery: emerald
        }
    }
}

extension HardwareReading {
    static let mainCauseShare = 0.5
    static let driveLow = 100e9
    static let driveCritical = 50e9

    var fanOn: Bool { (fan ?? 0) > 0 }
    var slowed: Bool { thermal == .serious || thermal == .critical }
    var mainCause: AppLoad? {
        let traced = (gpuWatts ?? 0) + appWatts
        guard let top = topApp, traced > 0 else { return nil }
        return top.joules / seconds / traced >= Self.mainCauseShare ? top : nil
    }
    var memoryWord: String { memoryPressure >= 4 ? "Full" : memoryPressure >= 2 ? "Tight" : "OK" }
    var heatTint: Color { slowed ? .hRose : thermal == .fair ? .hAmber : .hInk }
    var memoryTint: Color { memoryPressure >= 4 ? .hRose : memoryPressure >= 2 ? .hAmber : .hInk }
    var driveTint: Color { driveFree < Self.driveCritical ? .hRose : driveFree < Self.driveLow ? .hAmber : .hInk }
    var batteryTint: Color { (battery?.health ?? 100) < 80 ? .hAmber : .hInk }

    var warnings: [Attention] {
        var out: [Attention] = []
        if slowed {
            out.append(Attention(level: .red, text: "The Mac is slowing down from heat", detail: topApp.map { "\($0.name) uses the most power" } ?? "", page: 8, project: HardwareTile.heat.rawValue))
        }
        if memoryPressure >= 4 {
            let largest = apps.max { $0.memory < $1.memory }
            out.append(Attention(level: .red, text: "Memory is full", detail: largest.map { "\($0.name) holds \(Fmt.memory($0.memory))" } ?? "", page: 8, project: HardwareTile.memory.rawValue))
        }
        if driveTotal > 0, driveFree < Self.driveCritical {
            out.append(Attention(level: .red, text: "SSD almost full", detail: "\(Fmt.size(driveFree)) free", page: 8, project: HardwareTile.ssd.rawValue))
        }
        return out
    }
}

extension Fmt {
    private static let clockFmt: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "HH:mm"
        return f
    }()
    private static let dayClockFmt: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "EEE HH:mm"
        return f
    }()

    static func clock(_ ts: Int) -> String {
        let date = Date(timeIntervalSince1970: Double(ts))
        return (Calendar.current.isDateInToday(date) ? clockFmt : dayClockFmt).string(from: date)
    }

    static func watts(_ w: Double?) -> String {
        guard let w else { return "–" }
        return w < 10 ? String(format: "%.1f W", w) : "\(Int(w.rounded())) W"
    }

    static func size(_ bytes: Double) -> String {
        if bytes >= 1e12 { return String(format: "%.1f TB", bytes / 1e12) }
        if bytes >= 1e10 { return "\(Int((bytes / 1e9).rounded())) GB" }
        if bytes >= 1e9 { return String(format: "%.1f GB", bytes / 1e9) }
        if bytes >= 1e6 { return "\(Int((bytes / 1e6).rounded())) MB" }
        return "\(Int((bytes / 1e3).rounded())) KB"
    }

    static func memory(_ bytes: Double) -> String {
        let gib = bytes / 1_073_741_824
        return gib >= 10 ? "\(Int(gib.rounded())) GB" : gib >= 1 ? String(format: "%.1f GB", gib) : "\(Int((gib * 1024).rounded())) MB"
    }

    static func share(_ part: Double, _ whole: Double) -> String {
        guard whole > 0 else { return "–" }
        let pct = part / whole * 100
        return pct < 1 ? "<1%" : "\(Int(pct.rounded()))%"
    }
}
