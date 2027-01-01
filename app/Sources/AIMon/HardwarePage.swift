import Charts
import SwiftUI

struct HardwarePage: View {
    @ObservedObject var store: Store
    @ObservedObject var nav: Nav
    @State private var hovered: Date?

    private let ranges: [(days: Int, label: String)] = [(1, "1 hour"), (24, "24 hours"), (168, "7 days")]
    private let rest = Color(hex: 0x64748b)

    var body: some View {
        if let hw = store.hardware {
            VStack(alignment: .leading, spacing: 18) {
                answer(hw)
                HStack(spacing: 10) {
                    ForEach(HardwareTile.allCases.filter { $0 != .battery || hw.battery != nil }) { tile($0, hw) }
                }
                historyPanel(hw)
                appsPanel
            }
        } else {
            Text("Reading the sensors…")
                .font(.system(size: 14))
                .foregroundStyle(Color.hMut)
                .frame(maxWidth: .infinity, minHeight: 240)
        }
    }

    private func answer(_ hw: HardwareReading) -> some View {
        let words = answerWords(hw)
        return HStack(alignment: .center, spacing: 14) {
            Image(systemName: hw.fanOn || hw.slowed ? "fan.fill" : "leaf.fill")
                .font(.system(size: 20, weight: .semibold))
                .foregroundStyle(hw.slowed ? Color.hRose : hw.fanOn ? Color.hOrange : emerald)
                .frame(width: 44, height: 44)
                .background((hw.slowed ? Color.hRose : hw.fanOn ? Color.hOrange : emerald).opacity(0.14), in: Circle())
            VStack(alignment: .leading, spacing: 3) {
                Text(words.title).font(.system(size: 20, weight: .semibold)).foregroundStyle(Color.hInk)
                Text(words.detail).font(.system(size: 13)).foregroundStyle(Color.hSoft)
            }
        }
    }

    private func answerWords(_ hw: HardwareReading) -> (title: String, detail: String) {
        let runs = store.hardwareHistory?.fans ?? []
        let using = hw.topApp.map { "\($0.name) is using the most power right now: \(Fmt.watts($0.joules / hw.seconds)) of \(Fmt.watts(hw.systemWatts))." } ?? ""
        if hw.slowed { return ("The Mac is slowing down to cool off", using) }
        if hw.fanOn {
            let current = runs.last.flatMap { Double($0.stop) > Date().timeIntervalSince1970 - 180 ? $0.cause : nil }
            guard let cause = current ?? hw.mainCause?.name else { return ("The fan is on, and no single app stands out", using) }
            return ("The fan is on because of \(cause)", using)
        }
        let past = runs.last.map { "The fan last ran \($0.span), mostly for \($0.who)." } ?? "The fan has not run since recording started."
        return (hw.thermal == .fair ? "Warm, with the fan off" : "Cool and quiet", past)
    }

    private func tile(_ t: HardwareTile, _ hw: HardwareReading) -> some View {
        let on = nav.tile == t
        let words = tileWords(t, hw)
        return Button { nav.tile = t } label: {
            VStack(alignment: .leading, spacing: 7) {
                HStack(spacing: 6) {
                    Image(systemName: t.icon).font(.system(size: 11.5, weight: .semibold)).foregroundStyle(on ? t.tint : Color.hMut)
                    Text(t.label).font(.system(size: 12.5, weight: .medium)).foregroundStyle(on ? Color.hInk : Color.hSoft)
                }
                Text(words.value)
                    .font(.system(size: 21, weight: .semibold)).monospacedDigit()
                    .foregroundStyle(words.tint).lineLimit(1).minimumScaleFactor(0.7)
                gauge(t, hw).frame(height: 18)
                Text(words.detail).font(.system(size: 11.5)).foregroundStyle(Color.hMut).lineLimit(1).truncationMode(.tail)
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .housePanel(14, accent: on ? t.tint : nil)
            .contentShape(Rectangle())
        }
        .buttonStyle(.fullArea)
        .help(words.detail)
    }

    private func tileWords(_ t: HardwareTile, _ hw: HardwareReading) -> (value: String, detail: String, tint: Color) {
        switch t {
        case .heat:
            return (Fmt.watts(hw.systemWatts), hw.fanOn ? "Fan on" : hw.fan == nil ? hw.chip.map { "\(Int($0))°C" } ?? "" : "Fan off", hw.heatTint)
        case .gpu:
            let top = hw.apps.max { $0.gpuJoules < $1.gpuJoules }
            return (Fmt.watts(hw.gpuWatts), top.map { $0.gpuJoules > 0 ? $0.name : "Idle" } ?? "Idle", .hInk)
        case .cpu:
            let top = hw.apps.max { $0.cpuJoules < $1.cpuJoules }
            return ("\(Int((hw.cpu ?? 0).rounded()))%", top.map(\.name) ?? "Idle", .hInk)
        case .memory:
            let left = hw.memoryPressure >= 4 ? "Close something" : hw.memoryPressure >= 2 ? "Tight, swapping" : "\(Fmt.memory(hw.memoryTotal - hw.memoryUsed)) to spare"
            return (Fmt.memory(hw.memoryUsed), left, hw.memoryTint)
        case .ssd:
            return (Fmt.size(hw.driveFree), "free of \(Fmt.size(hw.driveTotal))", hw.driveTint)
        case .battery:
            return ("\(Int(hw.battery?.percent ?? 0))%", hw.battery?.plugged == true ? "Plugged in" : "On battery", hw.batteryTint)
        }
    }

    @ViewBuilder
    private func gauge(_ t: HardwareTile, _ hw: HardwareReading) -> some View {
        switch t {
        case .heat: spark(store.hardwareTrail.map { $0.systemWatts ?? 0 }, t.tint, floor: 20)
        case .gpu: spark(store.hardwareTrail.map { $0.gpuWatts ?? 0 }, t.tint, floor: 10)
        case .cpu: spark(store.hardwareTrail.map { $0.cpu ?? 0 }, t.tint, floor: 50)
        case .memory: fill(hw.memoryUsed / max(hw.memoryTotal, 1), t.tint)
        case .ssd: fill(1 - hw.driveFree / max(hw.driveTotal, 1), t.tint)
        case .battery: fill((hw.battery?.percent ?? 0) / 100, t.tint)
        }
    }

    private func spark(_ values: [Double], _ tint: Color, floor: Double) -> some View {
        GeometryReader { g in
            let top = max(floor, values.max() ?? 0)
            Path { p in
                for (i, v) in values.enumerated() {
                    let x = g.size.width * (1 - CGFloat(values.count - 1 - i) / 59)
                    let y = g.size.height * (1 - v / top)
                    if i == 0 { p.move(to: CGPoint(x: x, y: y)) } else { p.addLine(to: CGPoint(x: x, y: y)) }
                }
            }
            .stroke(tint, style: StrokeStyle(lineWidth: 1.6, lineCap: .round, lineJoin: .round))
        }
    }

    private func fill(_ share: Double, _ tint: Color) -> some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                Capsule().fill(Color.white.opacity(0.07))
                Capsule().fill(tint).frame(width: max(5, g.size.width * min(max(share, 0), 1)))
            }
            .frame(height: 5)
            .frame(maxHeight: .infinity)
        }
    }

    private struct Band: Identifiable {
        var id: String
        var segment: Int
        var date: Date
        var low: Double
        var high: Double
        var kind: String
    }

    private var kinds: [(name: String, color: Color)] {
        switch nav.tile {
        case .heat: [("GPU", .hOrange), ("Apps on the CPU", .hSky), ("Memory chips, screen and system", rest)]
        case .gpu: [("GPU", .hOrange)]
        case .cpu: [("CPU", .hSky)]
        case .memory: [("In use", .hViolet), ("Compressed", .hAmber)]
        case .ssd: [("Written", Color(hex: 0x2dd4bf)), ("Read", rest)]
        case .battery: [("Charge", emerald)]
        }
    }

    private func values(_ p: HardwareHistory.Point) -> [Double]? {
        switch nav.tile {
        case .heat:
            guard let all = p.system_w else { return nil }
            let gpu = p.gpu_w ?? 0, apps = p.apps_w ?? 0
            return [gpu, apps, max(0, all - gpu - apps)]
        case .gpu: return p.gpu_w.map { [$0] }
        case .cpu: return p.cpu_pct.map { [$0] }
        case .memory:
            let packed = p.mem_compressed ?? 0
            return p.mem_used.map { [($0 - packed) / 1_073_741_824, packed / 1_073_741_824] }
        case .ssd: return p.write_rate.map { [$0 / 1e6, (p.read_rate ?? 0) / 1e6] }
        case .battery: return p.battery_pct.map { [$0] }
        }
    }

    private func bands(_ h: HardwareHistory) -> [Band] {
        var out: [Band] = []
        var segment = 0
        var previous: Int?
        for p in h.points {
            guard let parts = values(p) else { continue }
            if let previous, p.ts - previous > h.step * 5 / 2 { segment += 1 }
            previous = p.ts
            var low = 0.0
            for (kind, v) in zip(kinds, parts) {
                out.append(Band(id: "\(p.ts)\(kind.name)", segment: segment, date: p.date, low: low, high: low + v, kind: kind.name))
                low += v
            }
        }
        return out
    }

    private var unit: String {
        switch nav.tile {
        case .heat, .gpu: "W"
        case .cpu, .battery: "%"
        case .memory: "GB"
        case .ssd: "MB/s"
        }
    }

    private func facts(_ hw: HardwareReading) -> [String] {
        switch nav.tile {
        case .heat: [hw.chip.map { "Chip \(Int($0.rounded()))°C" }, hw.fan.map { $0 > 0 ? "Fan \(Int($0)) of \(Int(hw.fanMax ?? 0)) rpm" : "Fan off" }].compactMap(\.self)
        case .gpu: [hw.gpu.map { "\(Int($0))% busy" }].compactMap(\.self)
        case .cpu: ["\(ProcessInfo.processInfo.processorCount) cores"]
        case .memory: ["\(Fmt.memory(hw.memoryTotal)) in total", "\(Fmt.memory(hw.swap)) in swap"]
        case .ssd: [hw.writeRate.map { "Writing \(Fmt.size($0))/s" }, hw.drive.map { "\(Int($0.rounded()))°C" }, hw.driveWorn.map { "\($0)% worn" }, hw.driveWritten.map { "\(Fmt.size($0)) written in its life" }].compactMap(\.self)
        case .battery: hw.battery.map { ["Health \(Int($0.health.rounded()))%", "\($0.cycles) charge cycles"] } ?? []
        }
    }

    private func historyPanel(_ hw: HardwareReading) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 8) {
                Text(nav.tile.label).font(.system(size: 15, weight: .semibold)).foregroundStyle(Color.hInk)
                ForEach(facts(hw), id: \.self) { Pill(text: $0) }
                Spacer()
                RangePicker(options: ranges, value: store.hardwareHours) { store.setHardwareHours($0) }
            }
            if let h = store.hardwareHistory, h.points.count > 1 {
                chart(h, hw)
                legend
                if nav.tile == .heat { fanRuns(h) }
            } else {
                Text("The chart fills in as the Mac is used. The first points appear after two minutes.")
                    .font(.system(size: 13)).foregroundStyle(Color.hMut)
                    .frame(maxWidth: .infinity, minHeight: 230)
            }
        }
        .padding(18)
        .housePanel()
    }

    private func chart(_ h: HardwareHistory, _ hw: HardwareReading) -> some View {
        let data = bands(h)
        let first = h.points.first?.ts ?? h.from
        let start = Date(timeIntervalSince1970: Double(max(h.from, first - (h.to - first) / 20)))
        let end = Date(timeIntervalSince1970: Double(h.to))
        let peak = data.map(\.high).max() ?? 1
        let top: Double = switch nav.tile {
        case .memory: hw.memoryTotal / 1_073_741_824
        case .battery, .cpu: 100
        case .heat: max(20, peak * 1.2)
        default: max(5, peak * 1.15)
        }
        return Chart {
            if nav.tile == .heat {
                ForEach(h.fans.filter { $0.stop > Int(start.timeIntervalSince1970) }) { run in
                    RectangleMark(
                        xStart: .value("Start", max(start, Date(timeIntervalSince1970: Double(run.start)))),
                        xEnd: .value("End", min(end, Date(timeIntervalSince1970: Double(run.stop)))),
                        yStart: .value("Low", 0), yEnd: .value("High", top)
                    )
                    .foregroundStyle(Color.hRose.opacity(store.fanRun?.id == run.id ? 0.22 : 0.11))
                    .annotation(position: .overlay, alignment: .top) {
                        if run.stop - run.start > (h.to - first) / 12 {
                            Text("Fan on, \(run.cause ?? "mixed")").font(.system(size: 11, weight: .medium)).foregroundStyle(Color.hRose).padding(.top, 4)
                        }
                    }
                }
            }
            ForEach(data) { b in
                AreaMark(x: .value("Time", b.date), yStart: .value("Low", b.low), yEnd: .value("High", b.high), series: .value("Part", "\(b.kind)\(b.segment)"))
                    .foregroundStyle((kinds.first { $0.name == b.kind }?.color ?? rest).opacity(0.72))
                    .interpolationMethod(.monotone)
            }
            if let p = point(at: hovered, h) {
                RuleMark(x: .value("Time", p.date))
                    .foregroundStyle(Color.white.opacity(0.35))
                    .annotation(position: .top, overflowResolution: .init(x: .fit(to: .chart), y: .fit(to: .chart))) { readout(p) }
            }
        }
        .chartLegend(.hidden)
        .chartXScale(domain: start...end)
        .chartYScale(domain: 0...top)
        .chartXSelection(value: $hovered)
        .chartXAxis {
            AxisMarks(preset: .aligned, values: .automatic(desiredCount: 6)) { _ in
                AxisGridLine().foregroundStyle(Color.white.opacity(0.04))
                AxisValueLabel(format: store.hardwareHours > 24 ? .dateTime.weekday().hour() : .dateTime.hour().minute()).foregroundStyle(Color.hMut)
            }
        }
        .chartYAxis {
            AxisMarks(position: .leading, values: .automatic(desiredCount: 4)) { v in
                AxisGridLine().foregroundStyle(Color.white.opacity(0.06))
                AxisValueLabel { Text("\(Int(v.as(Double.self) ?? 0)) \(unit)").font(.system(size: 11)).foregroundStyle(Color.hMut) }
            }
        }
        .frame(height: 230)
    }

    private func point(at date: Date?, _ h: HardwareHistory) -> HardwareHistory.Point? {
        guard let date else { return nil }
        let ts = Int(date.timeIntervalSince1970)
        return h.points.min { abs($0.ts - ts) < abs($1.ts - ts) }.flatMap { abs($0.ts - ts) <= h.step * 2 ? $0 : nil }
    }

    private func readout(_ p: HardwareHistory.Point) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(Fmt.clock(p.ts)).font(.system(size: 11, weight: .semibold)).foregroundStyle(Color.hInk)
            ForEach(Array(zip(kinds, values(p) ?? [])), id: \.0.name) { kind, v in
                HStack(spacing: 6) {
                    Circle().fill(kind.color).frame(width: 6, height: 6)
                    Text(kind.name).foregroundStyle(Color.hSoft)
                    Text(v < 10 ? String(format: "%.1f %@", v, unit) : "\(Int(v.rounded())) \(unit)").foregroundStyle(Color.hInk).monospacedDigit()
                }
                .font(.system(size: 11))
            }
        }
        .padding(8)
        .background(Color.hSide, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(Color.hLineStrong, lineWidth: 1))
    }

    private var legend: some View {
        HStack(spacing: 16) {
            ForEach(kinds, id: \.name) { kind in
                HStack(spacing: 6) {
                    Circle().fill(kind.color).frame(width: 7, height: 7)
                    Text(kind.name)
                }
            }
            Spacer()
            if nav.tile == .heat { Text("Heat comes from power, not from how full memory is.") }
        }
        .font(.system(size: 12))
        .foregroundStyle(Color.hMut)
    }

    @ViewBuilder
    private func fanRuns(_ h: HardwareHistory) -> some View {
        let runs = h.fans.filter { $0.stop > h.from }.suffix(3).reversed()
        if !runs.isEmpty {
            HStack(spacing: 8) {
                Text("When the fan ran").font(.system(size: 12)).foregroundStyle(Color.hMut)
                ForEach(Array(runs)) { run in
                    ActionChip(label: "\(run.span), \(run.cause ?? "mixed")", icon: "fan.fill", tint: store.fanRun?.id == run.id ? .hOrange : .hInk) {
                        store.showFanRun(store.fanRun?.id == run.id ? nil : run)
                    }
                    .help("\(run.who), \(Fmt.watts(run.mean_w)) on average, up to \(Int(run.peak_rpm)) rpm")
                }
            }
        }
    }

    private struct Row: Identifiable {
        var name: String
        var amount: Double
        var text: String
        var color: Color
        var id: String { name }
    }

    private func rows(_ h: HardwareHistory) -> [Row] {
        let tint = nav.tile.tint
        func ranked(_ whole: Double, _ amount: (HardwareHistory.App) -> Double) -> [Row] {
            h.apps.map { Row(name: $0.name, amount: amount($0), text: Fmt.share(amount($0), whole), color: tint) }
        }
        let out: [Row] = switch nav.tile {
        case .heat, .battery: ranked(h.energy.gpu_j + h.energy.apps_j) { $0.gpu_j + $0.cpu_j }
        case .gpu: ranked(h.energy.gpu_j) { $0.gpu_j }
        case .cpu: ranked(h.energy.apps_j) { $0.cpu_j }
        case .memory: h.apps.map { Row(name: $0.name, amount: $0.mem, text: Fmt.memory($0.mem), color: tint) }
        case .ssd: h.apps.map { Row(name: $0.name, amount: $0.written, text: Fmt.size($0.written), color: tint) }
        }
        return Array(out.filter { $0.amount > 0 }.sorted { $0.amount > $1.amount }.prefix(7))
    }

    private var listTitle: String {
        let what = switch nav.tile {
        case .heat, .battery: "Share of the power traced to apps"
        case .gpu: "Share of GPU power"
        case .cpu: "Share of the CPU power apps used"
        case .memory: "Most memory held"
        case .ssd: "Written to the SSD"
        }
        if let run = store.fanRun, nav.tile == .heat { return "\(what), \(run.span)" }
        if let first = store.hardwareHistory?.points.first?.ts, first - (store.hardwareHistory?.from ?? first) > 600 {
            return "\(what), since \(Fmt.clock(first))"
        }
        return "\(what), last \(ranges.first { $0.days == store.hardwareHours }?.label ?? "")"
    }

    @ViewBuilder
    private var appsPanel: some View {
        let narrowed = nav.tile == .heat && store.fanRun != nil
        if let h = narrowed ? store.fanRunHistory : store.hardwareHistory, !h.apps.isEmpty {
            let list = rows(h)
            let largest = list.map(\.amount).max() ?? 1
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(listTitle).font(.system(size: 13)).foregroundStyle(Color.hMut)
                    Spacer()
                    if narrowed { ActionChip(label: "Show the whole range", icon: "arrow.uturn.backward") { store.showFanRun(nil) } }
                }
                .padding(.bottom, 6)
                ForEach(list) { row in
                    HStack(spacing: 14) {
                        Text(row.name).font(.system(size: 13.5, weight: .medium)).foregroundStyle(Color.hInk).lineLimit(1)
                            .frame(width: 210, alignment: .leading)
                        GeometryReader { g in
                            Capsule().fill(row.color.opacity(0.85))
                                .frame(width: max(4, g.size.width * row.amount / largest), height: 8)
                                .frame(maxHeight: .infinity)
                        }
                        Text(row.text).font(.system(size: 13, weight: .semibold)).monospacedDigit().foregroundStyle(Color.hInk)
                            .frame(width: 70, alignment: .trailing)
                    }
                    .frame(height: 30)
                    .help(row.name == "oMLX" ? "The local model server. It does not record which app asked." : row.name)
                }
                if nav.tile == .heat || nav.tile == .battery {
                    Text("\(Fmt.share(h.energy.gpu_j + h.energy.apps_j, h.energy.system_j)) of all power can be traced to apps. The rest runs the memory chips, the screen and the system.")
                        .font(.system(size: 12)).foregroundStyle(Color.hMut).padding(.top, 6)
                }
            }
            .padding(18)
            .housePanel()
        }
    }
}
