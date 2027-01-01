import Foundation

struct Explore: Codable {
    struct Place: Codable, Identifiable {
        var host: String; var ip: String; var port: String; var network: String; var local: Bool
        var `in`: Int; var out: Int; var first: Int; var last: Int
        var id: String { host + ":" + port }
        var moved: Int { `in` + out }
        var unnamed: Bool { host == ip || host.allSatisfy { $0.isHexDigit || $0 == ":" || $0 == "." } }
    }
    struct Flow: Codable, Identifiable {
        var name: String; var `in`: Int; var out: Int; var places: [Place]
        var id: String { name }
        var moved: Int { `in` + out }
        var main: String {
            guard let first = places.first else { return "No destination kept" }
            let name = first.local ? "This Mac" + (first.port.isEmpty ? "" : ", port \(first.port)") : first.host
            return places.count == 1 ? name : "\(name) and \(places.count - 1) more"
        }
    }
    struct Bins: Codable { var width: Int; var bytes: [Int]; var tools: [Int]; var fails: [Int]; var models: [Int] }
    struct Reason: Codable, Identifiable { var name: String; var n: Int; var id: String { name } }
    struct Session: Codable, Identifiable {
        var id: String; var project: String; var start: Int; var end: Int; var calls: Int; var tokens: Int
        var source: String; var tools: Int; var fails: Int; var prompt: String; var bytes: Int
    }
    struct Event: Codable, Identifiable {
        var kind: String; var id: String; var t: Int; var who: String; var title: String
        var session: String?; var text: String?; var tool: String?; var urls: [String]?; var fail: String?; var secs: Int?
        var read: Int?; var wrote: Int?
        var ip: String?; var port: String?; var network: String?; var `in`: Int?; var out: Int?
        var cause: String?; var sure: Bool?
        var result: String?; var result_chars: Int?
        var failed: Bool { !(fail ?? "").isEmpty }
    }
    var from: Int; var to: Int; var since: Int?
    var flows: [Flow]; var bins: Bins; var events: [Event]; var total: Int
    var reasons: [Reason]; var sessions: [Session]
}

struct SessionTrace: Codable { var events: [Explore.Event] }
struct EventDetail: Codable { var event: Explore.Event?; var chain: [Explore.Event]; var connections: [Explore.Event] }

enum EventKind: String, CaseIterable, Identifiable {
    case all = "", tool, model, traffic, fail, log
    var id: String { rawValue }
    var label: String {
        switch self {
        case .all: "Everything"
        case .tool: "Tool calls"
        case .model: "Model calls"
        case .traffic: "Traffic"
        case .fail: "Failed"
        case .log: "Service logs"
        }
    }
}

@MainActor
final class Explorer: ObservableObject {
    @Published var hours = 24
    @Published var zoom: ClosedRange<Int>?
    @Published var kind = EventKind.all
    @Published var who: String?
    @Published var search = ""
    @Published var reason: String?
    @Published var data: Explore?
    @Published var session: Explore.Session?
    @Published var trace: SessionTrace?
    @Published var picked: String?
    @Published var detail: EventDetail?
    @Published var failed = false
    @Published var allPrograms = false
    @Published private var answered: [String] = []
    private var asked = 0

    var filtered: Bool { kind != .all || who != nil || !search.isEmpty || zoom != nil }

    private var question: [String] {
        [kind.rawValue, who ?? "", reason ?? "", search.trimmingCharacters(in: .whitespaces), "\(hours)", "\(String(describing: zoom))"]
    }
    var waiting: Bool { answered != question }

    private func ask<T: Decodable & Sendable>(_ store: Store, _ args: [String], _ type: T.Type, typed: String? = nil) async -> T? {
        guard let data = await store.query(args, typed: typed) else { return nil }
        return try? JSONDecoder().decode(T.self, from: data)
    }

    func load(_ store: Store) async {
        asked += 1
        let mine = asked
        let asking = question
        failed = false
        let now = Int(Date().timeIntervalSince1970)
        let from = zoom?.lowerBound ?? now - hours * 3600
        let to = zoom?.upperBound ?? now
        var args = ["explore", "\(from)", "\(to)", "--no-scan"]
        let words = search.trimmingCharacters(in: .whitespaces)
        if kind != .all { args += ["--kind", kind.rawValue] }
        if let who { args += ["--who", who] }
        if let reason { args += ["--reason", reason] }
        if !words.isEmpty { args += ["--search", "-"] }
        let found = await ask(store, args, Explore.self, typed: words.isEmpty ? nil : words)
        guard mine == asked else { return }
        failed = found == nil
        if let found { data = found; answered = asking }
    }

    func open(_ s: Explore.Session, _ store: Store) async {
        session = s
        trace = nil
        picked = nil
        detail = nil
        let found = await ask(store, ["session", s.id, "--no-scan"], SessionTrace.self)
        if session?.id == s.id { trace = found ?? SessionTrace(events: []) }
    }

    func pick(_ e: Explore.Event, _ store: Store) async {
        picked = e.id
        detail = EventDetail(event: e, chain: [], connections: [])
        guard ["tool", "prompt", "connection"].contains(e.kind) else { return }
        let found = await ask(store, ["event", e.id, "--result", "--no-scan"], EventDetail.self)
        if picked == e.id, let found, found.event != nil { detail = found }
    }

    func preset(_ wanted: String, _ store: Store) async {
        let parts = wanted.split(separator: ":", maxSplits: 1).map(String.init)
        if parts.count == 2 {
            switch parts[0] {
            case "who": who = parts[1]
            case "programs": allPrograms = parts[1] == "all"
            case "kind": kind = EventKind(rawValue: parts[1]) ?? .all
            case "search": search = parts[1]
            default: break
            }
        }
        await load(store)
        if parts.first == "session", let s = data?.sessions.first(where: { $0.id == parts[1] }) { await open(s, store) }
        if parts.first == "event" {
            picked = parts[1]
            detail = await ask(store, ["event", parts[1], "--result", "--no-scan"], EventDetail.self)
        }
    }

    func clear() {
        zoom = nil
        kind = .all
        who = nil
        search = ""
        reason = nil
        session = nil
        trace = nil
        picked = nil
        detail = nil
    }
}
