import AppKit
import Charts
import SwiftUI

private struct Item: Identifiable {
    var name: String
    var state: String
    var pace: PaceProject?
    var row: ProjRow?
    var use: UseRow?
    var id: String { name }
}

private func securityAge(_ s: Sec) -> Int? {
    guard let c = s.checked, let date = Fmt.parseISO(c) else { return nil }
    return Calendar.current.dateComponents([.day], from: date, to: Date()).day
}

private func securityIssue(_ s: Sec?) -> (String, Color)? {
    guard let s else { return nil }
    if s.secrets > 0 { return ("\(s.secrets) secret\(s.secrets == 1 ? "" : "s") in git history", .hRose) }
    if s.advisories > 0 { return ("\(s.advisories) dependency advisor\(s.advisories == 1 ? "y" : "ies")", .hOrange) }
    if let d = securityAge(s), d > 10 { return ("scan \(d) days old", .hOrange) }
    return nil
}

private func gitState(_ p: ProjRow) -> (String, Color, String) {
    if !p.remote { return ("no remote", .hOrange, "icloud.slash") }
    if !p.upstream { return ("branch not pushed", .hOrange, "arrow.up.circle") }
    if p.ahead > 0 { return ("\(p.ahead) unpushed", .hOrange, "arrow.up.circle") }
    if p.changed > 0 { return ("\(p.changed) changed", .hSoft, "pencil") }
    return ("pushed", .hMut, "checkmark")
}

struct ProjectsPage: View {
    @ObservedObject var store: Store
    @ObservedObject var nav: Nav

    private var items: [Item] {
        let rows = store.projects?.projects ?? []
        let uses = store.usage?.rows ?? []
        var out: [Item] = (store.pace?.projects ?? []).map { p in
            Item(name: p.name, state: p.state ?? "", pace: p, row: rows.first { $0.name == p.name }, use: uses.first { $0.name == p.name })
        }
        for r in rows where !out.contains(where: { $0.name == r.name }) {
            out.append(Item(name: r.name, state: r.state ?? "", row: r, use: uses.first { $0.name == r.name }))
        }
        return out
    }

    var body: some View {
        let all = items
        let groups: [(String, Color, [Item])] = [
            ("In development", emerald, all.filter { $0.state == "moving" }),
            ("Built", .hSky, all.filter { $0.state == "built" }),
            ("Parked and other", .hMut, all.filter { $0.state != "moving" && $0.state != "built" }),
        ]
        VStack(alignment: .leading, spacing: 24) {
            if all.isEmpty, let p = store.projects, p.root == nil {
                VStack(spacing: 8) {
                    Text("No projects folder set").font(.system(size: 15, weight: .semibold))
                    (Text("Run ") + Text("aimon config workspace ~/code").font(.system(size: 12.5, design: .monospaced)) + Text(" with the folder that holds the git repositories, or install Backtrail."))
                        .font(.system(size: 13)).foregroundStyle(Color.hMut).multilineTextAlignment(.center).textSelection(.enabled)
                }.frame(maxWidth: .infinity, minHeight: 120)
            } else if all.isEmpty {
                Text("Reading projects…").font(.system(size: 14)).foregroundStyle(Color.hMut).frame(maxWidth: .infinity, minHeight: 120)
            }
            ForEach(groups.filter { !$0.2.isEmpty }, id: \.0) { title, tint, list in
                VStack(alignment: .leading, spacing: 11) {
                    SectionTitle(text: title, count: list.count, tint: tint)
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 270), spacing: 12)], spacing: 12) {
                        ForEach(list) { card($0) }
                    }
                    if let sel = list.first(where: { $0.name == nav.project }) { detail(sel) }
                }
            }
            HStack(spacing: 14) {
                legend(emerald, "commit day")
                legend(.hRose, "service stopped")
                legend(.hOrange, "needs a push or fix")
                Spacer()
                Text("Click a project for its commits and app time by day").font(.system(size: 12)).foregroundStyle(Color.hMut)
            }
        }
    }

    private func legend(_ c: Color, _ t: String) -> some View {
        HStack(spacing: 6) {
            RoundedRectangle(cornerRadius: 2).fill(c).frame(width: 9, height: 9)
            Text(t).font(.system(size: 12)).foregroundStyle(Color.hMut)
        }
    }

    private func card(_ it: Item) -> some View {
        let on = nav.project == it.name
        let down = !(it.row?.down.isEmpty ?? true)
        let running = it.row?.running ?? 0
        let ports = it.row?.ports ?? []
        let live = running > 0 || !ports.isEmpty
        let dot: Color = down ? .hRose : live ? emerald : Color.white.opacity(0.20)
        let days = it.pace?.commit_days28 ?? 0
        return Button { withAnimation(.easeOut(duration: 0.15)) { nav.project = on ? nil : it.name } } label: {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 8) {
                    StatusDot(color: dot, size: 7, glowing: live || down)
                    Text(it.name).font(.system(size: 15, weight: .semibold)).foregroundStyle(Color.hInk).lineLimit(1)
                    Spacer(minLength: 4)
                    Text("\(days)").font(.system(size: 19, weight: .semibold)).monospacedDigit()
                        .foregroundStyle(days >= 5 ? emerald : days > 0 ? Color.hSoft : Color.hMut)
                        .help("Commit days in the last 28")
                }
                strip(it.pace?.strip ?? [], tint: (it.pace?.maintained ?? false) ? emerald : .hOrange, height: 16)
                HStack(spacing: 6) {
                    if down {
                        Pill(text: "stopped", tint: .hRose, icon: "exclamationmark.triangle.fill")
                    } else if !ports.isEmpty {
                        let label = ports.count == 1 ? ":\(String(ports[0]))" : ":\(String(ports[0])) +\(ports.count - 1)"
                        Pill(text: label, tint: emerald, icon: "bolt.fill")
                    } else if running > 0 {
                        Pill(text: "running", tint: emerald, icon: "bolt.fill")
                    }
                    if let r = it.row {
                        let g = gitState(r)
                        Pill(text: g.0, tint: g.1, icon: g.2)
                    }
                    if let u = it.use, u.secs7 > 0 {
                        Pill(text: Fmt.duration(u.secs7), tint: .hSky, icon: "clock").help("Time in its app, last 7 days")
                    }
                    if let s = securityIssue(it.row?.security) {
                        Pill(text: "", tint: s.1, icon: "exclamationmark.shield.fill")
                            .help(([s.0] + (it.row?.security?.items?.map(\.short) ?? [])).joined(separator: "\n"))
                    }
                    Spacer(minLength: 0)
                }
            }
            .padding(15)
            .frame(maxWidth: .infinity, alignment: .leading)
            .housePanel(16, accent: on ? emerald : nil)
            .contentShape(Rectangle())
        }
        .buttonStyle(.fullArea)
    }

    private func strip(_ s: [Bool], tint: Color, height: CGFloat) -> some View {
        HStack(spacing: 2.5) {
            ForEach(Array(s.enumerated()), id: \.offset) { _, on in
                RoundedRectangle(cornerRadius: 3, style: .continuous)
                    .fill(on ? tint : Color.white.opacity(0.055))
                    .frame(maxWidth: .infinity).frame(height: height)
            }
        }
    }

    private func detail(_ it: Item) -> some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack {
                Text(it.name).font(.system(size: 19, weight: .semibold)).foregroundStyle(Color.hInk)
                Spacer()
                if let ports = it.row?.ports, !ports.isEmpty {
                    ForEach(ports.prefix(3), id: \.self) { port in
                        var comps = URLComponents()
                        let _ = { comps.scheme = "http"; comps.host = "127.0.0.1"; comps.port = port }()
                        if let url = comps.url {
                            ActionChip(label: "Open :\(String(port))", icon: "safari", tint: emerald) {
                                NSWorkspace.shared.open(url)
                            }
                        }
                    }
                }
                CloseButton { withAnimation(.easeOut(duration: 0.15)) { nav.project = nil } }
            }
            HStack(alignment: .top, spacing: 12) {
                fact("Commit days", "\(it.pace?.commit_days28 ?? 0)", it.use.map { "\($0.commits28) commits in 4 weeks" } ?? "of the last 28")
                fact("In its app", it.use.map { Fmt.duration($0.secs28) } ?? "–", it.use == nil ? "no app tracked" : "in 4 weeks")
                if let r = it.row {
                    let agents = r.running + r.down.count
                    let svcVal = agents == 0 ? (r.ports.isEmpty ? "none" : "dev server") : "\(r.running) / \(agents)"
                    fact("Services", svcVal, r.ports.isEmpty ? "running" : r.ports.map { ":\(String($0))" }.joined(separator: " "))
                    let g = gitState(r)
                    fact("Git", g.0, r.changed > 0 && g.0 != "\(r.changed) changed" ? "\(r.changed) changed" : "")
                }
            }
            if let r = it.row, !r.down.isEmpty {
                Label("Stopped: " + r.down.joined(separator: ", "), systemImage: "exclamationmark.triangle.fill")
                    .font(.system(size: 13, weight: .medium)).foregroundStyle(Color.hRose)
            }
            if let s = securityIssue(it.row?.security) {
                Label(s.0, systemImage: "exclamationmark.shield.fill").font(.system(size: 13, weight: .medium)).foregroundStyle(s.1)
                ForEach(it.row?.security?.items ?? []) { i in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(i.short).font(.system(size: 12.5, weight: .semibold, design: .monospaced)).foregroundStyle(Color.hInk)
                        if !i.summary.isEmpty { Text(i.summary).font(.system(size: 12.5)).foregroundStyle(Color.hMut) }
                    }
                    .textSelection(.enabled).padding(.leading, 22)
                }
            }
            if it.row != nil || it.use != nil {
                DailyChart(
                    commits: it.row.flatMap { store.commitYears[$0.path] },
                    hasRepo: it.row != nil,
                    use: it.use,
                    since: store.usage?.since
                )
                .task(id: it.row?.path) { if let p = it.row?.path { store.loadCommits(p) } }
            }
            if let p = it.row?.path {
                Text(p).font(.system(size: 11.5, design: .monospaced)).foregroundStyle(Color.hMut).textSelection(.enabled)
            }
        }
        .padding(20)
        .frame(maxWidth: .infinity, alignment: .leading)
        .housePanel(18, accent: emerald)
    }

    private func fact(_ label: String, _ value: String, _ note: String) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(label).font(.system(size: 11.5)).foregroundStyle(Color.hMut)
            Text(value).font(.system(size: 19, weight: .semibold)).monospacedDigit().foregroundStyle(Color.hInk).lineLimit(1)
            Text(note.isEmpty ? " " : note).font(.system(size: 11.5)).foregroundStyle(Color.hMut).lineLimit(1)
        }
        .padding(12).frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.white.opacity(0.035), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    }
}

struct DailyChart: View {
    struct Day: Identifiable {
        let day: Date
        let value: Double
        var id: Date { day }
    }

    let commits: [Day]?
    let hasRepo: Bool
    let use: [Day]?
    let useByTime: Bool
    let tracked: Date?
    let start: Date
    let today: Date
    @State private var hover: Date?

    private static let appTint = Color.hSky
    private static let labelWidth: CGFloat = 46

    init(commits: CommitYear?, hasRepo: Bool, use: UseRow?, since: Int?) {
        let cal = Calendar.current
        func days(_ keys: [String], _ values: [Int], scale: Double) -> [Day] {
            zip(keys, values).compactMap { key, value in
                guard value > 0, let d = Fmt.parseDay(key) else { return nil }
                return Day(day: cal.startOfDay(for: d), value: Double(value) / scale)
            }
        }
        let byTime = use?.day_secs.contains { $0 > 0 } ?? false
        self.commits = commits.map { days($0.days, $0.counts, scale: 1) }
        self.hasRepo = hasRepo
        self.use = use.map { days($0.days, byTime ? $0.day_secs : $0.counts, scale: byTime ? 60 : 1) }
        useByTime = byTime
        today = cal.startOfDay(for: Date())
        tracked = since.map { cal.startOfDay(for: Date(timeIntervalSince1970: TimeInterval($0))) }
        let first = ((self.commits ?? []) + (self.use ?? [])).map(\.day).min() ?? today
        let earliest = cal.date(byAdding: .day, value: -364, to: today)!
        let latest = cal.date(byAdding: .day, value: -27, to: today)!
        start = min(max(first, earliest), latest)
    }

    var body: some View {
        let end = Calendar.current.date(byAdding: .day, value: 1, to: today)!
        VStack(alignment: .leading, spacing: 16) {
            Label13("Each day since \(start.formatted(.dateTime.month(.abbreviated).day()))")
            if hasRepo {
                VStack(alignment: .leading, spacing: 6) {
                    commitHeader
                    bars(commits ?? [], tint: emerald, end: end, untracked: nil, dates: use == nil, label: Self.count)
                        .frame(height: use == nil ? 96 : 72)
                }
            }
            if let use {
                VStack(alignment: .leading, spacing: 6) {
                    useHeader(use)
                    bars(use, tint: Self.appTint, end: end, untracked: tracked.flatMap { $0 > start ? $0 : nil }, dates: true,
                         label: useByTime ? Self.minutes : Self.count)
                        .frame(height: 96)
                }
            }
        }
    }

    private var hoverName: String? {
        hover.map { $0.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day()) }
    }

    private func value(_ data: [Day], on day: Date) -> Double {
        data.first { Calendar.current.isDate($0.day, inSameDayAs: day) }?.value ?? 0
    }

    private var commitHeader: some View {
        guard let commits else { return header("–", "reading git history", tint: emerald) }
        if let hover, let name = hoverName {
            let n = Int(value(commits, on: hover))
            return header("\(n)", (n == 1 ? "commit on " : "commits on ") + name, tint: emerald)
        }
        let total = Int(commits.reduce(0) { $0 + $1.value })
        return header("\(total)", "commits on \(commits.count) days", tint: emerald)
    }

    private func useHeader(_ use: [Day]) -> some View {
        let shown: (Double) -> String = { useByTime ? Fmt.duration(Int(($0 * 60).rounded())) : "\(Int($0))" }
        let unit = useByTime ? "in its app" : "app opens"
        if let hover, let name = hoverName {
            if let tracked, hover < tracked { return header("–", "not tracked on \(name)", tint: Self.appTint) }
            return header(shown(value(use, on: hover)), "\(unit) on \(name)", tint: Self.appTint)
        }
        return header(shown(use.reduce(0) { $0 + $1.value }), "\(unit) over \(use.count) days", tint: Self.appTint)
    }

    private func header(_ value: String, _ note: String, tint: Color) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            RoundedRectangle(cornerRadius: 2).fill(tint).frame(width: 9, height: 9)
            Text(value).font(.system(size: 18, weight: .semibold)).monospacedDigit().foregroundStyle(Color.hInk)
            Text(note).font(.system(size: 12.5)).foregroundStyle(Color.hMut)
        }
    }

    private func bars(_ data: [Day], tint: Color, end: Date, untracked: Date?, dates: Bool, label: @escaping (Double) -> String) -> some View {
        let cal = Calendar.current
        let weekly = (cal.dateComponents([.day], from: start, to: today).day ?? 0) <= 90
        let top = max(data.map(\.value).max() ?? 0, 2)
        return Chart {
            if let untracked {
                RectangleMark(xStart: .value("From", start), xEnd: .value("To", untracked))
                    .foregroundStyle(Color.white.opacity(0.035))
                    .annotation(position: .overlay, alignment: .center) {
                        Text("App time recorded from \(untracked.formatted(.dateTime.month(.abbreviated).day()))")
                            .font(.system(size: 11.5)).foregroundStyle(Color.hMut).multilineTextAlignment(.center).padding(.horizontal, 6)
                    }
            }
            ForEach(data) { d in
                BarMark(x: .value("Day", d.day, unit: .day), y: .value("Value", d.value))
                    .clipShape(RoundedRectangle(cornerRadius: 2))
                    .foregroundStyle(hover.map { cal.isDate($0, inSameDayAs: d.day) } ?? true ? tint : tint.opacity(0.35))
            }
        }
        .chartXScale(domain: start...end, range: .plotDimension(startPadding: 4, endPadding: 28))
        .chartYScale(domain: 0...top)
        .chartXSelection(value: $hover)
        .chartYAxis {
            AxisMarks(position: .leading, values: .automatic(desiredCount: 3)) { v in
                AxisGridLine().foregroundStyle(Color.white.opacity(0.06))
                AxisValueLabel {
                    Text(v.as(Double.self).map(label) ?? "")
                        .font(.system(size: 11)).foregroundStyle(Color.hMut)
                        .frame(width: Self.labelWidth, alignment: .trailing)
                }
            }
        }
        .chartXAxis {
            AxisMarks(values: weekly ? .stride(by: .weekOfYear) : .stride(by: .month)) { _ in
                AxisGridLine().foregroundStyle(Color.white.opacity(0.04))
                if dates {
                    AxisValueLabel(format: weekly ? .dateTime.month(.abbreviated).day() : .dateTime.month(.abbreviated))
                        .foregroundStyle(Color.hMut)
                }
            }
        }
    }

    private static func count(_ v: Double) -> String {
        v == v.rounded() ? "\(Int(v))" : ""
    }

    private static func minutes(_ m: Double) -> String {
        let n = Int(m.rounded())
        return n >= 60 && n % 60 == 0 ? "\(n / 60)h" : Fmt.duration(n * 60)
    }
}
