import AppKit
import SwiftUI

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate, NSPopoverDelegate {
    let store = Store()
    var item: NSStatusItem!
    let popover = NSPopover()
    let nav = Nav()
    var window: NSWindow?
    var timeTimer: Timer?
    private var lastBarKey: String = ""

    func applicationDidFinishLaunching(_ n: Notification) {
        let id = Bundle.main.bundleIdentifier ?? "dev.aimon.app"
        let me = ProcessInfo.processInfo.processIdentifier
        if NSRunningApplication.runningApplications(withBundleIdentifier: id).contains(where: { $0.processIdentifier != me }) {
            exit(0)
        }
        item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        item.button?.target = self
        item.button?.action = #selector(toggle)
        popover.behavior = .transient
        popover.delegate = self
        popover.contentViewController = NSHostingController(rootView: MenuView(store: store) { [weak self] page, project in self?.openWindow(page, project: project) })
        store.onChange = { [weak self] in self?.updateBar() }
        updateBar()
        store.start()
        store.startScanner()
        store.startHardware(recording: true)
        startTimeTracking()
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.store.maybeRunScanner() }
        }
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main) { [weak self] n in
            guard let path = (n.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication)?.bundleURL?.path else { return }
            MainActor.assumeIsolated {
                guard let self, self.store.trackedApps.contains(path) else { return }
                self.store.recordUse(path)
            }
        }
    }

    func startTimeTracking() {
        timeTimer = Timer.scheduledTimer(withTimeInterval: 15, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, let path = NSWorkspace.shared.frontmostApplication?.bundleURL?.path,
                      self.store.trackedApps.contains(path) else { return }
                let idle = CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: CGEventType(rawValue: ~0)!)
                if idle < 120 { self.store.recordTime(path, 15) }
            }
        }
    }

    private func syncVisibility() {
        store.isUIVisible = (window?.isVisible == true) || popover.isShown
    }

    func updateBar() {
        guard let b = item.button else { return }
        guard let s = store.snap else { b.title = "AI Monitor"; return }
        let stoppedKey = stopped.joined(separator: ",") + "|" + urgentSecurity.joined(separator: ",")
        let font = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .medium)
        let agy = s.antigravity
        let agyToday = agy?.today_tokens ?? 0
        var gauges: [BarGauge] = []
        var tips: [String] = []
        func add(_ mark: String, _ name: String, _ session: Double?, _ weekly: Double?) {
            guard let tightest = [session, weekly].compactMap(\.self).max() else { return }
            let useWeek = (weekly ?? 0) >= 85 && (weekly ?? 0) > (session ?? 0)
            gauges.append(BarGauge(mark: mark, used: useWeek ? weekly ?? tightest : session ?? tightest))
            let parts = [session.map { "\(Int($0.rounded()))% of 5-hour limit" }, weekly.map { "\(Int($0.rounded()))% of week" }]
            tips.append("\(name) used: " + parts.compactMap(\.self).joined(separator: ", "))
        }
        if s.claudePlanOn { add("C", "Claude plan", s.limits.session?.pct, s.limits.weekly?.pct) }
        if let al = s.agy_limits, al.source == "live" || al.source == "stale" {
            add("A", "Antigravity", al.session?.pct, al.weekly?.pct)
        }
        if agyToday > 0 { tips.append("Antigravity today: \(Fmt.tokens(agyToday)) tokens") }
        tips.append("API spend today: \(Fmt.money(s.api.today))")
        let label: String = if !gauges.isEmpty {
            ""
        } else if agyToday > 0 {
            "agy " + Fmt.tokens(agyToday)
        } else if s.api.today >= 0.005 {
            Fmt.money(s.api.today)
        } else {
            "AI Monitor"
        }
        let key = gauges.map { "\($0.mark)\(Int($0.used.rounded()))" }.joined(separator: ",") + ":\(label):\(stoppedKey)"
        if key != lastBarKey {
            lastBarKey = key
            b.image = gauges.isEmpty ? nil : BarGauge.image(gauges)
            b.imagePosition = .imageLeft
            let title = NSMutableAttributedString(string: label, attributes: [.font: font])
            markStopped(title, font)
            b.attributedTitle = title
        }
        b.toolTip = tips.joined(separator: "\n") + stoppedNote
        b.setAccessibilityLabel(b.toolTip)
    }

    private var stopped: [String] { store.projects?.projects.flatMap { $0.down } ?? [] }
    private var urgentSecurity: [String] { store.projects?.projects.filter { $0.security?.urgent == true }.map(\.name) ?? [] }
    private var stoppedNote: String {
        (stopped.isEmpty ? "" : "\nStopped: " + stopped.joined(separator: ", "))
            + (urgentSecurity.isEmpty ? "" : "\nSecurity, act now: " + urgentSecurity.joined(separator: ", "))
    }
    private func markStopped(_ t: NSMutableAttributedString, _ font: NSFont) {
        if !stopped.isEmpty { t.append(NSAttributedString(string: "  ●", attributes: [.font: font, .foregroundColor: NSColor.systemRed])) }
        if !urgentSecurity.isEmpty { t.append(NSAttributedString(string: "  !", attributes: [.font: NSFont.systemFont(ofSize: font.pointSize, weight: .heavy), .foregroundColor: NSColor.systemRed])) }
    }

    func openWindow(_ page: Int, project: String? = nil) {
        popover.performClose(nil)
        nav.project = project
        nav.page = page
        if window == nil {
            let w = NSWindow(
                contentRect: NSRect(x: 0, y: 0, width: 1160, height: 800),
                styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                backing: .buffered,
                defer: false
            )
            w.title = "AI Monitor"
            w.titleVisibility = .hidden
            w.titlebarAppearsTransparent = true
            w.isMovableByWindowBackground = true
            w.appearance = NSAppearance(named: .darkAqua)
            w.backgroundColor = NSColor(red: 0.035, green: 0.043, blue: 0.063, alpha: 1)
            w.contentViewController = NSHostingController(rootView: AppWindowView(store: store, nav: nav))
            w.setContentSize(NSSize(width: 1160, height: 800))
            w.isReleasedWhenClosed = false
            w.setFrameAutosaveName("AIMonitorWindow")
            w.delegate = self
            w.center()
            window = w
        }
        NSApp.setActivationPolicy(.regular)
        window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        syncVisibility()
        store.recordUse("aimon")
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard let event = NSAppleEventManager.shared().currentAppleEvent,
              event.eventClass == AEEventClass(kCoreEventClass), event.eventID == AEEventID(kAEQuitApplication),
              event.attributeDescriptor(forKeyword: AEKeyword(kAEQuitReason)) == nil else {
            store.flushPendingTime()
            return .terminateNow
        }
        window?.close()
        return .terminateCancel
    }

    func windowWillClose(_ n: Notification) {
        NSApp.setActivationPolicy(.accessory)
        syncVisibility()
    }

    func popoverDidClose(_ notification: Notification) {
        syncVisibility()
    }

    @objc func toggle() {
        guard let b = item.button else { return }
        if popover.isShown {
            popover.performClose(nil)
        } else {
            store.recordUse("aimon")
            popover.show(relativeTo: b.bounds, of: b, preferredEdge: .minY)
            popover.contentViewController?.view.window?.makeKey()
            syncVisibility()
        }
    }
}

struct BarGauge {
    let mark: String
    let used: Double

    static func image(_ gauges: [BarGauge]) -> NSImage {
        let side: CGFloat = 18, gap: CGFloat = 5
        let width = CGFloat(gauges.count) * (side + gap) - gap
        return NSImage(size: NSSize(width: width, height: side), flipped: false) { _ in
            for (i, gauge) in gauges.enumerated() {
                gauge.draw(in: NSRect(x: CGFloat(i) * (side + gap), y: 0, width: side, height: side))
            }
            return true
        }
    }

    private func draw(in rect: NSRect) {
        let color: NSColor = used >= 85 ? .systemRed : used >= 60 ? .systemOrange : .labelColor
        let ring = rect.insetBy(dx: 1.5, dy: 1.5)
        let track = NSBezierPath(ovalIn: ring)
        track.lineWidth = 2
        NSColor.labelColor.withAlphaComponent(0.25).setStroke()
        track.stroke()
        if used > 0 {
            let arc = NSBezierPath()
            arc.appendArc(withCenter: NSPoint(x: ring.midX, y: ring.midY), radius: ring.width / 2,
                          startAngle: 90, endAngle: 90 - 360 * min(max(used, 3), 100) / 100, clockwise: true)
            arc.lineWidth = 2
            arc.lineCapStyle = .round
            color.setStroke()
            arc.stroke()
        }
        let letter = NSAttributedString(string: mark, attributes: [
            .font: NSFont.systemFont(ofSize: 9, weight: .bold), .foregroundColor: NSColor.labelColor
        ])
        let size = letter.size()
        letter.draw(at: NSPoint(x: rect.midX - size.width / 2, y: rect.midY - size.height / 2))
    }
}

let app = NSApplication.shared
MainActor.assumeIsolated {
    if let out = ProcessInfo.processInfo.environment["AIMON_ICON"] {
        let r = ImageRenderer(content: AppMark(size: 824).padding(100))
        r.scale = 1
        if let img = r.nsImage, let tiff = img.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff) {
            try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: out))
        }
        exit(0)
    }
    if let i = CommandLine.arguments.firstIndex(of: "--png"), i + 1 < CommandLine.arguments.count {
        let out = CommandLine.arguments[i + 1]
        let store = Store()
        store.isUIVisible = true
        store.start()
        store.startHardware(recording: false)
        DispatchQueue.main.asyncAfter(deadline: .now() + 8) {
            let name = ProcessInfo.processInfo.environment["AIMON_OPEN"]
            if let name, let open = store.projects?.projects.first(where: { $0.name.caseInsensitiveCompare(name) == .orderedSame }) {
                store.loadCommits(open.path)
            }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 12) {
            let env = ProcessInfo.processInfo.environment
            let wide = env["AIMON_WINDOW"] != nil
            let size = NSSize(width: wide ? 1160 : 376, height: wide ? 860 : 900)
            for (name, scheme) in [("dark", NSAppearance.Name.darkAqua)] {
                let root = wide ? AnyView(AppWindowView(store: store, nav: Nav())) : AnyView(MenuView(store: store) { _, _ in })
                let host = NSHostingView(rootView: root)
                let win = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.borderless], backing: .buffered, defer: false)
                win.appearance = NSAppearance(named: scheme)
                win.contentView = host
                host.frame = NSRect(origin: .zero, size: size)
                for _ in 0..<5 { host.layoutSubtreeIfNeeded(); RunLoop.main.run(until: Date().addingTimeInterval(0.15)) }
                let h = wide ? size.height : host.fittingSize.height
                host.frame = NSRect(x: 0, y: 0, width: size.width, height: h)
                win.setContentSize(NSSize(width: size.width, height: h))
                host.layoutSubtreeIfNeeded()
                if let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) {
                    host.cacheDisplay(in: host.bounds, to: rep)
                    try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: out + "-" + name + ".png"))
                }
            }
            exit(0)
        }
        app.run()
        return
    }
    let delegate = AppDelegate()
    app.delegate = delegate
    app.setActivationPolicy(.accessory)
    app.run()
}
