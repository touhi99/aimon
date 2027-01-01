import AppKit
import SwiftUI

private struct NodeBoundsKey: PreferenceKey {
    static let defaultValue: [String: Anchor<CGRect>] = [:]
    static func reduce(value: inout [String: Anchor<CGRect>], nextValue: () -> [String: Anchor<CGRect>]) {
        value.merge(nextValue(), uniquingKeysWith: { _, new in new })
    }
}

private enum AppsMode: String, CaseIterable {
    case map = "Topology"
    case grid = "Cards"
}

private enum AppsFilter: String, CaseIterable {
    case all = "All"
    case live = "Live"
    case issues = "Issues"
}

private func statusColor(_ s: String) -> Color {
    switch s {
    case "up": emerald
    case "down": .hRose
    case "degraded": .hOrange
    default: Color.white.opacity(0.28)
    }
}

private func groupTint(_ g: String) -> Color {
    switch g {
    case "app": .hSky
    case "service": emerald
    case "infra": .hViolet
    default: .hAmber
    }
}

private func groupIcon(_ g: String) -> String {
    switch g {
    case "app": "macwindow"
    case "service": "bolt.horizontal.circle"
    case "infra": "cpu"
    default: "terminal"
    }
}

struct AppsPage: View {
    @ObservedObject var store: Store
    @ObservedObject var nav: Nav
    @State private var mode: AppsMode = .map
    @State private var filter: AppsFilter = .all
    @State private var selectedId: String?
    @State private var hoveredId: String?
    @State private var copiedId: String?

    private var nodes: [ServiceNode] { store.services?.nodes ?? [] }

    private var filtered: [ServiceNode] {
        switch filter {
        case .all: nodes
        case .live: nodes.filter { $0.status == "up" || $0.status == "degraded" }
        case .issues: nodes.filter { $0.status == "down" || $0.status == "degraded" }
        }
    }

    private var selectedNode: ServiceNode? {
        guard let id = selectedId else { return nil }
        return nodes.first { $0.id == id }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            if let data = store.services {
                summaryStrip(data.summary)
                toolbar
                if filtered.isEmpty {
                    emptyState
                } else if mode == .map {
                    topologyView(filtered)
                } else {
                    cardsView(filtered)
                }
                if let sel = selectedNode {
                    inspector(sel)
                }
            } else {
                loadingState
            }
        }
    }

    private func summaryStrip(_ s: ServiceSummary) -> some View {
        let servers = nodes.filter { $0.group == "infra" }.map(\.name)
        return HStack(spacing: 12) {
            kpiCard("Live now", "\(s.up)", icon: "bolt.fill", tint: emerald, note: "responding on this Mac")
            kpiCard(
                "Attention",
                "\(s.down + s.degraded)",
                icon: s.down > 0 ? "exclamationmark.triangle.fill" : "checkmark.shield.fill",
                tint: s.down > 0 ? .hRose : s.degraded > 0 ? .hOrange : emerald,
                note: s.down > 0 ? "\(s.down) stopped" : s.degraded > 0 ? "\(s.degraded) degraded" : "all healthy"
            )
            kpiCard("Local models", "\(s.infra_up)", icon: "cpu", tint: .hViolet, note: servers.isEmpty ? "none set up" : servers.joined(separator: " · "))
            kpiCard("Standby", "\(s.idle)", icon: "moon.zzz.fill", tint: .hMut, note: "on-demand & idle")
        }
    }

    private func kpiCard(_ label: String, _ value: String, icon: String, tint: Color, note: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 7) {
                Image(systemName: icon)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(tint)
                    .frame(width: 22, height: 22)
                    .background(tint.opacity(0.14), in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                Text(label)
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(Color.hMut)
                Spacer(minLength: 0)
            }
            Text(value)
                .font(.system(size: 28, weight: .semibold))
                .monospacedDigit()
                .foregroundStyle(Color.hInk)
            Text(note)
                .font(.system(size: 11.5))
                .foregroundStyle(Color.hMut)
                .lineLimit(1)
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .housePanel(16)
    }

    private var toolbar: some View {
        HStack(spacing: 10) {
            HStack(spacing: 3) {
                ForEach(AppsMode.allCases, id: \.self) { m in
                    let on = mode == m
                    Button {
                        withAnimation(.easeOut(duration: 0.15)) { mode = m }
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: m == .map ? "point.3.connected.trianglepath.dotted" : "square.grid.2x2")
                                .font(.system(size: 11, weight: .semibold))
                            Text(m.rawValue)
                                .font(.system(size: 12, weight: on ? .semibold : .medium))
                        }
                        .foregroundStyle(on ? Color.hInk : Color.hMut)
                        .padding(.horizontal, 11)
                        .frame(height: 28)
                        .background(on ? Color.white.opacity(0.11) : Color.clear, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                    }
                    .buttonStyle(.fullArea)
                }
            }
            .padding(3)
            .background(Color.white.opacity(0.04), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(Color.hLine, lineWidth: 1))

            HStack(spacing: 4) {
                ForEach(AppsFilter.allCases, id: \.self) { f in
                    let on = filter == f
                    Button {
                        withAnimation(.easeOut(duration: 0.15)) { filter = f }
                    } label: {
                        Text(f.rawValue)
                            .font(.system(size: 12, weight: on ? .semibold : .regular))
                            .foregroundStyle(on ? Color.hInk : Color.hMut)
                            .padding(.horizontal, 10)
                            .frame(height: 26)
                            .background(on ? Color.white.opacity(0.09) : Color.clear, in: Capsule())
                    }
                    .buttonStyle(.fullArea)
                }
            }

            Spacer()

            HStack(spacing: 6) {
                StatusDot(color: emerald, size: 6, glowing: true)
                Text("Live · 5s probe")
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(Color.hMut)
            }
            .padding(.horizontal, 10)
            .frame(height: 26)
            .background(emerald.opacity(0.08), in: Capsule())
            .overlay(Capsule().strokeBorder(emerald.opacity(0.22), lineWidth: 0.8))

            ActionChip(label: "Probe now", icon: "arrow.clockwise", tint: .hSoft) {
                store.refreshServices()
            }
        }
    }

    private func topologyView(_ list: [ServiceNode]) -> some View {
        let apps = list.filter { $0.group == "app" }
        let services = list.filter { $0.group == "service" || $0.group == "tool" }
        let infra = list.filter { $0.group == "infra" }
        let focusId = hoveredId ?? selectedId
        let activeEdges = connectedSet(focusId, in: list)

        return VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .top, spacing: 40) {
                laneColumn("Desktop & Menu Bar", tint: .hSky, nodes: apps, focusId: focusId, connected: activeEdges)
                laneColumn("Local Services & Dev Servers", tint: emerald, nodes: services, focusId: focusId, connected: activeEdges)
                laneColumn("Local AI Infra", tint: .hViolet, nodes: infra, focusId: focusId, connected: activeEdges)
            }
            .padding(20)
            .backgroundPreferenceValue(NodeBoundsKey.self) { anchors in
                GeometryReader { proxy in
                    Canvas { ctx, _ in
                        drawConnections(ctx: &ctx, proxy: proxy, anchors: anchors, nodes: list, focusId: focusId)
                    }
                }
            }
            .housePanel(20)

            HStack(spacing: 16) {
                legendDot(emerald, "live / healthy")
                legendDot(.hOrange, "degraded")
                legendDot(.hRose, "stopped")
                legendDot(Color.white.opacity(0.28), "standby / idle")
                Spacer()
                Text("Hover a node to trace dependencies · Click to inspect or open")
                    .font(.system(size: 11.5))
                    .foregroundStyle(Color.hMut)
            }
        }
    }

    private func laneColumn(_ title: String, tint: Color, nodes: [ServiceNode], focusId: String?, connected: Set<String>) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionTitle(text: title, count: nodes.count, tint: tint)
                .padding(.bottom, 2)
            if nodes.isEmpty {
                Text("None")
                    .font(.system(size: 12))
                    .foregroundStyle(Color.hMut)
                    .padding(.vertical, 12)
            } else {
                ForEach(nodes) { node in
                    let dimmed = focusId != nil && !connected.contains(node.id)
                    topologyNode(node, selected: selectedId == node.id, dimmed: dimmed)
                        .anchorPreference(key: NodeBoundsKey.self, value: .bounds) { [node.id: $0] }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .topLeading)
    }

    private func topologyNode(_ node: ServiceNode, selected: Bool, dimmed: Bool) -> some View {
        let dotColor = statusColor(node.status)
        let accent = node.status == "down" ? Color.hRose : node.status == "degraded" ? Color.hOrange : groupTint(node.group)
        let live = node.status == "up"
        return Button {
            withAnimation(.easeOut(duration: 0.15)) {
                selectedId = selected ? nil : node.id
            }
        } label: {
            HStack(spacing: 10) {
                nodeIcon(node, accent: accent)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(node.name)
                            .font(.system(size: 13.5, weight: .semibold))
                            .foregroundStyle(Color.hInk)
                            .lineLimit(1)
                        Spacer(minLength: 2)
                        if let port = node.port {
                            Text(":\(String(port))")
                                .font(.system(size: 11, weight: .semibold, design: .monospaced))
                                .foregroundStyle(live ? accent : Color.hMut)
                                .padding(.horizontal, 6)
                                .padding(.vertical, 1.5)
                                .background((live ? accent : Color.white).opacity(live ? 0.14 : 0.06), in: Capsule())
                        }
                    }
                    HStack(spacing: 6) {
                        StatusDot(color: dotColor, size: 6, glowing: live || node.status == "down")
                        Text(node.detail)
                            .font(.system(size: 11.5))
                            .foregroundStyle(node.status == "down" ? Color.hRose : Color.hMut)
                            .lineLimit(1)
                    }
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                LinearGradient(
                    colors: [
                        selected ? accent.opacity(0.18) : Color(hex: 0x191f2c),
                        selected ? accent.opacity(0.08) : Color(hex: 0x131722),
                    ],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                ),
                in: RoundedRectangle(cornerRadius: 13, style: .continuous)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 13, style: .continuous)
                    .strokeBorder(
                        selected ? accent.opacity(0.75) : live ? accent.opacity(0.28) : Color.hLine,
                        lineWidth: selected ? 1.5 : 1
                    )
            )
            .opacity(dimmed ? 0.35 : 1)
            .contentShape(Rectangle())
        }
        .buttonStyle(.fullArea)
        .onHover { over in
            hoveredId = over ? node.id : (hoveredId == node.id ? nil : hoveredId)
        }
    }

    @ViewBuilder
    private func nodeIcon(_ node: ServiceNode, accent: Color) -> some View {
        if let appPath = node.app_path, FileManager.default.fileExists(atPath: appPath) {
            Image(nsImage: AppIconCache.icon(for: appPath))
                .resizable()
                .frame(width: 26, height: 26)
                .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
        } else {
            Image(systemName: groupIcon(node.group))
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(node.status == "up" ? accent : Color.hMut)
                .frame(width: 26, height: 26)
                .background((node.status == "up" ? accent : Color.white).opacity(node.status == "up" ? 0.14 : 0.05), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
        }
    }

    private func connectedSet(_ focus: String?, in list: [ServiceNode]) -> Set<String> {
        guard let focus else { return [] }
        var set: Set<String> = [focus]
        for n in list {
            if n.id == focus {
                set.formUnion(n.depends_on)
            }
            if n.depends_on.contains(focus) {
                set.insert(n.id)
            }
        }
        return set
    }

    private func drawConnections(
        ctx: inout GraphicsContext,
        proxy: GeometryProxy,
        anchors: [String: Anchor<CGRect>],
        nodes: [ServiceNode],
        focusId: String?
    ) {
        let byId = Dictionary(nodes.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        for src in nodes {
            guard let srcAnchor = anchors[src.id] else { continue }
            let srcRect = proxy[srcAnchor]
            for dstId in src.depends_on {
                guard let dstAnchor = anchors[dstId], let dst = byId[dstId] else { continue }
                let dstRect = proxy[dstAnchor]

                let highlighted = focusId == nil || focusId == src.id || focusId == dst.id
                let bothUp = src.status == "up" && dst.status == "up"
                let broken = src.status == "down" || dst.status == "down" || src.status == "degraded" || dst.status == "degraded"

                let sameColumn = abs(srcRect.midX - dstRect.midX) < 40
                var path = Path()
                if sameColumn {
                    let x = srcRect.maxX - 6
                    let start = CGPoint(x: x, y: srcRect.midY)
                    let end = CGPoint(x: x, y: dstRect.midY)
                    let bulge = min(30, max(16, abs(end.y - start.y) * 0.25))
                    path.move(to: start)
                    path.addCurve(
                        to: end,
                        control1: CGPoint(x: x + bulge, y: start.y),
                        control2: CGPoint(x: x + bulge, y: end.y)
                    )
                } else {
                    let goingRight = dstRect.midX > srcRect.midX
                    let start = CGPoint(x: goingRight ? srcRect.maxX : srcRect.minX, y: srcRect.midY)
                    let end = CGPoint(x: goingRight ? dstRect.minX : dstRect.maxX, y: dstRect.midY)
                    let dx = abs(end.x - start.x) * 0.52
                    path.move(to: start)
                    path.addCurve(
                        to: end,
                        control1: CGPoint(x: start.x + (goingRight ? dx : -dx), y: start.y),
                        control2: CGPoint(x: end.x - (goingRight ? dx : -dx), y: end.y)
                    )
                }

                let baseColor: Color = broken ? .hRose : bothUp ? groupTint(dst.group) : Color.white.opacity(0.28)
                let opacity: Double = highlighted ? (focusId != nil ? 0.85 : (bothUp ? 0.48 : 0.22)) : 0.08
                let width: CGFloat = (focusId != nil && highlighted) ? 2.2 : (bothUp ? 1.5 : 1.0)
                let style = StrokeStyle(lineWidth: width, lineCap: .round, dash: bothUp ? [] : [4, 4])
                ctx.stroke(path, with: .color(baseColor.opacity(opacity)), style: style)
            }
        }
    }

    private func cardsView(_ list: [ServiceNode]) -> some View {
        let sections: [(String, Color, [ServiceNode])] = [
            ("Always-on services", emerald, list.filter { $0.group == "service" }),
            ("Desktop & menu bar apps", .hSky, list.filter { $0.group == "app" }),
            ("On-demand & dev servers", .hAmber, list.filter { $0.group == "tool" }),
            ("Local AI models", .hViolet, list.filter { $0.group == "infra" }),
        ]
        return VStack(alignment: .leading, spacing: 22) {
            ForEach(sections.filter { !$0.2.isEmpty }, id: \.0) { title, tint, items in
                VStack(alignment: .leading, spacing: 10) {
                    SectionTitle(text: title, count: items.count, tint: tint)
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 270), spacing: 12)], spacing: 12) {
                        ForEach(items) { node in
                            serviceCard(node)
                        }
                    }
                }
            }
        }
    }

    private func serviceCard(_ node: ServiceNode) -> some View {
        let on = selectedId == node.id
        let accent = node.status == "down" ? Color.hRose : node.status == "degraded" ? Color.hOrange : groupTint(node.group)
        return Button {
            withAnimation(.easeOut(duration: 0.15)) { selectedId = on ? nil : node.id }
        } label: {
            VStack(alignment: .leading, spacing: 11) {
                HStack(spacing: 10) {
                    nodeIcon(node, accent: accent)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(node.name)
                            .font(.system(size: 14.5, weight: .semibold))
                            .foregroundStyle(Color.hInk)
                            .lineLimit(1)
                        Text(node.detail)
                            .font(.system(size: 11.5))
                            .foregroundStyle(Color.hMut)
                            .lineLimit(1)
                    }
                    Spacer(minLength: 4)
                    StatusDot(color: statusColor(node.status), size: 7, glowing: node.status == "up" || node.status == "down")
                }
                HStack(spacing: 6) {
                    if let port = node.port {
                        Pill(text: ":\(String(port))", tint: node.status == "up" ? accent : .hMut, icon: "network")
                    }
                    if let ms = node.latency_ms {
                        Pill(text: "\(ms)ms", tint: ms > 200 ? .hAmber : emerald, icon: "bolt.fill")
                    }
                    if let mem = node.mem_mb, mem > 0 {
                        Pill(text: "\(mem) MB", tint: .hSoft)
                    }
                    Spacer(minLength: 0)
                    quickButton(node)
                }
            }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .housePanel(16, accent: on ? accent : nil)
            .contentShape(Rectangle())
        }
        .buttonStyle(.fullArea)
    }

    @ViewBuilder
    private func quickButton(_ node: ServiceNode) -> some View {
        if let urlStr = node.url, node.status == "up", let url = URL(string: urlStr) {
            Button {
                NSWorkspace.shared.open(url)
            } label: {
                Image(systemName: "arrow.up.right.square")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(Color.hSoft)
                    .frame(width: 26, height: 23)
            }
            .buttonStyle(.fullArea)
            .help("Open \(urlStr)")
        } else if let appPath = node.app_path, FileManager.default.fileExists(atPath: appPath) {
            Button {
                openAppBundle(appPath)
            } label: {
                Image(systemName: "arrow.up.forward.app")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(Color.hSky)
                    .frame(width: 26, height: 23)
            }
            .buttonStyle(.fullArea)
            .help("Open \(node.name)")
        }
    }

    private func inspector(_ node: ServiceNode) -> some View {
        let accent = node.status == "down" ? Color.hRose : groupTint(node.group)
        let upstream = nodes.filter { $0.depends_on.contains(node.id) }
        let downstream = nodes.filter { node.depends_on.contains($0.id) }
        return VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 12) {
                nodeIcon(node, accent: accent)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 8) {
                        Text(node.name)
                            .font(.system(size: 18, weight: .semibold))
                            .foregroundStyle(Color.hInk)
                        Pill(text: node.status.uppercased(), tint: statusColor(node.status))
                        if let proj = node.project {
                            Pill(text: proj, tint: .hSoft, icon: "folder")
                        }
                    }
                    Text(node.detail)
                        .font(.system(size: 12.5))
                        .foregroundStyle(Color.hMut)
                }
                Spacer()
                CloseButton { withAnimation(.easeOut(duration: 0.15)) { selectedId = nil } }
            }

            HStack(spacing: 10) {
                if let urlStr = node.url, let url = URL(string: urlStr) {
                    let display = url.host.map { h in url.port.map { "\(h):\($0)" } ?? h } ?? urlStr
                    ActionChip(label: "Open \(display)", icon: "safari", tint: emerald) {
                        NSWorkspace.shared.open(url)
                    }
                    ActionChip(label: copiedId == node.id ? "Copied" : "Copy URL", icon: copiedId == node.id ? "checkmark" : "doc.on.doc", tint: .hSoft) {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(urlStr, forType: .string)
                        copiedId = node.id
                    }
                }
                if let appPath = node.app_path, FileManager.default.fileExists(atPath: appPath) {
                    ActionChip(label: node.status == "up" ? "Focus \(node.name)" : "Launch \(node.name)", icon: "macwindow", tint: .hSky) {
                        openAppBundle(appPath)
                    }
                }
                if let label = node.label {
                    ActionChip(label: "View Logs", icon: "doc.text.magnifyingglass", tint: .hAmber) {
                        nav.open(1, label)
                    }
                }
                Spacer()
            }

            HStack(spacing: 12) {
                if let pid = node.pid {
                    metaTile("PID", String(pid))
                }
                if let ms = node.latency_ms {
                    metaTile("Health latency", "\(ms) ms")
                }
                if let mem = node.mem_mb, mem > 0 {
                    metaTile("Memory", "\(mem) MB")
                }
                if let up = node.uptime, !up.isEmpty {
                    metaTile("Uptime", up)
                }
                if let label = node.label {
                    metaTile("LaunchAgent", label)
                }
            }

            if !upstream.isEmpty || !downstream.isEmpty {
                HStack(spacing: 18) {
                    if !upstream.isEmpty {
                        HStack(spacing: 6) {
                            Text("Used by")
                                .font(.system(size: 11.5))
                                .foregroundStyle(Color.hMut)
                            ForEach(upstream) { u in
                                Button { selectedId = u.id } label: {
                                    Pill(text: u.name, tint: statusColor(u.status))
                                }
                                .buttonStyle(.fullArea)
                            }
                        }
                    }
                    if !downstream.isEmpty {
                        HStack(spacing: 6) {
                            Text("Talks to")
                                .font(.system(size: 11.5))
                                .foregroundStyle(Color.hMut)
                            ForEach(downstream) { d in
                                Button { selectedId = d.id } label: {
                                    Pill(text: d.name, tint: statusColor(d.status))
                                }
                                .buttonStyle(.fullArea)
                            }
                        }
                    }
                }
            }
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .housePanel(18, accent: accent)
    }

    private func metaTile(_ label: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(label)
                .font(.system(size: 11))
                .foregroundStyle(Color.hMut)
            Text(value)
                .font(.system(size: 13, weight: .medium, design: .monospaced))
                .foregroundStyle(Color.hInk)
                .lineLimit(1)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(Color.white.opacity(0.04), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }

    private func openAppBundle(_ path: String) {
        NSWorkspace.shared.openApplication(at: URL(fileURLWithPath: path), configuration: NSWorkspace.OpenConfiguration())
    }

    private func legendDot(_ color: Color, _ label: String) -> some View {
        HStack(spacing: 6) {
            Circle().fill(color).frame(width: 7, height: 7)
            Text(label).font(.system(size: 11.5)).foregroundStyle(Color.hMut)
        }
    }

    private var emptyState: some View {
        VStack(spacing: 8) {
            Image(systemName: filter == .issues ? "checkmark.circle.fill" : "circle.hexagongrid")
                .font(.system(size: 28))
                .foregroundStyle(filter == .issues ? emerald : Color.hMut)
            Text(filter == .issues ? "All services healthy" : "No matching services")
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(Color.hInk)
            Text(filter == .issues ? "No stopped or degraded dev apps right now." : "Try switching back to All.")
                .font(.system(size: 12.5))
                .foregroundStyle(Color.hMut)
        }
        .frame(maxWidth: .infinity, minHeight: 160)
        .housePanel(18)
    }

    private var loadingState: some View {
        HStack(spacing: 10) {
            ProgressView().controlSize(.small)
            Text("Probing local apps, ports, and model servers…")
                .font(.system(size: 13.5))
                .foregroundStyle(Color.hMut)
        }
        .frame(maxWidth: .infinity, minHeight: 140)
        .housePanel(18)
    }
}
