import AppKit
import SwiftUI

enum PlanProvider { case claude, antigravity }

struct PlanRing: View {
    @ObservedObject var store: Store
    var provider: PlanProvider
    var size: CGFloat = 148

    var body: some View {
        let l = store.snap?.limits
        let claude = provider == .claude
        let week = claude ? l?.weekly?.pct : nil
        let al = store.snap?.agy_limits
        let agyActive = al?.source == "live" || al?.source == "stale"
        let agyWeekRem = (!claude && agyActive) ? (al?.weekly?.remaining_pct ?? al?.session?.remaining_pct) : nil
        let agy = claude ? nil : store.snap?.antigravity
        let agyToday = agy?.today_tokens ?? 0
        let agyWeek = agy?.week_tokens ?? 0
        let ringValue: Double = if let week {
            week / 100
        } else if let agyWeekRem {
            agyWeekRem / 100
        } else if agyToday > 0 {
            max(0.08, agy?.cache_hit ?? 0)
        } else if agyWeek > 0 {
            0.25
        } else {
            0
        }
        let ringColors: [Color] = if let week, week >= 85 {
            [Color.hOrange, Color.hRose]
        } else if week != nil {
            [emerald, Color.hAmber]
        } else if let agyWeekRem, agyWeekRem <= 15 {
            [Color.hOrange, Color.hRose]
        } else if let agyWeekRem, agyWeekRem <= 40 {
            [Color.hAmber, Color.hOrange]
        } else {
            [emerald, Color.hSky]
        }
        let primary: String = if let week {
            "\(Int(week.rounded()))%"
        } else if let agyWeekRem {
            "\(Int(agyWeekRem.rounded()))%"
        } else if agyToday > 0 {
            Fmt.tokens(agyToday)
        } else if agyWeek > 0 {
            Fmt.tokens(agyWeek)
        } else {
            "–"
        }
        let caption: String = if claude {
            size < 100 ? "wk used" : "Claude week used"
        } else if agyWeekRem != nil {
            size < 100 ? "wk left" : "agy week left"
        } else if agyToday > 0 {
            "agy today"
        } else {
            "agy 7d"
        }
        HouseRing(value: ringValue, colors: ringColors, size: size, stroke: size / 11.5) {
            VStack(spacing: 1) {
                Text(primary)
                    .font(.system(size: size * 0.22, weight: .semibold))
                    .monospacedDigit()
                    .foregroundStyle(Color.hInk)
                Text(caption)
                    .font(.system(size: max(10.5, size * 0.08)))
                    .foregroundStyle(Color.hMut)
            }
        }
    }
}

struct AlertCard: View {
    let a: Attention
    var action: (() -> Void)?
    var onDismiss: (() -> Void)?
    @State private var overDismiss = false

    var body: some View {
        let tint = a.level == .red ? Color.hRose : Color.hOrange
        Button { action?() } label: {
            HStack(spacing: 12) {
                StatusDot(color: tint, size: 8, glowing: true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(a.text)
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundStyle(Color.hInk)
                    if !a.detail.isEmpty {
                        Text(a.detail)
                            .font(.system(size: 12))
                            .foregroundStyle(Color.hMut)
                            .lineLimit(1)
                    }
                }
                if onDismiss == nil {
                    Spacer(minLength: 0)
                    if action != nil {
                        Image(systemName: "chevron.right")
                            .font(.system(size: 11.5, weight: .semibold))
                            .foregroundStyle(Color.hMut)
                    }
                }
            }
            .padding(.leading, 15)
            .padding(.trailing, onDismiss == nil ? 15 : 40)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                LinearGradient(colors: [tint.opacity(0.15), tint.opacity(0.04)], startPoint: .leading, endPoint: .trailing),
                in: RoundedRectangle(cornerRadius: 14, style: .continuous)
            )
            .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(tint.opacity(0.35), lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .overlay(alignment: .trailing) {
            if let onDismiss {
                Button(action: onDismiss) {
                    Image(systemName: "xmark")
                        .font(.system(size: 10.5, weight: .bold))
                        .foregroundStyle(overDismiss ? Color.hInk : Color.hMut)
                        .frame(width: 26, height: 26)
                        .background(Color.white.opacity(overDismiss ? 0.12 : 0), in: Circle())
                        .contentShape(Circle())
                }
                .buttonStyle(.plain)
                .padding(.trailing, 9)
                .onHover { overDismiss = $0 }
                .help("Dismiss")
                .accessibilityLabel("Dismiss")
            }
        }
    }
}

private struct Bars: View {
    let values: [Int?]
    let color: Color

    var body: some View {
        let top = CGFloat(max(values.compactMap { $0 }.max() ?? 1, 1))
        HStack(alignment: .bottom, spacing: 6) {
            ForEach(Array(values.enumerated()), id: \.offset) { i, v in
                RoundedRectangle(cornerRadius: 5, style: .continuous)
                    .fill(LinearGradient(colors: [color, color.opacity(0.28)], startPoint: .top, endPoint: .bottom))
                    .opacity(v == nil ? 0 : i == values.count - 1 ? 1 : 0.65)
                    .frame(height: v.map { max(6, 70 * CGFloat($0) / top) } ?? 6)
                    .frame(maxWidth: .infinity)
            }
        }
        .frame(height: 70, alignment: .bottom)
    }
}

struct AlertList: View {
    @ObservedObject var store: Store
    var spacing: CGFloat
    var open: (Int, String?) -> Void

    var body: some View {
        let active = store.activeAttention
        let hidden = store.attention.count - active.count
        VStack(alignment: .leading, spacing: spacing) {
            ForEach(active) { a in
                AlertCard(a: a, action: { open(a.page, a.project) }, onDismiss: a.dismissal.map { d in { store.dismiss(d) } })
            }
            if hidden > 0 {
                HStack(spacing: 6) {
                    Text("\(hidden) dismissed").foregroundStyle(Color.hMut)
                    Button("Show") { store.restoreDismissed() }.buttonStyle(.plain).foregroundStyle(Color.hSoft)
                }
                .font(.system(size: 11.5))
            }
        }
    }
}

struct OverviewView: View {
    @ObservedObject var store: Store
    @ObservedObject var nav: Nav

    private func go(_ page: Int, _ project: String? = nil) {
        nav.project = project
        nav.page = page
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            hero
            if let sv = store.services, !sv.nodes.isEmpty {
                liveStack(sv)
            }
            if !store.attention.isEmpty {
                AlertList(store: store, spacing: 10, open: go)
            }
            if let p = store.pace { pace(p) }
        }
    }

    private var hero: some View {
        HStack(spacing: 18) {
            if store.snap?.claudePlanOn == true { planButton(.claude) }
            if store.snap?.agyPlanOn == true { planButton(.antigravity) }
            HStack(spacing: 12) {
                stat(
                    "API this month",
                    Fmt.money(store.snap?.api.month ?? 0),
                    icon: "dollarsign.circle.fill",
                    tint: .hAmber,
                    page: 0
                )
                stat(
                    "Tokens · 7 days",
                    store.snap.map { Fmt.tokens($0.daily_tokens.suffix(7).reduce(0, +)) } ?? "–",
                    icon: "sparkles",
                    tint: emerald,
                    page: 0
                )
                let errs = store.trace?.errors_24h ?? 0
                stat(
                    "Tool errors · 24h",
                    store.trace.map { "\($0.errors_24h)" } ?? "–",
                    icon: errs > 0 ? "exclamationmark.triangle.fill" : "checkmark.circle.fill",
                    tint: errs > 0 ? .hRose : .hSky,
                    page: 1
                )
            }
        }
        .padding(20)
        .frame(maxWidth: .infinity, alignment: .leading)
        .housePanel(20)
    }

    private func planButton(_ provider: PlanProvider) -> some View {
        Button { go(0) } label: { PlanRing(store: store, provider: provider, size: 118).contentShape(Circle()) }
            .buttonStyle(.plain)
    }

    private func liveStack(_ data: ServicesData) -> some View {
        let active = data.nodes.filter { $0.status == "down" || $0.status == "degraded" || $0.status == "up" }
        return VStack(alignment: .leading, spacing: 14) {
            HStack {
                HStack(spacing: 8) {
                    StatusDot(color: data.summary.down > 0 ? .hRose : emerald, size: 7, glowing: true)
                    Text("Live Dev Stack")
                        .font(.system(size: 14.5, weight: .semibold))
                        .foregroundStyle(Color.hInk)
                    Pill(
                        text: "\(data.summary.up) up",
                        tint: emerald
                    )
                    if data.summary.down > 0 {
                        Pill(text: "\(data.summary.down) down", tint: .hRose)
                    }
                    if data.summary.infra_up > 0 {
                        Pill(text: "\(data.summary.infra_up) local model\(data.summary.infra_up == 1 ? "" : "s")", tint: .hViolet)
                    }
                }
                Spacer()
                ActionChip(label: "Open Topology Map", icon: "point.3.connected.trianglepath.dotted", tint: .hSky) {
                    go(7)
                }
            }
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 165), spacing: 10)], spacing: 10) {
                ForEach(active.prefix(12)) { node in
                    liveChip(node)
                }
            }
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .housePanel(18)
    }

    private func liveChip(_ node: ServiceNode) -> some View {
        let tint: Color = node.status == "down" ? .hRose : node.status == "degraded" ? .hOrange : node.group == "infra" ? .hViolet : node.group == "app" ? .hSky : emerald
        return Button {
            if let urlStr = node.url, node.status == "up", let url = URL(string: urlStr) {
                NSWorkspace.shared.open(url)
            } else if let appPath = node.app_path, FileManager.default.fileExists(atPath: appPath) {
                NSWorkspace.shared.openApplication(at: URL(fileURLWithPath: appPath), configuration: NSWorkspace.OpenConfiguration())
            } else {
                go(7)
            }
        } label: {
            HStack(spacing: 8) {
                StatusDot(color: tint, size: 6, glowing: node.status == "up" || node.status == "down")
                VStack(alignment: .leading, spacing: 1) {
                    Text(node.name)
                        .font(.system(size: 12.5, weight: .semibold))
                        .foregroundStyle(Color.hInk)
                        .lineLimit(1)
                    Text(node.port.map { ":\(String($0))" } ?? (node.group == "app" ? "app" : node.status))
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(Color.hMut)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
                if let ms = node.latency_ms {
                    Text("\(ms)ms")
                        .font(.system(size: 10.5, design: .monospaced))
                        .foregroundStyle(Color.hMut)
                }
            }
            .padding(.horizontal, 11)
            .padding(.vertical, 9)
            .background(Color.white.opacity(0.035), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(tint.opacity(0.24), lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(node.url ?? node.detail)
    }

    private func stat(_ label: String, _ value: String, icon: String, tint: Color, page: Int) -> some View {
        Button { go(page) } label: {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 6) {
                    Image(systemName: icon)
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(tint)
                    Text(label)
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(Color.hMut)
                        .lineLimit(1)
                    Spacer(minLength: 0)
                    Image(systemName: "chevron.right")
                        .font(.system(size: 9.5, weight: .semibold))
                        .foregroundStyle(Color.hMut)
                }
                Text(value)
                    .font(.system(size: 26, weight: .semibold))
                    .monospacedDigit()
                    .foregroundStyle(Color.hInk)
            }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .hoverRow()
            .background(Color.white.opacity(0.035), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(Color.hLine, lineWidth: 1))
        }
        .buttonStyle(.plain)
    }

    private func pace(_ p: PaceData) -> some View {
        let run = p.weeks.last { $0.runs > 0 }
        return HStack(alignment: .top, spacing: 14) {
            card("Agent works alone", run.map { Fmt.duration($0.p90_secs) } ?? "–", .hInk) {
                Bars(values: p.weeks.map { $0.runs > 0 ? $0.p90_secs : nil }, color: emerald)
            }
            .help("90th percentile of time from a prompt to the agent's last reply")
            Button { go(3) } label: {
                card("Projects kept alive", "\(p.maintained) / \(p.projects_total)", .hInk) {
                    HouseRing(
                        value: Double(p.maintained) / Double(max(p.projects_total, 1)),
                        colors: [emerald, .hSky],
                        size: 62,
                        stroke: 8
                    ) { EmptyView() }
                        .frame(maxWidth: .infinity, minHeight: 70, alignment: .bottomLeading)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help("Repositories with commits on 5 or more days in 4 weeks")
        }
    }

    private func card<C: View>(_ label: String, _ value: String, _ tint: Color, @ViewBuilder chart: () -> C) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(label).font(.system(size: 12.5, weight: .medium)).foregroundStyle(Color.hMut)
            Text(value).font(.system(size: 28, weight: .semibold)).monospacedDigit().foregroundStyle(tint)
            chart()
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .housePanel(18)
    }
}
