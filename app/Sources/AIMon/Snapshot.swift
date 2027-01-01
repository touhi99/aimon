import Foundation

struct Snapshot: Codable {
    struct Limit: Codable { var pct: Double?; var resets_at: String? }
    struct Limits: Codable {
        var source: String
        var fetched: Int?
        var session: Limit?
        var weekly: Limit?
    }
    struct AgyBucket: Codable, Identifiable {
        var id: String
        var name: String
        var window: String
        var pct: Double
        var resets_at: String?
    }
    struct AgyGroup: Codable, Identifiable {
        var name: String
        var description: String?
        var buckets: [AgyBucket]
        var id: String { name }
    }
    struct AgyLimits: Codable {
        var source: String
        var fetched: Int?
        var session: Limit?
        var weekly: Limit?
        var groups: [AgyGroup]?
    }
    struct API: Codable {
        struct App: Codable, Identifiable { var name: String; var cost: Double; var tokens: Int; var id: String { name } }
        var today: Double, week: Double, month: Double
        var unpriced: Int?
        var daily: [Double]
        var by_app: [App]
    }
    struct Claude: Codable { var today_tokens: Int; var week_tokens: Int; var output: Int; var cache_read: Int; var cache_hit: Double }
    struct Hour: Codable { var claude: Int; var other: Int }
    struct Named: Codable, Identifiable { var name: String; var tokens: Int; var cost: Double?; var kind: String?; var daily: [Int]?; var id: String { name + (kind ?? "") } }
    var generated: Int
    var limits: Limits
    var agy_limits: AgyLimits?
    var claudePlanOn: Bool { limits.source != "off" && limits.source != "none" }
    var agyPlanOn: Bool { agy_limits?.source == "live" || agy_limits?.source == "stale" || (antigravity?.week_tokens ?? 0) > 0 }
    var api: API
    var claude: Claude
    var antigravity: Claude?
    var cache_hit: Double?
    var hourly: [Hour]
    var daily_tokens: [Int]
    var projects: [Named]
    var models: [Named]
}

struct ServiceNode: Codable, Identifiable, Equatable {
    var id: String
    var name: String
    var group: String
    var kind: String
    var status: String
    var port: Int?
    var ports: [Int]
    var url: String?
    var health: String?
    var latency_ms: Int?
    var label: String?
    var pid: Int?
    var mem_mb: Int?
    var uptime: String?
    var app_path: String?
    var project: String?
    var detail: String
    var depends_on: [String]
}

struct ServiceSummary: Codable, Equatable {
    var up: Int
    var down: Int
    var degraded: Int
    var idle: Int
    var infra_up: Int
}

struct ServicesData: Codable, Equatable {
    var generated: Int
    var nodes: [ServiceNode]
    var summary: ServiceSummary
}

struct CommitYear: Codable { var days: [String]; var counts: [Int] }

struct LogService: Codable, Identifiable {
    var label: String; var project: String?; var path: String; var kind: String
    var loaded: Bool; var pid: Int?; var status: Int; var down: Bool
    var size: Int; var modified: Int?; var errors: Int; var last_error: Int?; var tracked: Int?; var lines: [LogLine]
    var id: String { label }
    var failing: Bool { down || (pid == nil && status != 0) }
    var name: String { label.split(separator: ".").dropFirst().joined(separator: ".") }
}
struct LogLine: Codable {
    var t: Int?; var own: Bool; var pid: Int?; var err: Bool; var text: String
}
struct LogData: Codable { var dir: String; var services: [LogService] }

struct TokenHistory: Codable {
    var daily: [Int]
}

struct MonthView: Codable {
    var label: String
    var first: String
    var total: Double
    var daily: [Double]
    var has_prev: Bool
    var by_app: [Snapshot.API.App]
}

struct TraceTool: Codable, Identifiable { var name: String; var n: Int; var err: Int; var id: String { name } }
struct TraceFail: Codable {
    var tool: String; var arg: String; var msg: String; var kind: String
    var ts: Int?; var project: String?
}
struct TraceSession: Codable, Identifiable {
    var fails: [TraceFail]
    var id: String; var source: String?; var project: String; var model: String
    var start: Int; var end: Int; var tokens: Int; var calls: Int; var tools: Int; var errors: Int
    var top: [TraceTool]
}
struct TraceData: Codable {
    var sessions: [TraceSession]
    var tools_24h: Int; var errors_24h: Int
    var top_24h: [TraceTool]
    var kinds_24h: [String: Int]
    var daily: [TraceDay]?
}
struct TraceDay: Codable, Identifiable {
    var day: Int; var calls: Int; var exit: Int; var blocked: Int; var error: Int
    var id: Int { day }
    var fails: Int { exit + blocked + error }
}
struct NetConn: Codable, Identifiable {
    var host: String; var ip: String; var port: String; var known: Bool; var pid: String; var up: String
    var id: String { pid + ip + port }
}
struct NetProc: Codable, Identifiable {
    var name: String; var ai: Bool; var conns: Int; var unknown: Int
    var `in`: Int; var out: Int; var hosts: [String]; var detail: [NetConn]
    var id: String { name }
}
struct NetData: Codable { var procs: [NetProc] }
struct ProjRow: Codable, Identifiable {
    var name: String; var state: String?; var path: String
    var running: Int; var down: [String]; var ports: [Int]
    var remote: Bool; var upstream: Bool; var ahead: Int; var changed: Int
    var security: Sec?
    var id: String { path }
}
struct SecItem: Codable, Identifiable {
    var package: String; var version: String; var id: String; var summary: String
    var short: String { "\(package) \(version) · \(id)" }
}
struct Sec: Codable {
    var secrets: Int; var advisories: Int; var items: [SecItem]?; var checked: String?
    var malware: [SecItem] { (items ?? []).filter { $0.id.hasPrefix("MAL-") } }
    var urgent: Bool { secrets > 0 || !malware.isEmpty }
}
struct ProjData: Codable { var root: String?; var projects: [ProjRow] }
struct UseRow: Codable, Identifiable {
    var name: String; var path: String; var apps: [String]
    var days28: Int; var uses7: Int; var uses28: Int; var secs7: Int; var secs28: Int; var last: Int?
    var commits28: Int; var status: String
    var weeks: [Int]; var week_secs: [Int]; var days: [String]; var counts: [Int]; var day_secs: [Int]
    var id: String { path }
}
struct UseData: Codable { var since: Int?; var rows: [UseRow]; var untracked: [String] }

struct PaceWeek: Codable, Identifiable {
    var week: String; var runs: Int; var p50_secs: Int; var p90_secs: Int
    var id: String { week }
}
struct PaceProject: Codable, Identifiable {
    var name: String; var state: String?; var commit_days28: Int; var maintained: Bool; var strip: [Bool]?
    var id: String { name }
}
struct PaceData: Codable {
    var weeks: [PaceWeek]
    var maintained: Int; var projects_total: Int; var projects: [PaceProject]
}

enum Fmt {
    private static let isoFrac: ISO8601DateFormatter = {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return f
    }()
    private static let isoPlain = ISO8601DateFormatter()
    private static let dayFmt: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd"
        return f
    }()
    private static let resetFmt: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "EEE HH:mm"
        return f
    }()

    static func parseDay(_ s: String) -> Date? { dayFmt.date(from: s) }
    static func parseISO(_ s: String) -> Date? { isoFrac.date(from: s) ?? isoPlain.date(from: s) }
    static func todayStamp() -> String { dayFmt.string(from: Date()) }

    static func bytes(_ n: Int) -> String {
        let f = Double(n)
        if f >= 1e9 { return String(format: "%.1f GB", f / 1e9) }
        if f >= 1e6 { return String(format: "%.1f MB", f / 1e6) }
        if f >= 1e3 { return String(format: "%.0f KB", f / 1e3) }
        return "\(n) B"
    }
    static func ago(_ ts: Int) -> String {
        let s = Int(Date().timeIntervalSince1970) - ts
        if s < 90 { return "now" }
        if s < 3600 { return "\(s / 60)m ago" }
        if s < 86400 { return "\(s / 3600)h ago" }
        return "\(s / 86400)d ago"
    }
    static func dur(_ a: Int, _ b: Int) -> String {
        let m = max(0, b - a) / 60
        return m < 60 ? "\(max(m, 1))m" : "\(m / 60)h \(m % 60)m"
    }
    static func duration(_ secs: Int) -> String {
        if secs < 60 { return secs == 0 ? "0m" : "<1m" }
        let m = secs / 60
        return m < 60 ? "\(m)m" : "\(m / 60)h \(m % 60)m"
    }
    static func money(_ v: Double) -> String {
        if v == 0 { return "$0" }
        return v >= 100 ? String(format: "$%.0f", v) : String(format: "$%.2f", v)
    }
    static func tokens(_ n: Int) -> String {
        let f = Double(n)
        if f >= 1e9 { return String(format: "%.2fB", f / 1e9) }
        if f >= 1e6 { return String(format: "%.1fM", f / 1e6) }
        if f >= 1e3 { return String(format: "%.0fK", f / 1e3) }
        return "\(n)"
    }
    static func resets(_ iso: String?) -> String {
        guard let iso, let d = parseISO(iso) else { return "" }
        let s = Int(d.timeIntervalSinceNow)
        if s <= 0 { return "resetting" }
        if s < 3600 { return "resets in \(s / 60)m" }
        if s < 86400 { return "resets in \(s / 3600)h \((s % 3600) / 60)m" }
        return "resets " + resetFmt.string(from: d)
    }
}

struct BundleData: Decodable {
    let snapshot: Snapshot
    let projects: ProjData?
    let usage: UseData?
    let pace: PaceData?
    let services: ServicesData?
    let logs: LogData?
    let net: NetData?
    let trace: TraceData?
}

@MainActor
final class Store: ObservableObject {
    @Published var snap: Snapshot?
    @Published var error: String?
    @Published var monthBack = 0
    @Published var month: MonthView?
    @Published var tokenDays = 14
    @Published var tokenHistory: [Int]?
    @Published var commitYears: [String: CommitYear] = [:]
    @Published var logs: LogData?
    @Published var trace: TraceData?
    @Published var net: NetData?
    @Published var projects: ProjData?
    @Published var usage: UseData?
    @Published var pace: PaceData?
    @Published var services: ServicesData?
    @Published var hardware: HardwareReading?
    @Published var hardwareTrail: [HardwareReading] = []
    @Published var hardwareHistory: HardwareHistory?
    @Published var hardwareHours = 24
    @Published var fanRun: HardwareHistory.FanRun?
    @Published var fanRunHistory: HardwareHistory?
    @Published var lastRefresh: Date?
    @Published var failedLoads: Set<String> = []
    @Published var isRefreshing = false
    @Published var dismissed = UserDefaults.standard.dictionary(forKey: "dismissed") as? [String: Double] ?? [:]

    private var usageAt = Date.distantPast
    private var trackedAppsCache: Set<String> = []
    var trackedApps: Set<String> { trackedAppsCache }
    var onChange: (() -> Void)?
    var isUIVisible: Bool = false {
        didSet {
            if isUIVisible && !oldValue {
                hardwareTrail = recentHardware
                hardware = recentHardware.last
                loadHardware()
                refresh(forceFull: true)
            }
        }
    }

    private let sampler = HardwareSampler()
    private var connectionFeed: ConnectionFeed?
    private var recentHardware: [HardwareReading] = []
    private var timer: Timer?
    private var liveTimer: Timer?
    private var scannerTimer: Timer?
    private var scannerRunning = false
    private var pendingTime: [String: Int] = [:]
    private var lastTimeFlush = Date()

    private var binary: String {
        if let r = Bundle.main.resourcePath, FileManager.default.isExecutableFile(atPath: r + "/aimon") { return r + "/aimon" }
        return "aimon"
    }

    func enable(_ key: String) {
        let bin = binary
        Task.detached {
            _ = Store.run(bin, ["config", key, "on"])
            await MainActor.run { self.refresh(forceFull: true) }
        }
    }

    func disable(_ key: String) {
        let bin = binary
        Task.detached {
            _ = Store.run(bin, ["config", key, "off"])
            await MainActor.run { self.refresh(forceFull: true) }
        }
    }

    func start() {
        refresh(forceFull: true)
        timer = Timer.scheduledTimer(withTimeInterval: 30, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.refresh(forceFull: false) }
        }
        liveTimer = Timer.scheduledTimer(withTimeInterval: 5, repeats: true) { [weak self] _ in
            Task { @MainActor in
                guard let self, self.isUIVisible else { return }
                self.refreshServices()
            }
        }
    }

    func startHardware(recording: Bool) {
        let bin = binary
        sampler.start { reading in
            Task { @MainActor in
                self.recentHardware = self.recentHardware.suffix(59) + [reading]
                guard self.isUIVisible else { return }
                self.hardware = reading
                self.hardwareTrail = self.recentHardware
            }
        } onMinute: { minute in
            guard recording else { return }
            _ = Store.run(bin, ["hardware", "add", minute])
            Task { @MainActor in if self.isUIVisible { self.loadHardware() } }
        }
    }

    func setHardwareHours(_ hours: Int) {
        hardwareHours = hours
        showFanRun(nil)
        loadHardware()
    }

    func loadHardware() {
        let hours = hardwareHours
        fetch(["hardware", "\(hours)"], HardwareHistory.self) { if self.hardwareHours == hours { self.hardwareHistory = $0 } }
    }

    func showFanRun(_ run: HardwareHistory.FanRun?) {
        fanRun = run
        fanRunHistory = nil
        guard let run else { return }
        fetch(["hardware", "\(run.start - 180)", "\(run.stop)"], HardwareHistory.self) { if self.fanRun?.id == run.id { self.fanRunHistory = $0 } }
    }

    func startWatching() {
        let watcher = Process()
        watcher.executableURL = URL(fileURLWithPath: binary)
        watcher.arguments = ["watch"]
        let pipe = Pipe()
        let input = pipe.fileHandleForWriting
        let feed = ConnectionFeed { text in try? input.write(contentsOf: Data(text.utf8)) }
        if feed.start() {
            watcher.arguments = ["watch", "--feed"]
            watcher.standardInput = pipe
            connectionFeed = feed
        }
        watcher.terminationHandler = { _ in
            Task { @MainActor in
                try? await Task.sleep(for: .seconds(10))
                self.startWatching()
            }
        }
        try? watcher.run()
    }

    func startScanner() {
        DispatchQueue.main.asyncAfter(deadline: .now() + 5) { [weak self] in
            self?.maybeRunScanner()
        }
        scannerTimer = Timer.scheduledTimer(withTimeInterval: 60, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.maybeRunScanner() }
        }
    }

    func maybeRunScanner() {
        guard !scannerRunning else { return }
        let fm = FileManager.default
        let home = fm.homeDirectoryForCurrentUser
        let appSupport = home.appendingPathComponent("Library/Application Support/aimon")
        guard let data = try? Data(contentsOf: appSupport.appendingPathComponent("config.json")),
              let cfg = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let scanner = cfg["scanner"] as? String, !scanner.isEmpty,
              fm.isExecutableFile(atPath: scanner) else { return }
        let hour = (cfg["scanner_hour"] as? Int) ?? 9
        let now = Date()
        guard Calendar.current.component(.hour, from: now) >= hour else { return }
        let today = Fmt.todayStamp()
        let stampURL = appSupport.appendingPathComponent("scanner-last")
        if let last = try? String(contentsOf: stampURL, encoding: .utf8),
           last.trimmingCharacters(in: .whitespacesAndNewlines) == today {
            return
        }
        scannerRunning = true
        try? today.write(to: stampURL, atomically: true, encoding: .utf8)
        Task.detached(priority: .utility) {
            let logDir = home.appendingPathComponent("Library/Logs/dev")
            try? FileManager.default.createDirectory(at: logDir, withIntermediateDirectories: true)
            let logURL = logDir.appendingPathComponent("aimon-scanner.log")
            if !FileManager.default.fileExists(atPath: logURL.path) {
                FileManager.default.createFile(atPath: logURL.path, contents: nil)
            }
            let p = Process()
            p.executableURL = URL(fileURLWithPath: scanner)
            p.currentDirectoryURL = home
            let fh = try? FileHandle(forWritingTo: logURL)
            fh?.seekToEndOfFile()
            if let fh {
                let header = "\n=== \(ISO8601DateFormatter().string(from: Date())) \(scanner) ===\n"
                fh.write(Data(header.utf8))
                p.standardOutput = fh
                p.standardError = fh
            }
            do {
                try p.run()
                p.waitUntilExit()
            } catch {
                fh?.write(Data("failed to run scanner: \(error)\n".utf8))
            }
            try? fh?.close()
            await MainActor.run {
                self.scannerRunning = false
                self.refresh(forceFull: true)
            }
        }
    }

    func dismiss(_ d: Dismissal) {
        let now = Date().timeIntervalSince1970
        dismissed = dismissed.filter { $0.value > now }
        dismissed[d.key] = d.until.timeIntervalSince1970
        UserDefaults.standard.set(dismissed, forKey: "dismissed")
    }

    func restoreDismissed() {
        dismissed = [:]
        UserDefaults.standard.removeObject(forKey: "dismissed")
    }

    func setMonth(_ back: Int) {
        monthBack = max(0, back)
        if monthBack == 0 { month = nil; return }
        let n = monthBack
        fetch(["month", "\(n)", "--no-scan"], MonthView.self) { if self.monthBack == n { self.month = $0 } }
    }

    func setTokenDays(_ n: Int) {
        tokenDays = n
        tokenHistory = nil
        if n == 14 { return }
        fetch(["tokens", "\(n)", "--no-scan"], TokenHistory.self) { if self.tokenDays == n { self.tokenHistory = $0.daily } }
    }

    private func fetch<T: Decodable & Sendable>(_ args: [String], _ type: T.Type, _ apply: @escaping @MainActor (T) -> Void) {
        let bin = binary, key = args[0]
        failedLoads.remove(key)
        Task.detached {
            guard let data = Store.run(bin, args), let v = try? JSONDecoder().decode(T.self, from: data) else {
                await MainActor.run { _ = self.failedLoads.insert(key) }
                return
            }
            await MainActor.run { apply(v) }
        }
    }

    func query(_ args: [String], typed: String? = nil) async -> Data? {
        let bin = binary
        return await Task.detached { Store.run(bin, args, typed: typed) }.value
    }

    func loadCommits(_ path: String) {
        if commitYears.count > 24 { commitYears.removeAll() }
        fetch(["commits", path], CommitYear.self) { self.commitYears[path] = $0 }
    }

    func recordUse(_ key: String) {
        let bin = binary
        Task.detached { _ = Store.run(bin, ["use", key, "--via", "app"]) }
    }

    func recordTime(_ key: String, _ secs: Int) {
        pendingTime[key, default: 0] += secs
        if Date().timeIntervalSince(lastTimeFlush) >= 60 {
            flushPendingTime()
        }
    }

    func flushPendingTime() {
        guard !pendingTime.isEmpty else { return }
        let batch = pendingTime
        pendingTime.removeAll()
        lastTimeFlush = Date()
        let bin = binary
        Task.detached {
            for (key, secs) in batch where secs > 0 {
                _ = Store.run(bin, ["time", key, String(min(secs, 600))])
            }
        }
    }

    nonisolated private static func run(_ bin: String, _ args: [String], typed: String? = nil, timeout: TimeInterval = 25) -> Data? {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: bin)
        p.arguments = args
        let out = Pipe()
        let err = Pipe()
        p.standardOutput = out
        p.standardError = err
        let input = typed.map { _ in Pipe() }
        if let input { p.standardInput = input }
        guard (try? p.run()) != nil else { return nil }
        if let input, let typed {
            try? input.fileHandleForWriting.write(contentsOf: Data(typed.utf8))
            try? input.fileHandleForWriting.close()
        }

        let group = DispatchGroup()
        var outData = Data()
        var errData = Data()
        group.enter()
        DispatchQueue.global(qos: .utility).async {
            outData = out.fileHandleForReading.readDataToEndOfFile()
            group.leave()
        }
        group.enter()
        DispatchQueue.global(qos: .utility).async {
            errData = err.fileHandleForReading.readDataToEndOfFile()
            group.leave()
        }

        let waiter = DispatchWorkItem {
            if p.isRunning { p.terminate() }
        }
        DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + timeout, execute: waiter)
        p.waitUntilExit()
        waiter.cancel()
        _ = group.wait(timeout: .now() + 2)

        if p.terminationStatus != 0 {
            let stamp = ISO8601DateFormatter().string(from: Date())
            FileHandle.standardError.write(Data("\(stamp) aimon \(args.first ?? "") exited \(p.terminationStatus)\n".utf8) + errData)
            return nil
        }
        return outData
    }

    var staleNote: String? {
        guard error != nil else { return nil }
        guard let lastRefresh else { return "Update failed" }
        return "Update failed, showing \(lastRefresh.formatted(date: .omitted, time: .shortened))"
    }

    private var refreshing = false
    private var refreshAgain = false
    private var servicesRefreshing = false

    func refreshServices() {
        guard !servicesRefreshing else { return }
        servicesRefreshing = true
        let bin = binary
        Task.detached {
            defer { Task { @MainActor in self.servicesRefreshing = false } }
            guard let data = Store.run(bin, ["services"], timeout: 10),
                  let parsed = try? JSONDecoder().decode(ServicesData.self, from: data) else { return }
            await MainActor.run {
                if self.services != parsed {
                    self.services = parsed
                    self.onChange?()
                }
            }
        }
    }

    func refresh(forceFull: Bool = true) {
        guard !refreshing else {
            if forceFull { refreshAgain = true }
            return
        }
        refreshing = true
        isRefreshing = true
        let bin = binary
        let full = forceFull || isUIVisible || logs == nil || trace == nil || net == nil
        let wantUsage = Date().timeIntervalSince(usageAt) > 300 || usage == nil
        var args = ["bundle"]
        if wantUsage { args.append("--usage") }
        if full { args.append("--full") }
        let bundleArgs = args
        Task.detached {
            defer {
                Task { @MainActor in
                    self.refreshing = false
                    self.isRefreshing = false
                    if self.refreshAgain {
                        self.refreshAgain = false
                        self.refresh(forceFull: true)
                    }
                }
            }
            do {
                let data = Store.run(bin, bundleArgs) ?? Data()
                let b = try JSONDecoder().decode(BundleData.self, from: data)
                await MainActor.run {
                    self.snap = b.snapshot
                    self.error = nil
                    self.lastRefresh = Date()
                    if let p = b.projects { self.projects = p }
                    if let u = b.usage {
                        self.usage = u
                        self.trackedAppsCache = Set(u.rows.flatMap { $0.apps })
                        self.usageAt = Date()
                    }
                    if let pc = b.pace { self.pace = pc }
                    if let sv = b.services, self.services != sv { self.services = sv }
                    if let lg = b.logs { self.logs = lg }
                    if let n = b.net { self.net = n }
                    if let t = b.trace { self.trace = t }
                    self.onChange?()
                }
            } catch {
                await MainActor.run { self.error = "\(error)"; self.onChange?() }
            }
        }
    }
}
