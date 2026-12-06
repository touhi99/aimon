import AppKit
import SwiftUI

let backtrailURL = "http://127.0.0.1:8799"

struct CorrWeek: Codable, Sendable { var week: String; var turns: Int; var corrections: Int; var kinds: [String: Int] }
struct CorrKind: Codable, Sendable { var kind: String; var n: Int }
struct CorrThread: Codable, Sendable { var thread: String; var turns: Int; var corrections: Int }
struct CorrData: Codable, Sendable { var weeks: [CorrWeek]; var kinds: [CorrKind]; var threads: [CorrThread] }
private struct CorrMsg: Codable { var chunk_id: Int; var source_id: Int; var thread: String; var kind: String; var ts: String; var text: String }
private struct CorrMsgs: Codable { var n: Int; var items: [CorrMsg] }

private let kindStyle: [(key: String, label: String, color: Color, hint: String)] = [
    ("misread", "Misread you", Color(hex: 0xc084fc), "Misunderstood the request or lost context it had"),
    ("unchecked", "Didn’t check", Color(hex: 0xfbbf24), "Said it was done or working without checking"),
    ("off_target", "Off target", Color(hex: 0xfb7185), "Not what was wanted, or not good enough"),
    ("overreach", "Did too much", Color(hex: 0xfb923c), "Did or planned something not asked for"),
    ("too_much", "Too long", Color(hex: 0x2dd4bf), "Too much text, too many steps or too costly"),
    ("unresearched", "Didn’t research", Color(hex: 0x38bdf8), "Answered from memory instead of checking"),
]

private func pct(_ n: Int, _ d: Int) -> Int { d > 0 ? n * 100 / d : 0 }

private func short(_ day: String) -> String {
    let f = DateFormatter(); f.dateFormat = "yyyy-MM-dd"
    guard let d = f.date(from: String(day.prefix(10))) else { return day }
    let o = DateFormatter(); o.dateFormat = "d MMM"
    return o.string(from: d)
}

private func heat(_ rate: Int) -> Color {
    let t = 0.08 + min(1, max(0, Double(rate - 20) / 45)) * 0.52
    return Color(red: (25 + 226 * t) / 255, green: (25 + 88 * t) / 255, blue: (28 + 105 * t) / 255)
}

private func get<T: Decodable>(_ path: String) async -> T? {
    guard let url = URL(string: backtrailURL + path), let (data, _) = try? await URLSession.shared.data(from: url) else { return nil }
    return try? JSONDecoder().decode(T.self, from: data)
}

private func q(_ s: String?) -> String { (s ?? "").addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? "" }

struct CorrectionsPage: View {
    @ObservedObject var store: Store
    @State private var kind: String?
    @State private var thread: String?
    @State private var week: String?
    @State private var msgs: CorrMsgs?

    private var active: Bool { kind != nil || thread != nil || week != nil }
    private var query: String { "/api/corrections/messages?kind=\(q(kind))&thread=\(q(thread))&week=\(q(week))" }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("How often you pushed back on Claude in coding sessions, and why. Read from Backtrail.")
                .font(.system(size: 13)).foregroundStyle(Color.hMut)
            if let d = store.corrections, !d.weeks.isEmpty {
                HStack(alignment: .top, spacing: 16) {
                    hero(d.weeks).frame(width: 280)
                    kinds(d).frame(maxWidth: .infinity)
                }
                .fixedSize(horizontal: false, vertical: true)
                if active { messages }
                threadMap(d.threads)
            } else if store.correctionsTried {
                Text(store.corrections == nil ? "Backtrail is not running. Start it with `bt serve`; this page reads its store." : "Nothing tagged yet. Backtrail’s sweep tags new sessions.")
                    .font(.system(size: 14)).foregroundStyle(Color.hSoft)
                    .padding(24).frame(maxWidth: .infinity, alignment: .leading).housePanel()
            }
        }
        .task(id: active ? query : "") {
            msgs = active ? await get(query) : nil
        }
    }

    private func pick(kind k: String? = nil, thread t: String? = nil, week w: String? = nil) {
        withAnimation(.easeOut(duration: 0.15)) {
            if (k == nil || kind == k) && (t == nil || thread == t) && (w == nil || week == w) {
                if k != nil { kind = nil }
                if t != nil { thread = nil }
                if w != nil { week = nil }
            } else {
                if let k { kind = k }
                if let t { thread = t }
                if let w { week = w }
            }
        }
    }

    private func hero(_ weeks: [CorrWeek]) -> some View {
        let rates = weeks.map { pct($0.corrections, $0.turns) }
        let rate = rates.last ?? 0
        let delta = rates.count > 1 ? rate - rates[rates.count - 2] : 0
        return VStack(spacing: 12) {
            Text("This week").font(.system(size: 13)).foregroundStyle(Color.hMut)
            HouseRing(value: Double(rate) / 100, colors: [Color.hAmber, Color.hOrange], size: 156, stroke: 13) {
                VStack(spacing: 2) {
                    Text("\(rate)%").font(.system(size: 36, weight: .semibold)).monospacedDigit().foregroundStyle(Color.hInk)
                    Text("pushed back").font(.system(size: 12)).foregroundStyle(Color.hMut)
                }
            }
            if rates.count > 1 {
                Text("\(delta <= 0 ? "▼" : "▲") \(abs(delta)) pts on last week").font(.system(size: 12.5, weight: .semibold))
                    .foregroundStyle(delta <= 0 ? emerald : Color.hRose)
            }
            spark(rates).frame(height: 44)
        }
        .padding(20).frame(maxWidth: .infinity, maxHeight: .infinity).housePanel()
        .help("Share of your messages that pushed back on the agent this week")
    }

    private func spark(_ v: [Int]) -> some View {
        GeometryReader { g in
            let top = Double(max(v.max() ?? 1, 1))
            let pt = { (i: Int) in CGPoint(x: v.count < 2 ? 0 : g.size.width * CGFloat(i) / CGFloat(v.count - 1),
                                          y: 6 + (g.size.height - 12) * (1 - CGFloat(Double(v[i]) / top))) }
            ZStack {
                Path { p in
                    for i in v.indices { i == 0 ? p.move(to: pt(i)) : p.addLine(to: pt(i)) }
                    p.addLine(to: CGPoint(x: g.size.width, y: g.size.height)); p.addLine(to: CGPoint(x: 0, y: g.size.height))
                }
                .fill(LinearGradient(colors: [Color.hAmber.opacity(0.35), Color.hAmber.opacity(0)], startPoint: .top, endPoint: .bottom))
                Path { p in for i in v.indices { i == 0 ? p.move(to: pt(i)) : p.addLine(to: pt(i)) } }
                    .stroke(Color.hAmber, style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))
                if !v.isEmpty { Circle().fill(Color.hAmber).frame(width: 7, height: 7).position(pt(v.count - 1)) }
            }
        }
    }

    private func kinds(_ d: CorrData) -> some View {
        let weeks = d.weeks.filter { w in kindStyle.contains { (w.kinds[$0.key] ?? 0) > 0 } }
        let total = max(d.kinds.reduce(0) { $0 + $1.n }, 1)
        return VStack(alignment: .leading, spacing: 12) {
            Text("What goes wrong, week by week").font(.system(size: 13)).foregroundStyle(Color.hMut)
            HStack(alignment: .bottom, spacing: 10) {
                ForEach(weeks, id: \.week) { w in
                    let n = max(kindStyle.reduce(0) { $0 + (w.kinds[$1.key] ?? 0) }, 1)
                    VStack(spacing: 4) {
                        GeometryReader { g in
                            VStack(spacing: 2) {
                                ForEach(kindStyle.reversed(), id: \.key) { k in
                                    let v = w.kinds[k.key] ?? 0
                                    if v > 0 {
                                        let lit = (kind == nil || kind == k.key) && (week == nil || week == w.week)
                                        Rectangle().fill(k.color).opacity(lit ? 1 : 0.18)
                                            .frame(height: max(0, (g.size.height - 10) * CGFloat(v) / CGFloat(n)))
                                            .contentShape(Rectangle())
                                            .onTapGesture { pick(kind: k.key, week: w.week) }
                                            .help("\(k.label), week of \(short(w.week)): \(pct(v, n))%")
                                    }
                                }
                            }
                            .frame(maxHeight: .infinity, alignment: .bottom)
                            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                        }
                        Button { pick(week: w.week) } label: {
                            Text(short(w.week)).font(.system(size: 11, weight: week == w.week ? .semibold : .regular))
                                .foregroundStyle(week == w.week ? Color.hInk : Color.hMut)
                                .frame(maxWidth: .infinity).contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                    .frame(maxWidth: .infinity)
                }
            }
            .frame(height: 180)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 160), spacing: 8, alignment: .leading)], alignment: .leading, spacing: 8) {
                ForEach(d.kinds.filter { $0.n > 0 }.sorted { $0.n > $1.n }, id: \.kind) { k in
                    let style = kindStyle.first { $0.key == k.kind }
                    Button { pick(kind: k.kind) } label: {
                        HStack(spacing: 8) {
                            RoundedRectangle(cornerRadius: 3).fill(style?.color ?? .hMut).frame(width: 10, height: 10)
                            Text(style?.label ?? k.kind).foregroundStyle(kind == k.kind ? Color.hInk : Color.hSoft).lineLimit(1)
                            Spacer(minLength: 4)
                            Text("\(pct(k.n, total))%").fontWeight(.semibold).monospacedDigit().foregroundStyle(Color.hInk)
                        }
                        .font(.system(size: 12.5)).padding(.horizontal, 12).frame(height: 30)
                        .background(Color.white.opacity(kind == k.kind ? 0.1 : 0.04), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(Color.hLine, lineWidth: 1))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain).help(style?.hint ?? "")
                }
            }
            Text("Click a bar, a week, a kind or a project box to read those messages").font(.system(size: 12)).foregroundStyle(Color.hMut)
        }
        .padding(20).housePanel()
    }

    private func chip(_ label: String, color: Color?, clear: @escaping () -> Void) -> some View {
        HStack(spacing: 8) {
            if let color { RoundedRectangle(cornerRadius: 3).fill(color).frame(width: 10, height: 10) }
            Text(label).font(.system(size: 13, weight: .medium)).foregroundStyle(Color.hInk).lineLimit(1)
            Button { withAnimation(.easeOut(duration: 0.15)) { clear() } } label: {
                Image(systemName: "xmark").font(.system(size: 9, weight: .bold)).foregroundStyle(Color.hMut)
                    .frame(width: 20, height: 20).contentShape(Circle())
            }
            .buttonStyle(.plain)
        }
        .padding(.leading, 12).padding(.trailing, 6).frame(height: 30)
        .background(Color.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
    }

    private var messages: some View {
        let n = msgs?.n
        let items = msgs?.items ?? []
        return VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                if let k = kind { chip(kindStyle.first { $0.key == k }?.label ?? k, color: kindStyle.first { $0.key == k }?.color) { kind = nil } }
                if let t = thread { chip(t, color: nil) { thread = nil } }
                if let w = week { chip("week of " + short(w), color: nil) { week = nil } }
                Text(n.map { "\($0) message\($0 == 1 ? "" : "s")" } ?? "…").font(.system(size: 12.5)).monospacedDigit().foregroundStyle(Color.hMut)
                Spacer()
            }
            if n == 0 {
                Text("No pushback matches all of these. Remove a filter to widen it.").font(.system(size: 13)).foregroundStyle(Color.hMut)
            }
            ForEach(items, id: \.chunk_id) { m in
                Button {
                    if let url = URL(string: "\(backtrailURL)/source/\(m.source_id)?c=\(m.chunk_id)") { NSWorkspace.shared.open(url) }
                } label: {
                    HStack(alignment: .top, spacing: 10) {
                        RoundedRectangle(cornerRadius: 1.5).fill(kindStyle.first { $0.key == m.kind }?.color ?? .hMut).frame(width: 3)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(m.text).font(.system(size: 13.5)).foregroundStyle(Color.hInk).lineLimit(4).fixedSize(horizontal: false, vertical: true)
                            Text("\(m.thread)  \(short(m.ts))").font(.system(size: 11.5)).foregroundStyle(Color.hMut)
                        }
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 8).padding(.vertical, 6).contentShape(Rectangle())
                }
                .buttonStyle(.plain).help("Open the session in Backtrail")
            }
            if let n, n > items.count {
                Text("Latest \(items.count) of \(n)").font(.system(size: 12)).foregroundStyle(Color.hMut)
            }
        }
        .padding(20).frame(maxWidth: .infinity, alignment: .leading).housePanel()
    }

    private func threadMap(_ threads: [CorrThread]) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                Text("Where").font(.system(size: 13.5, weight: .semibold)).foregroundStyle(Color.hInk)
                Text("Box size is how many messages; the redder, the more often you pushed back").font(.system(size: 12)).foregroundStyle(Color.hMut)
            }
            GeometryReader { g in
                let rows = treemapRows(threads)
                let total = CGFloat(max(threads.reduce(0) { $0 + $1.turns }, 1))
                VStack(spacing: 6) {
                    ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                        let rowSum = CGFloat(max(row.reduce(0) { $0 + $1.turns }, 1))
                        HStack(spacing: 6) {
                            ForEach(row, id: \.thread) { t in
                                box(t, width: max(0, (g.size.width - 6 * CGFloat(row.count - 1)) * CGFloat(t.turns) / rowSum),
                                    height: max(0, (g.size.height - 6 * CGFloat(rows.count - 1)) * rowSum / total))
                            }
                        }
                    }
                }
            }
            .frame(height: 260)
        }
        .padding(20).housePanel()
    }

    private func treemapRows(_ items: [CorrThread], rows: Int = 3) -> [[CorrThread]] {
        let total = items.reduce(0) { $0 + $1.turns }
        var out: [[CorrThread]] = [], cur: [CorrThread] = [], sum = 0
        for t in items {
            cur.append(t); sum += t.turns
            if Double(sum) >= Double(total) / Double(rows) * Double(out.count + 1) && out.count < rows - 1 { out.append(cur); cur = [] }
        }
        if !cur.isEmpty { out.append(cur) }
        return out
    }

    private func box(_ t: CorrThread, width: CGFloat, height: CGFloat) -> some View {
        let r = pct(t.corrections, t.turns)
        let on = thread == t.thread
        return Button { pick(thread: t.thread) } label: {
            VStack(alignment: .leading, spacing: 1) {
                Spacer(minLength: 0)
                Text(t.thread).font(.system(size: 12.5, weight: .semibold)).foregroundStyle(Color.hInk).lineLimit(1)
                Text("\(r)%").font(.system(size: 11.5)).monospacedDigit().foregroundStyle(Color.hSoft)
            }
            .padding(10)
            .frame(width: width, height: height, alignment: .bottomLeading)
            .background(heat(r), in: RoundedRectangle(cornerRadius: 11, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 11, style: .continuous).strokeBorder(Color.white.opacity(on ? 0.8 : 0), lineWidth: 2))
            .opacity(thread == nil || on ? 1 : 0.45)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("\(r)% of \(t.turns) messages")
    }
}
