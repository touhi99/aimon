import SwiftUI

private func clock(_ t: Int) -> String {
    let d = Date(timeIntervalSince1970: TimeInterval(t))
    return Calendar.current.isDateInToday(d) ? d.formatted(.dateTime.hour().minute().second()) : d.formatted(.dateTime.day().month(.abbreviated).hour().minute())
}

private func spent(_ s: Int?) -> String {
    guard let s else { return "" }
    return s < 1 ? "under 1 s" : s < 60 ? "\(s) s" : "\(s / 60) min \(s % 60) s"
}

private func color(_ e: Explore.Event) -> Color {
    if e.failed { return .hRose }
    return switch e.kind {
    case "connection": .hSky
    case "tool": (e.urls ?? []).isEmpty ? .hViolet : .hSky
    case "prompt": .hInk
    default: .hMut
    }
}

private func name(_ e: Explore.Event) -> String {
    switch e.kind {
    case "connection": e.who
    case "tool": (e.urls ?? []).isEmpty ? e.tool ?? "Tool" : "Web request"
    case "prompt": "Prompt"
    case "model": "Model call"
    default: "\(e.who) log"
    }
}

private func title(_ e: Explore.Event) -> String {
    if e.kind == "connection" { return e.title + ((e.port ?? "").isEmpty ? "" : ":\(e.port ?? "")") }
    if e.kind == "prompt" { return said(e.title) }
    if let url = e.urls?.first { return url }
    return e.title
}

private func said(_ prompt: String) -> String {
    prompt.replacingOccurrences(of: "^(\\[Image #\\d+\\]\\s*)+", with: "", options: .regularExpression)
}

private func side(_ e: Explore.Event) -> String {
    if let fail = e.fail, !fail.isEmpty { return fail }
    if e.kind == "connection" { return "\(Fmt.bytes(e.in ?? 0)) in, \(Fmt.bytes(e.out ?? 0)) out" }
    if e.kind == "model" { return "\(Fmt.tokens(e.read ?? 0)) tokens in" }
    return spent(e.secs)
}

struct ExplorerPage: View {
    @ObservedObject var store: Store
    @ObservedObject var nav: Nav
    @ObservedObject var x: Explorer

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            controls
            if x.kind == .log {
                ScrollView { LogsPage(store: store, nav: nav).padding(.bottom, 24) }
            } else if let d = x.data, !(x.failed && x.waiting) {
                heading(d)
                HStack(alignment: .top, spacing: 16) {
                    ScrollView {
                        VStack(spacing: 16) {
                            if x.session == nil, x.kind == .all, x.search.isEmpty { FlowPanel(x: x, flows: d.flows, since: d.since, from: d.from, all: $x.allPrograms) }
                            if x.session == nil { Timeline(x: x, d: d) }
                            list(d)
                        }
                        .padding(.bottom, 24)
                    }
                    .id("\(x.kind.rawValue) \(x.session?.id ?? "")")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    DetailPanel(store: store, x: x).frame(width: 360).frame(maxHeight: .infinity, alignment: .top).padding(.bottom, 20)
                }
                .opacity(x.waiting ? 0.5 : 1)
            } else {
                Text(x.failed ? "Could not read the records." : "Reading records…").font(.system(size: 14)).foregroundStyle(Color.hMut)
                    .frame(maxWidth: .infinity, minHeight: 160)
            }
        }
        .task(id: key) {
            if !x.search.isEmpty { try? await Task.sleep(for: .milliseconds(250)) }
            guard !Task.isCancelled else { return }
            await x.load(store)
        }
        .onChange(of: nav.service, initial: true) { if nav.service != nil { x.clear(); x.kind = .log } }
    }

    private var key: String {
        let refresh = x.zoom == nil ? "\(store.lastRefresh?.timeIntervalSince1970 ?? 0)" : ""
        return [x.kind.rawValue, x.who ?? "", x.reason ?? "", x.search, "\(x.hours)", "\(String(describing: x.zoom))", refresh].joined(separator: "|")
    }

    private var controls: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                HStack(spacing: 8) {
                    Image(systemName: "magnifyingglass").font(.system(size: 13)).foregroundStyle(Color.hMut)
                    TextField("Search commands, prompts, addresses, failures", text: $x.search)
                        .textFieldStyle(.plain).font(.system(size: 14)).foregroundStyle(Color.hInk)
                        .onChange(of: x.search) { if !x.search.isEmpty { x.session = nil; nav.service = nil; if x.kind == .log { x.kind = .all } } }
                    if !x.search.isEmpty {
                        Button { x.search = "" } label: { Image(systemName: "xmark.circle.fill").foregroundStyle(Color.hMut) }
                            .buttonStyle(.fullArea).accessibilityLabel("Clear search")
                    }
                }
                .padding(.horizontal, 12).frame(height: 36)
                .background(Color.white.opacity(0.05), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(Color.hLine, lineWidth: 1))
                RangePicker(options: [(days: 1, label: "1H"), (days: 24, label: "24H"), (days: 168, label: "7D"), (days: 720, label: "30D")], value: x.hours) { x.hours = $0; x.zoom = nil }
            }
            HStack(spacing: 6) {
                ForEach(EventKind.allCases) { k in
                    let on = x.kind == k
                    Button { x.session = nil; x.reason = nil; x.detail = nil; x.picked = nil; nav.service = nil; x.kind = k } label: {
                        Text(k.label).font(.system(size: 13, weight: on ? .semibold : .regular)).foregroundStyle(on ? Color.hInk : Color.hSoft)
                            .padding(.horizontal, 12).frame(height: 30)
                            .background(Color.white.opacity(on ? 0.11 : 0.03), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                    }
                    .buttonStyle(.fullArea)
                }
                Spacer()
                if let who = x.who { chip(who) { x.who = nil } }
                if let z = x.zoom { chip("\(clock(z.lowerBound)) to \(clock(z.upperBound))") { x.zoom = nil } }
                if let r = x.reason { chip(r) { x.reason = nil } }
                if let s = x.session { chip("Session: \(s.project)") { x.session = nil; x.trace = nil; x.detail = nil } }
            }
        }
    }

    private func chip(_ text: String, _ remove: @escaping () -> Void) -> some View {
        Button(action: remove) {
            HStack(spacing: 6) {
                Text(text).lineLimit(1)
                Image(systemName: "xmark").font(.system(size: 9, weight: .bold))
            }
            .font(.system(size: 12.5)).foregroundStyle(Color.hInk).padding(.horizontal, 10).frame(height: 28)
            .background(Color.hSky.opacity(0.18), in: Capsule())
        }
        .buttonStyle(.fullArea).help("Remove this filter")
    }

    private func heading(_ d: Explore) -> some View {
        let (main, sub) = words(d)
        return VStack(alignment: .leading, spacing: 4) {
            Text(main).font(.system(size: 24, weight: .semibold)).tracking(-0.3).foregroundStyle(Color.hInk).fixedSize(horizontal: false, vertical: true)
            Text(sub).font(.system(size: 13)).foregroundStyle(Color.hMut)
        }
    }

    private func words(_ d: Explore) -> (String, String) {
        if let s = x.session {
            return (s.prompt.isEmpty ? s.project : "“\(String(said(s.prompt).prefix(90)))”", "\(s.project), \(clock(s.start)) to \(clock(s.end)). Bars show when each step ran and for how long.")
        }
        if let who = x.who, let f = d.flows.first(where: { $0.name == who }) {
            if f.moved == 0 { return ("\(who) used \(f.places.count == 1 ? "1 address" : "\(f.places.count) addresses")", "Listed on the right. The size was not recorded.") }
            return ("\(who) received \(Fmt.bytes(f.in)) and sent \(Fmt.bytes(f.out))", f.places.count == 1 ? "One destination" : "\(f.places.count) destinations, listed on the right")
        }
        if x.waiting { return ("Reading records…", x.search.isEmpty ? "" : "Looking for “\(x.search)”") }
        if !x.search.isEmpty { return ("\(d.total) results for “\(x.search)”", "Prompts, full commands, addresses, failures and service logs") }
        if x.kind == .fail, let reason = x.reason { return ("\(reason): \(d.total)", "Newest first") }
        if x.kind == .fail, let top = d.reasons.first { return ("Most common failure: \(top.name.prefix(1).lowercased() + top.name.dropFirst()), \(top.n) of \(d.total)", "Pick a cause to see only those") }
        if x.kind != .all { return ("\(d.total) \(x.kind == .fail ? "failures" : x.kind == .traffic ? "connections and web requests" : x.kind.label.lowercased())", "Newest first") }
        let moved = d.flows.reduce(0) { $0 + $1.moved }
        guard let top = d.flows.first, moved > 0 else { return ("No traffic recorded yet", "Destinations appear within a minute") }
        let verb = top.in >= top.out ? "received \(Fmt.bytes(top.in))" : "sent \(Fmt.bytes(top.out))"
        let share = top.moved * 2 > moved ? ", most of the traffic" : ", more than any other program"
        return ("\(top.name) \(verb)\(share)", "Click a program to see every address it used")
    }

    private func list(_ d: Explore) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            if x.session != nil {
                TraceList(store: store, x: x)
            } else if !x.filtered {
                Text("Agent sessions").font(.system(size: 14, weight: .semibold)).foregroundStyle(Color.hInk)
                if d.sessions.isEmpty { Text("No sessions in this time.").font(.system(size: 13)).foregroundStyle(Color.hMut) }
                ForEach(d.sessions) { s in sessionRow(s) }
            } else {
                HStack {
                    Text("Events").font(.system(size: 14, weight: .semibold)).foregroundStyle(Color.hInk)
                    Spacer()
                    if d.total > d.events.count { Text("Latest \(d.events.count) of \(d.total)").font(.system(size: 12)).foregroundStyle(Color.hMut) }
                }
                if x.kind == .fail { reasons(d) }
                if d.events.isEmpty { Text("Nothing matches. Remove a filter above.").font(.system(size: 13)).foregroundStyle(Color.hMut) }
                LazyVStack(spacing: 1) { ForEach(Array(d.events.enumerated()), id: \.offset) { _, e in EventRow(store: store, x: x, e: e) } }
            }
        }
        .padding(16).frame(maxWidth: .infinity, alignment: .leading).housePanel()
    }

    private func reasons(_ d: Explore) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(d.reasons.prefix(8)) { r in
                    Button { x.reason = x.reason == r.name ? nil : r.name } label: {
                        Text("\(r.name): \(r.n)").font(.system(size: 12.5)).foregroundStyle(x.reason == r.name ? Color.hInk : Color.hSoft)
                            .padding(.horizontal, 10).frame(height: 28)
                            .background(Color.hRose.opacity(x.reason == r.name ? 0.3 : 0.1), in: Capsule())
                    }
                    .buttonStyle(.fullArea)
                }
            }
        }
    }

    private func sessionRow(_ s: Explore.Session) -> some View {
        Button { Task { await x.open(s, store) } } label: {
            HStack(spacing: 12) {
                Text(clock(s.end)).font(.system(size: 12)).monospacedDigit().foregroundStyle(Color.hMut).frame(width: 88, alignment: .leading)
                VStack(alignment: .leading, spacing: 2) {
                    Text(s.prompt.isEmpty ? s.project : said(s.prompt)).font(.system(size: 13, weight: .medium)).foregroundStyle(Color.hInk).lineLimit(1)
                    Text("\(s.project), \(s.source == "antigravity" ? "Antigravity" : "Claude Code"), \(Fmt.dur(s.start, s.end))").font(.system(size: 12)).foregroundStyle(Color.hMut).lineLimit(1)
                }
                Spacer(minLength: 8)
                VStack(alignment: .trailing, spacing: 2) {
                    Text("\(s.tools) tool calls").font(.system(size: 12)).foregroundStyle(Color.hSoft)
                    if s.fails > 0 { Text("\(s.fails) failed").font(.system(size: 12)).foregroundStyle(Color.hRose) }
                }
                .monospacedDigit()
            }
            .padding(.horizontal, 8).padding(.vertical, 7).hoverRow()
        }
        .buttonStyle(.fullArea)
    }
}

private struct EventRow: View {
    let store: Store
    @ObservedObject var x: Explorer
    let e: Explore.Event

    var body: some View {
        Button { Task { await x.pick(e, store) } } label: {
            HStack(spacing: 10) {
                Text(clock(e.t)).monospacedDigit().foregroundStyle(Color.hMut).frame(width: 88, alignment: .leading)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title(e)).font(.system(size: 13)).foregroundStyle(Color.hInk).lineLimit(1)
                    HStack(spacing: 10) {
                        Text(name(e)).foregroundStyle(color(e)).lineLimit(1)
                        Text(side(e)).foregroundStyle(e.failed ? Color.hRose : Color.hMut).monospacedDigit().lineLimit(1)
                    }
                }
                Spacer(minLength: 0)
            }
            .font(.system(size: 12.5)).padding(.horizontal, 8).frame(height: 44).hoverRow(x.picked == e.id && !e.id.isEmpty)
        }
        .buttonStyle(.fullArea)
    }
}

private struct TraceList: View {
    let store: Store
    @ObservedObject var x: Explorer

    var body: some View {
        if let events = x.trace?.events {
            let start = events.first?.t ?? 0
            let end = max(events.map { $0.t + ($0.secs ?? 0) }.max() ?? 1, start + 1)
            let span = Double(end - start)
            Text("\(events.count) steps").font(.system(size: 14, weight: .semibold)).foregroundStyle(Color.hInk)
            if events.isEmpty { Text("No steps recorded for this session.").font(.system(size: 13)).foregroundStyle(Color.hMut) }
            LazyVStack(spacing: 1) {
                ForEach(Array(events.enumerated()), id: \.offset) { _, e in row(e, start: start, span: span) }
            }
        } else {
            Text("Reading the session…").font(.system(size: 13)).foregroundStyle(Color.hMut).frame(maxWidth: .infinity, minHeight: 200)
        }
    }

    private func row(_ e: Explore.Event, start: Int, span: Double) -> some View {
        let indent: CGFloat = e.kind == "prompt" ? 0 : e.kind == "model" ? 14 : 28
        return Button { Task { await x.pick(e, store) } } label: {
            HStack(spacing: 10) {
                Text(e.kind == "tool" || e.kind == "connection" ? "\(name(e))  \(title(e))" : title(e)).lineLimit(1)
                    .font(.system(size: 12.5, weight: e.kind == "prompt" ? .semibold : .regular))
                    .foregroundStyle(e.failed ? Color.hRose : e.kind == "prompt" ? Color.hInk : Color.hSoft)
                    .padding(.leading, indent).frame(maxWidth: .infinity, alignment: .leading)
                GeometryReader { g in
                    let at = CGFloat(Double(e.t - start) / span) * (g.size.width - 3)
                    let wide = max(3, CGFloat(Double(e.secs ?? 0) / span) * g.size.width)
                    RoundedRectangle(cornerRadius: 2).fill(color(e)).frame(width: min(wide, g.size.width - at), height: 9).offset(x: at, y: 3)
                }
                .frame(width: 190, height: 15).background(Color.black.opacity(0.3), in: RoundedRectangle(cornerRadius: 4))
            }
            .padding(.horizontal, 8).frame(height: e.kind == "prompt" ? 32 : 26).hoverRow(x.picked == e.id)
        }
        .buttonStyle(.fullArea)
        .help("\(clock(e.t))\(e.secs == nil ? "" : ", " + spent(e.secs))")
    }
}

private struct FlowPanel: View {
    @ObservedObject var x: Explorer
    let flows: [Explore.Flow]
    let since: Int?
    let from: Int
    @Binding var all: Bool
    private static let short = 8

    var body: some View {
        let top = Double(max(flows.map(\.moved).max() ?? 1, 1))
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Who moved data, and where").font(.system(size: 14, weight: .semibold)).foregroundStyle(Color.hInk)
                Spacer()
                if let since, since > from { Text("Bytes per address since \(clock(since))").font(.system(size: 12)).foregroundStyle(Color.hMut) }
            }
            ForEach(all ? sized : Array(flows.prefix(Self.short))) { row($0, top: top) }
            if all, !unsized.isEmpty {
                Text("Size not recorded").font(.system(size: 13, weight: .semibold)).foregroundStyle(Color.hInk).padding(.top, 8)
                VStack(spacing: 0) { ForEach(unsized) { plain($0) } }
            }
            if flows.count > Self.short {
                Button(all ? "Show fewer" : "Show \(flows.count - Self.short) more programs") { all.toggle() }
                    .buttonStyle(.fullArea).font(.system(size: 12.5, weight: .medium)).foregroundStyle(Color.hSky)
            }
        }
        .padding(16).frame(maxWidth: .infinity, alignment: .leading).housePanel()
    }

    private var sized: [Explore.Flow] { flows.filter { $0.moved > 0 } }
    private var unsized: [Explore.Flow] { flows.filter { $0.moved == 0 } }

    private func pick(_ f: Explore.Flow) {
        x.who = x.who == f.name ? nil : f.name
        x.detail = nil
        x.picked = nil
    }

    private func plain(_ f: Explore.Flow) -> some View {
        Button { pick(f) } label: {
            HStack(spacing: 12) {
                Text(f.name).foregroundStyle(Color.hInk).lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
                Text(f.main).foregroundStyle(Color.hSoft).lineLimit(1).truncationMode(.middle).frame(maxWidth: .infinity, alignment: .leading)
            }
            .font(.system(size: 12.5)).padding(.horizontal, 8).frame(height: 26).hoverRow(x.who == f.name)
        }
        .buttonStyle(.fullArea).help(f.name)
    }

    private func row(_ f: Explore.Flow, top: Double) -> some View {
        let on = x.who == f.name
        return Button { pick(f) } label: {
            HStack(spacing: 10) {
                Text(f.name).font(.system(size: 13, weight: .medium)).foregroundStyle(Color.hInk).lineLimit(2).multilineTextAlignment(.trailing).frame(width: 140, alignment: .trailing)
                VStack(spacing: 3) {
                    GeometryReader { g in
                        let inside = f.moved == 0 ? 0 : CGFloat(Double(f.in) / Double(f.moved))
                        let tall = f.moved == 0 ? 1 : max(3, 46 * CGFloat(Double(f.moved) / top))
                        VStack(spacing: 0) {
                            Rectangle().fill(Color.hSky).frame(height: tall * inside)
                            Rectangle().fill(Color(hex: 0xe2e8f0)).frame(height: tall * (1 - inside))
                        }
                        .frame(width: g.size.width)
                        .opacity(f.moved == 0 ? 0.2 : on ? 1 : 0.65)
                    }
                    .frame(height: f.moved == 0 ? 1 : max(3, 46 * CGFloat(Double(f.moved) / top)))
                    Text(f.moved == 0 ? "Size not recorded" : "\(Fmt.bytes(f.in)) in, \(Fmt.bytes(f.out)) out").font(.system(size: 11.5)).monospacedDigit().foregroundStyle(Color.hMut)
                }
                Text(f.main).font(.system(size: 13)).foregroundStyle(Color.hSoft).lineLimit(2).fixedSize(horizontal: false, vertical: true).frame(width: 170, alignment: .leading)
            }
            .padding(.vertical, 4).opacity(x.who == nil || on ? 1 : 0.65).hoverRow(on)
        }
        .buttonStyle(.fullArea)
    }
}

private struct Timeline: View {
    @ObservedObject var x: Explorer
    let d: Explore
    @State private var drag: ClosedRange<CGFloat>?

    private var series: (title: String, values: [Int], color: Color) {
        switch x.kind {
        case .fail: ("Failed tool calls", d.bins.fails, .hRose)
        case .tool: ("Tool calls", d.bins.tools, .hViolet)
        case .model: ("Model calls", d.bins.models, .hViolet)
        default: ("Data moved", d.bins.bytes, .hSky)
        }
    }

    var body: some View {
        let s = series
        let top = max(s.values.max() ?? 1, 1)
        let peak = s.values.firstIndex(of: top) ?? 0
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(s.title).font(.system(size: 14, weight: .semibold)).foregroundStyle(Color.hInk)
                Spacer()
                Text("Drag to zoom in on a time").font(.system(size: 12)).foregroundStyle(Color.hMut)
            }
            GeometryReader { g in
                let w = g.size.width / CGFloat(max(s.values.count, 1))
                ZStack(alignment: .bottomLeading) {
                    HStack(alignment: .bottom, spacing: 0) {
                        ForEach(Array(s.values.enumerated()), id: \.offset) { _, v in
                            RoundedRectangle(cornerRadius: 1.5).fill(s.color)
                                .frame(height: v == 0 ? 0 : max(2, (g.size.height - 18) * CGFloat(Double(v) / Double(top))))
                                .padding(.horizontal, 0.8).frame(width: w, alignment: .bottom)
                        }
                    }
                    Text(s.title == "Data moved" ? Fmt.bytes(top) : "\(top)").font(.system(size: 11.5, weight: .medium)).monospacedDigit().foregroundStyle(Color.hInk)
                        .fixedSize()
                        .position(x: min(max(CGFloat(peak) * w, 30), g.size.width - 30), y: 7)
                    if let drag {
                        Rectangle().fill(Color.hSky.opacity(0.22)).frame(width: drag.upperBound - drag.lowerBound, height: g.size.height).offset(x: drag.lowerBound)
                    }
                }
                .frame(width: g.size.width, height: g.size.height, alignment: .bottomLeading)
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { v in
                            let a = min(max(v.startLocation.x, 0), g.size.width), b = min(max(v.location.x, 0), g.size.width)
                            drag = min(a, b) ... max(a, b)
                        }
                        .onEnded { _ in
                            guard var r = drag else { return }
                            drag = nil
                            if r.upperBound - r.lowerBound < 4 {
                                let bin = (r.lowerBound / w).rounded(.down)
                                r = bin * w ... (bin + 1) * w
                            }
                            let span = Double(d.to - d.from)
                            let from = d.from + Int(Double(r.lowerBound / g.size.width) * span)
                            let to = d.from + Int(Double(r.upperBound / g.size.width) * span)
                            if to - from >= 60 { x.session = nil; x.zoom = from ... to }
                        }
                )
            }
            .frame(height: 96)
            HStack {
                ForEach(0 ..< 5) { i in
                    if i > 0 { Spacer() }
                    Text(mark(d.from + (d.to - d.from) * i / 4)).font(.system(size: 11.5)).monospacedDigit().foregroundStyle(Color.hMut)
                }
            }
            if x.hours > 168, s.title == "Data moved" {
                Text("Daily totals from before this version can be too high.").font(.system(size: 12)).foregroundStyle(Color.hMut)
            }
        }
        .padding(16).housePanel()
    }

    private func mark(_ t: Int) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(t))
        return d.to - d.from > 2 * 86400 ? date.formatted(.dateTime.day().month(.abbreviated)) : date.formatted(.dateTime.hour().minute())
    }
}

private struct DetailPanel: View {
    let store: Store
    @ObservedObject var x: Explorer

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                if let e = x.detail?.event {
                    event(e, x.detail?.chain ?? [], x.detail?.connections ?? [])
                } else if let f = flow {
                    places(f)
                } else {
                    Text("Pick something to inspect").font(.system(size: 17, weight: .semibold)).foregroundStyle(Color.hInk)
                    Text("A program shows every address it used. A session opens as a timeline. An event shows its full command and what started it.")
                        .font(.system(size: 13)).foregroundStyle(Color.hSoft)
                }
            }
            .padding(16).frame(maxWidth: .infinity, alignment: .leading)
        }
        .id(x.picked ?? x.who ?? "")
        .scrollBounceBehavior(.basedOnSize)
        .housePanel()
    }

    private var flow: Explore.Flow? {
        guard x.session == nil, let flows = x.data?.flows else { return nil }
        if let who = x.who { return flows.first { $0.name == who } }
        return x.filtered ? nil : flows.first
    }

    private func places(_ f: Explore.Flow) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(f.name).font(.system(size: 17, weight: .semibold)).foregroundStyle(Color.hInk)
            Text(f.places.count == 1 ? "1 address" : "\(f.places.count) addresses").font(.system(size: 13)).foregroundStyle(Color.hMut)
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(f.places) { p in place(p) }
            }
            .textSelection(.enabled)
        }
    }

    private func place(_ p: Explore.Place) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(p.host + (p.port.isEmpty ? "" : ":\(p.port)")).font(.system(size: 12.5, weight: .medium)).foregroundStyle(Color.hInk).fixedSize(horizontal: false, vertical: true)
            Text([p.local ? "This Mac or home network" : p.network, p.moved > 0 ? "\(Fmt.bytes(p.in)) in, \(Fmt.bytes(p.out)) out" : "size not recorded"].filter { !$0.isEmpty }.joined(separator: ", "))
                .font(.system(size: 12)).monospacedDigit().foregroundStyle(Color.hSoft)
            Text("\(clock(p.first)) to \(clock(p.last))\(p.unnamed && !p.local ? ", no name found" : "")").font(.system(size: 12)).monospacedDigit().foregroundStyle(Color.hMut)
        }
        .padding(.vertical, 7).frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .top) { Rectangle().fill(Color.hLine).frame(height: 1) }
    }

    @ViewBuilder private func event(_ e: Explore.Event, _ chain: [Explore.Event], _ connections: [Explore.Event]) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(e.kind == "connection" ? "\(Fmt.bytes((e.in ?? 0) + (e.out ?? 0))) with \(e.title)" : name(e))
                .font(.system(size: 17, weight: .semibold)).foregroundStyle(Color.hInk).fixedSize(horizontal: false, vertical: true)
            Spacer()
            CloseButton { x.detail = nil; x.picked = nil }
        }
        Text(clock(e.t) + (e.secs == nil ? "" : ", \(spent(e.secs))")).font(.system(size: 13)).monospacedDigit().foregroundStyle(Color.hMut)
        if let fail = e.fail, !fail.isEmpty { Pill(text: fail, tint: .hRose, icon: "exclamationmark.triangle.fill") }
        if !chain.isEmpty, e.kind == "connection" || e.kind == "tool" {
            Text("Why it happened").font(.system(size: 13, weight: .semibold)).foregroundStyle(Color.hInk)
            ForEach(chain.filter { $0.id != e.id }) { step($0) }
            if e.kind == "connection", e.sure == false { note("Matched by the command’s text and time.") }
        } else if e.kind == "connection", (e.cause ?? "").isEmpty {
            note((e.session ?? "").isEmpty ? "Not started by an agent command." : "Opened by the agent itself.")
        }
        if let urls = e.urls, !urls.isEmpty {
            Text("Full addresses").font(.system(size: 13, weight: .semibold)).foregroundStyle(Color.hInk)
            ForEach(urls, id: \.self) { Text($0).font(.system(size: 12.5)).foregroundStyle(Color.hSky).textSelection(.enabled).fixedSize(horizontal: false, vertical: true) }
        }
        if let text = e.text ?? (e.kind == "log" ? e.title : nil), !text.isEmpty { code(text, 220) }
        if !connections.isEmpty {
            Text("Connections it opened").font(.system(size: 13, weight: .semibold)).foregroundStyle(Color.hInk)
            ForEach(connections) { step($0) }
        }
        if let result = e.result, !result.isEmpty {
            let chars = e.result_chars ?? result.count
            Text(chars > result.count ? "Result, first \(result.count) of \(chars) characters" : "Result").font(.system(size: 13, weight: .semibold)).foregroundStyle(Color.hInk)
            code(result, 260)
        }
        facts(e)
        if let id = e.session, x.session == nil, let s = x.data?.sessions.first(where: { $0.id == id }) {
            Button("Open this session") { Task { await x.open(s, store) } }.controlSize(.regular)
        }
    }

    private func step(_ e: Explore.Event) -> some View {
        Button { Task { await x.pick(e, store) } } label: {
            HStack(alignment: .top, spacing: 10) {
                Circle().fill(color(e)).frame(width: 8, height: 8).padding(.top, 5)
                VStack(alignment: .leading, spacing: 2) {
                    Text(e.kind == "prompt" ? "You wrote “\(String(said(e.title).prefix(120)))”" : e.kind == "connection" ? "\(title(e)), \(side(e))" : e.title)
                        .font(.system(size: 13)).foregroundStyle(Color.hInk).lineLimit(3).multilineTextAlignment(.leading)
                    Text("\(name(e)), \(clock(e.t))").font(.system(size: 12)).foregroundStyle(Color.hMut)
                }
                Spacer(minLength: 0)
            }
            .padding(6).hoverRow()
        }
        .buttonStyle(.fullArea)
    }

    private func facts(_ e: Explore.Event) -> some View {
        let rows: [(String, String)] = [
            ("Program", e.kind == "connection" ? e.who : ""), ("Project", e.kind == "connection" || e.kind == "log" ? "" : e.who),
            ("Service", e.kind == "log" ? e.who : ""),
            ("Address", [e.ip, e.port].compactMap(\.self).filter { !$0.isEmpty }.joined(separator: " port ")), ("Network", e.network ?? ""),
            ("Received", e.in.map(Fmt.bytes) ?? ""), ("Sent", e.out.map(Fmt.bytes) ?? ""),
            ("Model", e.kind == "model" ? e.title : ""), ("Tokens in", e.read.map(Fmt.tokens) ?? ""), ("Tokens out", e.wrote.map(Fmt.tokens) ?? ""),
        ].filter { !$0.1.isEmpty }
        return Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 14, verticalSpacing: 5) {
            ForEach(rows, id: \.0) { r in
                GridRow {
                    Text(r.0).foregroundStyle(Color.hMut)
                    Text(r.1).foregroundStyle(Color.hInk).textSelection(.enabled)
                }
            }
        }
        .font(.system(size: 12.5))
    }

    private func note(_ text: String) -> some View { Text(text).font(.system(size: 12.5)).foregroundStyle(Color.hMut) }

    private func code(_ text: String, _ height: CGFloat) -> some View {
        ScrollView {
            Text(text).font(.system(size: 11.5, design: .monospaced)).foregroundStyle(Color.hSoft).textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading).padding(10)
        }
        .frame(maxHeight: height).fixedSize(horizontal: false, vertical: true)
        .background(Color.black.opacity(0.35), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
    }
}
