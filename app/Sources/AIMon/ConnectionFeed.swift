import Foundation

final class ConnectionFeed: @unchecked Sendable {
    private typealias Source = UnsafeMutableRawPointer
    private typealias Details = @convention(block) (CFDictionary) -> Void
    private typealias Event = @convention(block) () -> Void
    private typealias Create = @convention(c) (CFAllocator?, DispatchQueue, @escaping @convention(block) (Source) -> Void) -> Source?
    private typealias OnDetails = @convention(c) (Source, @escaping Details) -> Void
    private typealias OnEvent = @convention(c) (Source, @escaping Event) -> Void
    private typealias Act = @convention(c) (Source) -> Void
    private typealias QueryAll = @convention(c) (Source, @escaping Event) -> Void

    private struct Connection {
        var name = ""
        var received = 0
        var sent = 0
        var written = false
    }

    private let queue = DispatchQueue(label: "aimon.connections")
    private let write: (String) -> Void
    private var manager: UnsafeMutableRawPointer?
    private var timer: DispatchSourceTimer?
    private var open: [UnsafeMutableRawPointer: Connection] = [:]
    private var changed: Set<UnsafeMutableRawPointer> = []
    private var lines: [String] = []
    private var ready = false

    init(write: @escaping (String) -> Void) { self.write = write }

    func start() -> Bool {
        guard let library = dlopen("/System/Library/PrivateFrameworks/NetworkStatistics.framework/NetworkStatistics", RTLD_NOW) else { return false }
        func load<T>(_ name: String, _ type: T.Type) -> T? { dlsym(library, name).map { unsafeBitCast($0, to: type) } }
        guard let create = load("NStatManagerCreate", Create.self),
              let addTCP = load("NStatManagerAddAllTCP", Act.self), let addUDP = load("NStatManagerAddAllUDP", Act.self),
              let onDescription = load("NStatSourceSetDescriptionBlock", OnDetails.self), let onCounts = load("NStatSourceSetCountsBlock", OnDetails.self),
              let onRemoved = load("NStatSourceSetRemovedBlock", OnEvent.self), let describe = load("NStatSourceQueryDescription", Act.self),
              let queryAll = load("NStatManagerQueryAllSources", QueryAll.self),
              let describeAll = load("NStatManagerQueryAllSourcesDescriptions", QueryAll.self)
        else { return false }
        let made = create(nil, queue) { [weak self] source in
            self?.open[source] = Connection()
            onDescription(source) { [weak self] in self?.update(source, $0 as NSDictionary) }
            onCounts(source) { [weak self] in self?.update(source, $0 as NSDictionary) }
            onRemoved(source) { [weak self] in self?.close(source) }
            describe(source)
        }
        guard let made else { return false }
        manager = made
        addTCP(made)
        addUDP(made)
        queue.asyncAfter(deadline: .now() + 0.5) { [weak self] in
            describeAll(made) { queryAll(made) { self?.ready = true; self?.flush() } }
        }
        let ticks = DispatchSource.makeTimerSource(queue: queue)
        ticks.schedule(deadline: .now() + 1, repeating: 1)
        ticks.setEventHandler { [weak self] in
            self?.flush()
            describeAll(made) {}
            queryAll(made) {}
        }
        ticks.resume()
        timer = ticks
        return true
    }

    private func update(_ source: Source, _ d: NSDictionary) {
        guard var c = open[source] else { return }
        if let remote = Self.address(d["remoteAddress"]), let local = Self.address(d["localAddress"]),
           let process = d["processName"] as? String, let pid = d["processID"] as? Int {
            let kind = (d["provider"] as? String ?? "TCP").lowercased()
            let name = "\(process).\(pid)\t\(kind) \(local)<->\(remote)"
            if !c.written || c.name.isEmpty { c.name = name }
        }
        let received = d["rxBytes"] as? Int ?? c.received
        let sent = d["txBytes"] as? Int ?? c.sent
        if received != c.received || sent != c.sent || !c.written { changed.insert(source) }
        c.received = max(received, c.received)
        c.sent = max(sent, c.sent)
        let isNew = !c.written && !c.name.isEmpty
        open[source] = c
        if isNew { flush() }
    }

    private func close(_ source: Source) {
        if let c = open[source], !c.name.isEmpty { lines.append("end\t\(c.name)\t\(c.received)\t\(c.sent)") }
        open[source] = nil
        changed.remove(source)
    }

    private func flush() {
        guard ready else { return }
        for source in changed {
            guard var c = open[source], !c.name.isEmpty else { continue }
            lines.append("open\t\(c.name)\t\(c.received)\t\(c.sent)")
            c.written = true
            open[source] = c
            changed.remove(source)
        }
        write(lines.joined(separator: "\n") + "\n.\n")
        lines = []
    }

    private static func address(_ value: Any?) -> String? {
        guard let data = value as? Data, data.count >= 16 else { return nil }
        let bytes = [UInt8](data)
        let port = Int(bytes[2]) << 8 | Int(bytes[3])
        guard port != 0 else { return nil }
        if bytes[1] == UInt8(AF_INET) {
            let ip = bytes[4 ..< 8].map(String.init).joined(separator: ".")
            return ip == "0.0.0.0" ? nil : "\(ip):\(port)"
        }
        guard bytes[1] == UInt8(AF_INET6), bytes.count >= 24 else { return nil }
        var raw = Array(bytes[8 ..< 24])
        guard raw.contains(where: { $0 != 0 }) else { return nil }
        if raw.prefix(10).allSatisfy({ $0 == 0 }), raw[10] == 0xff, raw[11] == 0xff {
            return raw[12...].map(String.init).joined(separator: ".") + ":\(port)"
        }
        if raw[0] == 0xfe, raw[1] & 0xc0 == 0x80 { raw[2] = 0; raw[3] = 0 }
        var text = [CChar](repeating: 0, count: Int(INET6_ADDRSTRLEN))
        guard inet_ntop(AF_INET6, &raw, &text, socklen_t(text.count)) != nil else { return nil }
        return String(cString: text) + ".\(port)"
    }
}
