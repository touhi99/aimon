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
        if !s.claudePlanOn {
            let font = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .medium)
            let agy = s.antigravity
            let agyToday = agy?.today_tokens ?? 0
            if let al = s.agy_limits, al.source == "live" || al.source == "stale",
               let sesRem = al.session?.remaining_pct ?? al.weekly?.remaining_pct {
                let wkRem = al.weekly?.remaining_pct ?? sesRem
                let useWeek = wkRem <= 15 && wkRem < sesRem
                let rem = useWeek ? wkRem : sesRem
                let key = "agy:\(Int(rem.rounded())):\(useWeek):\(stoppedKey)"
                if key != lastBarKey {
                    lastBarKey = key
                    let renderer = ImageRenderer(content: RingIcon(fraction: rem / 100))
                    renderer.scale = NSScreen.main?.backingScaleFactor ?? 2
                    if let img = renderer.nsImage { img.isTemplate = true; b.image = img; b.imagePosition = .imageLeft }
                    let color: NSColor = rem <= 15 ? .systemRed : rem <= 40 ? .systemOrange : .labelColor
                    let out = NSMutableAttributedString(string: " " + (useWeek ? "wk " : "") + "\(Int(rem.rounded()))%", attributes: [.font: font, .foregroundColor: color])
                    markStopped(out, font)
                    b.attributedTitle = out
                }
                let agyTok = agyToday > 0 ? "\nAntigravity today: \(Fmt.tokens(agyToday))" : ""
                b.toolTip = "Antigravity (Gemini): \(Int(sesRem.rounded()))% of 5-hour limit left, \(Int(wkRem.rounded()))% of weekly limit left." + agyTok + "\nAPI spend today: \(Fmt.money(s.api.today))" + stoppedNote
                return
            }
            let label: String = if agyToday > 0 {
                "agy " + Fmt.tokens(agyToday)
            } else if s.api.today >= 0.005 {
                Fmt.money(s.api.today)
            } else {
                "AI Monitor"
            }
            let key = "txt:\(label):\(stoppedKey)"
            if key != lastBarKey {
                lastBarKey = key
                b.image = nil
                let t = NSMutableAttributedString(string: label, attributes: [.font: font])
                markStopped(t, font)
                b.attributedTitle = t
            }
            let agyNote = agyToday > 0
                ? "Antigravity today: \(Fmt.tokens(agyToday)) (\(Int(((agy?.cache_hit ?? 0) * 100).rounded()))% cache)\n"
                : ""
            b.toolTip = agyNote + "API spend today: \(Fmt.money(s.api.today))" + stoppedNote
            return
        }
        let ses = s.limits.session?.pct ?? 0, wk = s.limits.weekly?.pct ?? 0
        let useWeek = wk >= 85 && wk > ses
        let pct = useWeek ? wk : ses
        var agyBar: (text: String, low: Double)?
        var agyTip = ""
        if let al = s.agy_limits, al.source == "live" || al.source == "stale",
           let sesRem = al.session?.remaining_pct ?? al.weekly?.remaining_pct {
            let wkRem = al.weekly?.remaining_pct ?? sesRem
            let low = wkRem <= 15 && wkRem < sesRem
            let rem = low ? wkRem : sesRem
            agyBar = ("agy " + (low ? "wk " : "") + "\(Int(rem.rounded()))% left", rem)
            agyTip = "\nAntigravity: \(Int(sesRem.rounded()))% of the 5-hour limit left, \(Int(wkRem.rounded()))% of the week left."
        }
        let key = "claude:\(Int(pct.rounded())):\(useWeek):\(agyBar?.text ?? ""):\(stoppedKey)"
        if key != lastBarKey {
            lastBarKey = key
            let renderer = ImageRenderer(content: RingIcon(fraction: pct / 100))
            renderer.scale = NSScreen.main?.backingScaleFactor ?? 2
            if let img = renderer.nsImage { img.isTemplate = true; b.image = img; b.imagePosition = .imageLeft }
            let color: NSColor = pct >= 85 ? .systemRed : pct >= 60 ? .systemOrange : .labelColor
            let font = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .medium)
            let out = NSMutableAttributedString(string: " " + (useWeek ? "wk " : "") + "\(Int(pct.rounded()))%", attributes: [.font: font, .foregroundColor: color])
            if let agyBar {
                let agyColor: NSColor = agyBar.low <= 15 ? .systemRed : agyBar.low <= 40 ? .systemOrange : .labelColor
                out.append(NSAttributedString(string: "  " + agyBar.text, attributes: [.font: font, .foregroundColor: agyColor]))
            }
            markStopped(out, font)
            b.attributedTitle = out
        }
        b.toolTip = "Claude Pro: \(Int(ses.rounded()))% of the 5-hour session used, \(Int(wk.rounded()))% of the week used." + agyTip + "\nAPI spend today: \(Fmt.money(s.api.today))" + stoppedNote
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

struct RingIcon: View {
    let fraction: Double
    var body: some View {
        ZStack {
            Circle().stroke(Color.black.opacity(0.3), lineWidth: 2.2)
            Circle().trim(from: 0, to: max(0.04, min(fraction, 1))).stroke(Color.black, style: StrokeStyle(lineWidth: 2.2, lineCap: .round)).rotationEffect(.degrees(-90))
        }.frame(width: 13, height: 13).padding(0.5)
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
