import SwiftUI

@MainActor
final class Nav: ObservableObject {
    let explorer = Explorer()
    @Published var page = Int(ProcessInfo.processInfo.environment["AIMON_TAB"] ?? "") ?? 6
    @Published var tile = HardwareTile(rawValue: ProcessInfo.processInfo.environment["AIMON_TILE"] ?? "") ?? .heat
    @Published var service: String?
    @Published var project = ProcessInfo.processInfo.environment["AIMON_OPEN"] {
        didSet { if let chosen = project.flatMap(HardwareTile.init(rawValue:)) { tile = chosen } }
    }

    func open(_ page: Int, _ item: String? = nil) {
        service = page == 1 ? item : nil
        project = page == 1 ? nil : item
        self.page = page
    }
}

private struct PageEntry: Identifiable {
    let id: Int
    let label: String
    let subtitle: String
    let icon: String
}

struct AppWindowView: View {
    @ObservedObject var store: Store
    @ObservedObject var nav: Nav

    private let entries = [
        PageEntry(id: 6, label: "Overview", subtitle: "Health, usage, and active workspace pulse", icon: "square.grid.2x2.fill"),
        PageEntry(id: 1, label: "Explorer", subtitle: "Every connection, command, model call and service log", icon: "waveform.path.ecg"),
        PageEntry(id: 7, label: "Live Apps", subtitle: "Running services, desktop apps, ports, and local models", icon: "circle.hexagongrid.fill"),
        PageEntry(id: 8, label: "Hardware", subtitle: "Heat, GPU, CPU, memory, SSD and battery, and the apps behind them", icon: "cpu.fill"),
        PageEntry(id: 3, label: "Projects", subtitle: "Repositories, commits, ports, and app time", icon: "folder.fill"),
        PageEntry(id: 0, label: "Spend", subtitle: "Plan limits, API spend, and token trends", icon: "chart.bar.fill"),
    ]

    private var currentEntry: PageEntry {
        entries.first { $0.id == nav.page } ?? entries[0]
    }

    private var hasDown: Bool {
        (store.services?.summary.down ?? 0) > 0 || store.activeAttention.contains { $0.level == .red }
    }

    var body: some View {
        HStack(spacing: 0) {
            sidebar
            ZStack(alignment: .topLeading) {
                Color.hBg
                Glow(color: hasDown ? .hRose : emerald, secondary: .hSky)
                if nav.page == 1 {
                    VStack(alignment: .leading, spacing: 16) {
                        pageHeader
                        ExplorerPage(store: store, nav: nav, x: nav.explorer)
                    }
                    .padding(.horizontal, 30)
                    .padding(.top, 26)
                    .frame(maxWidth: 1600, maxHeight: .infinity, alignment: .topLeading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 22) {
                            pageHeader
                            switch nav.page {
                            case 0: SpendPage(store: store)
                            case 3: ProjectsPage(store: store, nav: nav)
                            case 7: AppsPage(store: store, nav: nav)
                            case 8: HardwarePage(store: store, nav: nav)
                            default: OverviewView(store: store, nav: nav)
                            }
                        }
                        .padding(.horizontal, 30)
                        .padding(.top, 26)
                        .padding(.bottom, 40)
                        .frame(maxWidth: 1080, alignment: .leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(Color.hLine, lineWidth: 1))
            .padding(.top, 10)
            .padding(.bottom, 10)
            .padding(.trailing, 10)
        }
        .background(Color.hSide)
        .environment(\.colorScheme, .dark)
        .frame(minWidth: 940, minHeight: 640)
    }

    private var pageHeader: some View {
        HStack(alignment: .bottom, spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text(currentEntry.label)
                    .font(.system(size: 26, weight: .semibold))
                    .tracking(-0.4)
                    .foregroundStyle(Color.hInk)
                Text(currentEntry.subtitle)
                    .font(.system(size: 12.5))
                    .foregroundStyle(Color.hMut)
            }
            Spacer()
            if let s = store.services?.summary, nav.page != 7 {
                Button { nav.page = 7 } label: {
                    HStack(spacing: 7) {
                        StatusDot(color: s.down > 0 ? .hRose : emerald, size: 6, glowing: true)
                        Text(s.down > 0 ? "\(s.up) live · \(s.down) down" : "\(s.up) live")
                            .font(.system(size: 12, weight: .medium))
                            .monospacedDigit()
                            .foregroundStyle(Color.hInk)
                        Image(systemName: "chevron.right")
                            .font(.system(size: 9.5, weight: .semibold))
                            .foregroundStyle(Color.hMut)
                    }
                    .padding(.horizontal, 11)
                    .frame(height: 28)
                    .background(Color.white.opacity(0.05), in: Capsule())
                    .overlay(Capsule().strokeBorder(Color.hLine, lineWidth: 1))
                }
                .buttonStyle(.fullArea)
            }
        }
    }

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 10) {
                AppMark(size: 32).shadow(color: emerald.opacity(0.35), radius: 8)
                VStack(alignment: .leading, spacing: 1) {
                    Text("AI Monitor")
                        .font(.system(size: 14.5, weight: .semibold))
                        .foregroundStyle(Color.hInk)
                    if let s = store.services?.summary {
                        Text(s.down > 0 ? "\(s.down) service down" : "\(s.up) apps live")
                            .font(.system(size: 11))
                            .foregroundStyle(s.down > 0 ? Color.hRose : emerald)
                    } else {
                        Text("Local dev monitor")
                            .font(.system(size: 11))
                            .foregroundStyle(Color.hMut)
                    }
                }
            }
            .padding(.horizontal, 8)
            .padding(.top, 36)
            .padding(.bottom, 16)

            ForEach(entries) { e in
                let on = nav.page == e.id
                Button { nav.page = e.id } label: {
                    HStack(spacing: 10) {
                        Image(systemName: e.icon)
                            .font(.system(size: 12.5, weight: on ? .semibold : .regular))
                            .foregroundStyle(on ? emerald : Color.hMut)
                            .frame(width: 18)
                        Text(e.label)
                            .font(.system(size: 13.5, weight: on ? .semibold : .regular))
                        Spacer(minLength: 0)
                        sidebarBadge(for: e.id)
                    }
                    .foregroundStyle(on ? Color.hInk : Color.hSoft)
                    .padding(.horizontal, 10)
                    .frame(maxWidth: .infinity, minHeight: 34, alignment: .leading)
                    .background(
                        on ? Color.white.opacity(0.08) : Color.clear,
                        in: RoundedRectangle(cornerRadius: 9, style: .continuous)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 9, style: .continuous)
                            .strokeBorder(on ? Color.white.opacity(0.08) : Color.clear, lineWidth: 1)
                    )
                    .contentShape(Rectangle())
                }
                .buttonStyle(.fullArea)
            }

            Spacer()

            VStack(alignment: .leading, spacing: 8) {
                Divider().overlay(Color.hLine)
                HStack(spacing: 8) {
                    StatusDot(color: store.staleNote != nil ? .hRose : store.isRefreshing ? .hSky : emerald, size: 6, glowing: store.isRefreshing)
                    Text(store.staleNote ?? (store.isRefreshing ? "Updating…" : "Auto-sync on"))
                        .font(.system(size: 11.5))
                        .foregroundStyle(store.staleNote == nil ? Color.hMut : Color.hRose)
                        .help(store.error ?? "")
                    Spacer()
                    Button {
                        store.refreshServices()
                        store.refresh(forceFull: true)
                    } label: {
                        Image(systemName: "arrow.clockwise")
                            .font(.system(size: 11.5, weight: .semibold))
                            .foregroundStyle(Color.hSoft)
                            .frame(width: 26, height: 26)
                            .background(Color.white.opacity(0.05), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                    }
                    .buttonStyle(.fullArea)
                    .help("Refresh now")
                }
                .padding(.horizontal, 6)
            }
        }
        .padding(.horizontal, 10)
        .padding(.bottom, 14)
        .frame(width: 214)
    }

    @ViewBuilder
    private func sidebarBadge(for id: Int) -> some View {
        if id == 6, !store.activeAttention.isEmpty {
            let red = store.activeAttention.contains { $0.level == .red }
            badgePill("\(store.activeAttention.count)", tint: red ? .hRose : .hOrange)
        } else if id == 7, let s = store.services?.summary {
            if s.down > 0 {
                badgePill("\(s.down)!", tint: .hRose)
            } else if s.up > 0 {
                badgePill("\(s.up)", tint: emerald)
            }
        } else if id == 8, store.hardware?.fanOn == true {
            badgePill("Fan on", tint: .hOrange)
        } else if id == 1, let logs = store.logs {
            let failing = logs.services.filter(\.failing).count
            if failing > 0 {
                badgePill("\(failing)", tint: .hRose)
            }
        }
    }

    private func badgePill(_ text: String, tint: Color) -> some View {
        Text(text)
            .font(.system(size: 10.5, weight: .semibold))
            .monospacedDigit()
            .padding(.horizontal, 6.5)
            .padding(.vertical, 1.5)
            .background(tint.opacity(0.16), in: Capsule())
            .foregroundStyle(tint)
    }
}
