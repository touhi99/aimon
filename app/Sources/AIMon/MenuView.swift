import AppKit
import ServiceManagement
import SwiftUI

struct Attention: Identifiable {
    enum Level { case red, amber }
    var level: Level
    var text: String
    var detail: String
    var page: Int
    var project: String?
    var dismissal: Dismissal?
    var id: String { text }
}

struct Dismissal {
    var key: String
    var until: Date
}

extension Store {
    var activeAttention: [Attention] {
        attention.filter { a in
            guard let d = a.dismissal, let until = dismissed[d.key] else { return true }
            return until <= Date().timeIntervalSince1970
        }
    }

    private func untilReset(_ key: String, _ iso: String?) -> Dismissal? {
        guard let iso, let reset = Fmt.parseISO(iso), reset > Date() else { return nil }
        return Dismissal(key: "limit|" + key, until: reset)
    }

    private func untilChanged(_ path: String, _ s: Sec) -> Dismissal {
        let found = (s.items ?? []).map { "\($0.package) \($0.version) \($0.id)" }.sorted()
        return Dismissal(key: (["deps", path, String(s.advisories)] + found).joined(separator: "|"), until: .distantFuture)
    }

    var attention: [Attention] {
        var out: [Attention] = []
        for p in projects?.projects ?? [] where !p.down.isEmpty {
            out.append(Attention(level: .red, text: "\(p.name): service stopped", detail: p.down.joined(separator: ", "), page: 5, project: p.down.first))
        }
        if let l = snap?.limits, l.source == "live" {
            for (name, lim) in [("5-hour session", l.session), ("weekly", l.weekly)] {
                if let pct = lim?.pct, pct >= 85 {
                    out.append(Attention(level: .red, text: "Claude plan \(name) at \(Int(pct.rounded()))% used", detail: Fmt.resets(lim?.resets_at), page: 0, dismissal: untilReset("claude " + name, lim?.resets_at)))
                }
            }
        }
        if let al = snap?.agy_limits, al.source == "live" {
            for (name, lim) in [("5-hour limit", al.session), ("weekly limit", al.weekly)] {
                if let pct = lim?.pct, pct >= 85 {
                    out.append(Attention(level: .red, text: "Antigravity \(name) at \(Int(pct.rounded()))% used", detail: Fmt.resets(lim?.resets_at), page: 0, dismissal: untilReset("agy " + name, lim?.resets_at)))
                }
            }
        }
        out += hardware?.warnings ?? []
        for p in projects?.projects ?? [] {
            guard let s = p.security else { continue }
            if s.secrets > 0 {
                out.append(Attention(level: .red, text: "\(p.name): \(s.secrets) secret\(s.secrets == 1 ? "" : "s") in git history", detail: "security scan", page: 3, project: p.name))
            } else if !s.malware.isEmpty {
                out.append(Attention(level: .red, text: "\(p.name): malicious package", detail: s.malware.map(\.short).joined(separator: ", "), page: 3, project: p.name))
            } else if s.advisories > 0 {
                out.append(Attention(level: .amber, text: "\(p.name): \(s.advisories) dependency advisor\(s.advisories == 1 ? "y" : "ies")", detail: s.items.map { $0.count == 1 ? $0[0].short : $0.map(\.package).joined(separator: ", ") } ?? "security scan", page: 3, project: p.name, dismissal: untilChanged(p.path, s)))
            }
        }
        return out
    }
}

struct TodayProject: Identifiable {
    var name: String; var secs: Int; var tokens: Int
    var id: String { name }
}

extension Store {
    var todayProjects: [TodayProject] {
        let start = Int(Calendar.current.startOfDay(for: Date()).timeIntervalSince1970)
        var secs: [String: Int] = [:]
        for t in trace?.sessions ?? [] where t.end >= start {
            secs[t.project, default: 0] += t.end - max(t.start, start)
        }
        var tokens: [String: Int] = [:]
        for p in snap?.projects ?? [] { tokens[p.name] = p.daily?.last ?? 0 }
        return Set(secs.keys).union(tokens.keys)
            .map { TodayProject(name: $0, secs: secs[$0] ?? 0, tokens: tokens[$0] ?? 0) }
            .filter { $0.tokens > 0 || $0.secs > 0 }
            .sorted { ($0.tokens, $0.secs) > ($1.tokens, $1.secs) }
            .prefix(3).map { $0 }
    }
}

private struct TodayStat: View {
    var label: String
    var value: String
    var tint: Color = .hInk
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(label).font(.system(size: 10.5, weight: .medium)).foregroundStyle(Color.hMut).lineLimit(1)
            Text(value).font(.system(size: 14, weight: .semibold).monospacedDigit()).foregroundStyle(tint).lineLimit(1).minimumScaleFactor(0.8)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.white.opacity(0.04), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }
}

struct MenuView: View {
    @ObservedObject var store: Store
    var openApp: (Int, String?) -> Void
    @State private var loginOn = SMAppService.mainApp.status == .enabled

    private var hasLaunchAgent: Bool {
        let plist = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/LaunchAgents/dev.aimon.app.plist")
        return FileManager.default.fileExists(atPath: plist.path)
    }

    private var claudeRow: some View {
        let l = store.snap?.limits
        let stale = l?.source == "stale" ? " · stale" : ""
        return planRow(.claude, title: "Claude plan" + stale, detail: Fmt.resets(l?.weekly?.resets_at),
                       session: l?.session?.pct.map { "\(Int($0.rounded()))% used" })
    }

    private var agyRow: some View {
        let al = store.snap?.agy_limits
        let agy = store.snap?.antigravity
        let live = al?.source == "live" || al?.source == "stale"
        let stale = al?.source == "stale" ? " · stale" : ""
        let detail: String = if live, let r = al?.weekly?.resets_at, !Fmt.resets(r).isEmpty {
            Fmt.resets(r)
        } else {
            "\(Fmt.tokens(agy?.week_tokens ?? 0)) tokens this week"
        }
        return planRow(.antigravity, title: "Antigravity" + stale, detail: detail,
                       session: live ? al?.session?.pct.map { "\(Int($0.rounded()))% used" } : nil)
    }

    private func planRow(_ provider: PlanProvider, title: String, detail: String, session: String?) -> some View {
        HStack(spacing: 14) {
            PlanRing(store: store, provider: provider, size: 60)
            VStack(alignment: .leading, spacing: 3) {
                Text(title).font(.system(size: 15, weight: .semibold)).foregroundStyle(Color.hInk)
                Text(detail).font(.system(size: 12)).foregroundStyle(Color.hMut)
            }
            Spacer()
            if let session {
                TodayStat(label: "5-hour", value: session).fixedSize()
            }
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            if store.snap?.claudePlanOn == true { claudeRow }
            if store.snap?.agyPlanOn == true { agyRow }
            HStack(spacing: 8) {
                TodayStat(label: "API today", value: Fmt.money(store.snap?.api.today ?? 0)).fixedSize(horizontal: store.hardware != nil, vertical: false)
                if let hw = store.hardware {
                    Button { openApp(8, nil) } label: { hardwareStrip(hw) }
                        .buttonStyle(.plain)
                        .help("Open Hardware")
                }
            }

            if let sv = store.services {
                liveStrip(sv)
            }

            if !store.todayProjects.isEmpty {
                VStack(spacing: 6) {
                    HStack {
                        Text("AGENTS TODAY").font(.system(size: 10.5, weight: .semibold)).tracking(0.6).foregroundStyle(Color.hMut)
                        Spacer()
                        Text("time").font(.system(size: 10.5)).foregroundStyle(Color.hMut).frame(width: 58, alignment: .trailing)
                        Text("tokens").font(.system(size: 10.5)).foregroundStyle(Color.hMut).frame(width: 52, alignment: .trailing)
                    }
                    ForEach(store.todayProjects) { p in
                        HStack {
                            Text(p.name).font(.system(size: 12.5, weight: .medium)).foregroundStyle(Color.hInk).lineLimit(1)
                            Spacer()
                            Text(p.secs > 0 ? Fmt.duration(p.secs) : "–").font(.system(size: 12).monospacedDigit()).foregroundStyle(Color.hMut)
                                .frame(width: 58, alignment: .trailing)
                            Text(Fmt.tokens(p.tokens)).font(.system(size: 12, weight: .medium).monospacedDigit()).foregroundStyle(Color.hSoft)
                                .frame(width: 52, alignment: .trailing)
                        }
                    }
                }
                .padding(11)
                .background(Color.white.opacity(0.035), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            }

            if store.attention.isEmpty {
                HStack(spacing: 7) {
                    StatusDot(color: emerald, size: 6.5, glowing: true)
                    Text("Everything healthy")
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(emerald)
                }
                .padding(.vertical, 2)
            } else {
                AlertList(store: store, spacing: 8, open: openApp)
            }

            HStack(spacing: 8) {
                Button { openApp(7, nil) } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "circle.hexagongrid.fill").font(.system(size: 12))
                        Text("Live Apps").font(.system(size: 13, weight: .semibold))
                    }
                    .foregroundStyle(Color.hInk)
                    .frame(maxWidth: .infinity, minHeight: 36)
                    .background(Color.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(Color.hLineStrong, lineWidth: 1))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)

                Button { openApp(6, nil) } label: {
                    Text("Open Monitor")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(Color(hex: 0x051810))
                        .frame(maxWidth: .infinity, minHeight: 36)
                        .background(
                            LinearGradient(colors: [emerald, Color(hex: 0x2dd4bf)], startPoint: .topLeading, endPoint: .bottomTrailing),
                            in: RoundedRectangle(cornerRadius: 10, style: .continuous)
                        )
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }

            HStack {
                if hasLaunchAgent {
                    Label("Starts at login", systemImage: "checkmark.circle.fill")
                        .font(.system(size: 11.5))
                        .foregroundStyle(Color.hMut)
                } else {
                    Button {
                        do { if loginOn { try SMAppService.mainApp.unregister() } else { try SMAppService.mainApp.register() } } catch {}
                        loginOn = SMAppService.mainApp.status == .enabled
                    } label: { Label("Open at login", systemImage: loginOn ? "checkmark.square.fill" : "square").font(.system(size: 11.5)) }
                        .buttonStyle(.borderless).foregroundStyle(Color.hMut)
                }
                Spacer()
                Button {
                    store.refreshServices()
                    store.refresh(forceFull: true)
                } label: { Image(systemName: "arrow.clockwise") }.buttonStyle(.borderless).foregroundStyle(Color.hMut).help("Refresh")
                Button {
                    store.flushPendingTime()
                    NSApp.terminate(nil)
                } label: { Image(systemName: "power") }.buttonStyle(.borderless).foregroundStyle(Color.hMut).help("Quit")
            }
        }
        .padding(16)
        .frame(width: 376)
        .background(Color.hBg)
        .environment(\.colorScheme, .dark)
    }

    private func hardwareStrip(_ hw: HardwareReading) -> some View {
        HStack(spacing: 8) {
            TodayStat(label: hw.fanOn ? "Fan on" : "Power", value: Fmt.watts(hw.systemWatts), tint: hw.heatTint)
            TodayStat(label: "Memory", value: hw.memoryWord, tint: hw.memoryTint)
            TodayStat(label: "SSD free", value: Fmt.size(hw.driveFree), tint: hw.driveTint)
        }
        .contentShape(Rectangle())
    }

    private func liveStrip(_ data: ServicesData) -> some View {
        let live = data.nodes.filter { $0.status == "up" || $0.status == "down" || $0.status == "degraded" }
        return Button { openApp(7, nil) } label: {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 6) {
                    StatusDot(color: data.summary.down > 0 ? .hRose : emerald, size: 6, glowing: true)
                    Text("LIVE STACK")
                        .font(.system(size: 10.5, weight: .semibold))
                        .tracking(0.6)
                        .foregroundStyle(Color.hMut)
                    Spacer()
                    Text(data.summary.down > 0 ? "\(data.summary.up) up · \(data.summary.down) down" : "\(data.summary.up) live")
                        .font(.system(size: 11.5, weight: .semibold))
                        .monospacedDigit()
                        .foregroundStyle(data.summary.down > 0 ? Color.hRose : emerald)
                    Image(systemName: "chevron.right")
                        .font(.system(size: 9.5, weight: .semibold))
                        .foregroundStyle(Color.hMut)
                }
                if !live.isEmpty {
                    let cols = [GridItem(.flexible(), spacing: 6), GridItem(.flexible(), spacing: 6)]
                    LazyVGrid(columns: cols, spacing: 6) {
                        ForEach(live.prefix(6)) { n in
                            let c: Color = n.status == "down" ? .hRose : n.status == "degraded" ? .hOrange : n.group == "infra" ? .hViolet : n.group == "app" ? .hSky : emerald
                            HStack(spacing: 6) {
                                Circle().fill(c).frame(width: 5.5, height: 5.5)
                                Text(n.name).font(.system(size: 11.5, weight: .medium)).foregroundStyle(Color.hSoft).lineLimit(1)
                                Spacer(minLength: 4)
                                if let p = n.port {
                                    Text(":\(String(p))")
                                        .font(.system(size: 10.5, design: .monospaced))
                                        .foregroundStyle(Color.hMut)
                                        .lineLimit(1)
                                        .fixedSize()
                                }
                            }
                            .padding(.horizontal, 8)
                            .padding(.vertical, 5)
                            .background(Color.white.opacity(0.045), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                        }
                    }
                }
            }
            .padding(11)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color.white.opacity(0.035), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Color.hLine, lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}
