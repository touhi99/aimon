import Foundation
import IOKit
import Sensors

struct AppLoad: Identifiable, Equatable {
    var name: String
    var gpuJoules = 0.0
    var cpuJoules = 0.0
    var memory = 0.0
    var written = 0.0
    var id: String { name }
    var joules: Double { gpuJoules + cpuJoules }
}

struct HardwareReading: Equatable {
    var at = Date()
    var seconds = 0.0
    var systemWatts: Double?
    var gpuWatts: Double?
    var appWatts = 0.0
    var chip: Double?
    var drive: Double?
    var fan: Double?
    var fanMax: Double?
    var cpu: Double?
    var gpu: Double?
    var memoryUsed = 0.0
    var memoryCompressed = 0.0
    var memoryTotal = Double(ProcessInfo.processInfo.physicalMemory)
    var memoryPressure = 1
    var swap = 0.0
    var driveFree = 0.0
    var driveTotal = 0.0
    var readRate: Double?
    var writeRate: Double?
    var driveWorn: Int?
    var driveWritten: Double?
    var battery: Battery?
    var thermal = ProcessInfo.ThermalState.nominal
    var apps: [AppLoad] = []

    struct Battery: Equatable {
        var percent: Double
        var health: Double
        var cycles: Int
        var plugged: Bool
    }

    var topApp: AppLoad? { apps.max { $0.joules < $1.joules } }
}

final class HardwareSampler: @unchecked Sendable {
    static let interval = 5.0
    private let queue = DispatchQueue(label: "dev.aimon.hardware", qos: .utility)
    private var timer: DispatchSourceTimer?
    private var energy: [ProcessKey: (energy: UInt64, written: UInt64)] = [:]
    private var gpuTime: [UInt64: UInt64] = [:]
    private var names: [ProcessKey: String] = [:]
    private var ticks: (busy: Double, all: Double)?
    private var driveBytes: (read: Double, written: Double)?
    private var health = SensorDriveHealth()
    private var healthAt = Date.distantPast
    private var last: DispatchTime?
    private var minute = MinuteTotals()

    private struct ProcessKey: Hashable {
        var pid: pid_t
        var started: UInt64
    }

    func start(onReading: @escaping @Sendable (HardwareReading) -> Void, onMinute: @escaping @Sendable (String) -> Void) {
        let source = DispatchSource.makeTimerSource(queue: queue)
        source.schedule(deadline: .now(), repeating: Self.interval, leeway: .milliseconds(500))
        source.setEventHandler { [weak self] in
            guard let self, let reading = self.sample() else { return }
            if let finished = self.minute.add(reading) { onMinute(finished) }
            onReading(reading)
        }
        source.resume()
        timer = source
    }

    private func sample() -> HardwareReading? {
        let now = DispatchTime.now()
        let gpuJoules = finite(sensor_gpu_joules_since_last())
        let clients = gpuClients()
        let processes = processList()
        let cpu = cpuShare()
        let drive = driveRates()
        defer { last = now }
        guard let last else { return nil }
        let seconds = Double(now.uptimeNanoseconds - last.uptimeNanoseconds) / 1e9
        guard seconds > 0.5, seconds < 60 else { return nil }

        var r = HardwareReading()
        r.seconds = seconds
        r.gpuWatts = gpuJoules.map { $0 / seconds }
        r.apps = split(processes, clients, gpuJoules ?? 0)
        r.appWatts = r.apps.reduce(0) { $0 + $1.cpuJoules } / seconds
        r.systemWatts = finite(sensor_smc_value("PSTR")).map { max($0, (r.gpuWatts ?? 0) + r.appWatts) }
        let temperatures = sensor_temperatures()
        r.chip = finite(temperatures.chip)
        r.drive = finite(temperatures.drive)
        let fans = Int(finite(sensor_smc_value("FNum")) ?? 0)
        if fans > 0 {
            r.fan = (0..<fans).compactMap { finite(sensor_smc_value("F\($0)Ac")) }.max()
            r.fanMax = finite(sensor_smc_value("F0Mx"))
        }
        r.cpu = cpu
        r.gpu = gpuBusy()
        readMemory(&r)
        readDrive(&r)
        r.readRate = drive.map { $0.read / seconds }
        r.writeRate = drive.map { $0.written / seconds }
        r.battery = battery()
        r.thermal = ProcessInfo.processInfo.thermalState
        return r
    }

    private func finite(_ v: Double) -> Double? { v.isFinite ? v : nil }

    private struct ProcessDelta {
        var key: ProcessKey
        var joules: Double
        var written: Double
        var memory: Double
    }

    private func processList() -> [ProcessDelta] {
        var buffer = [SensorProcess](repeating: SensorProcess(), count: 4096)
        let count = Int(sensor_processes(&buffer, Int32(buffer.count)))
        let first = energy.isEmpty
        var seen: [ProcessKey: (energy: UInt64, written: UInt64)] = [:]
        seen.reserveCapacity(count)
        let out = buffer.prefix(count).map { p in
            let key = ProcessKey(pid: p.pid, started: p.started)
            let before = energy[key] ?? (first ? (p.energy_nj, p.written) : (0, 0))
            seen[key] = (p.energy_nj, p.written)
            return ProcessDelta(
                key: key,
                joules: Double(p.energy_nj - min(before.energy, p.energy_nj)) / 1e9,
                written: Double(p.written - min(before.written, p.written)),
                memory: Double(p.footprint)
            )
        }
        energy = seen
        names = names.filter { seen[$0.key] != nil }
        return out
    }

    private func gpuClients() -> [(pid: pid_t, name: String, time: Double)] {
        var out: [(pid: pid_t, name: String, time: Double)] = []
        var seen: [UInt64: UInt64] = [:]
        let first = gpuTime.isEmpty
        eachService("AGXAccelerator") { accelerator in
            eachChild(accelerator) { client in
                guard let creator = property(client, "IOUserClientCreator") as? String,
                      let usage = property(client, "AppUsage") as? [[String: Any]] else { return }
                let total = usage.reduce(UInt64(0)) { $0 + (($1["accumulatedGPUTime"] as? NSNumber)?.uint64Value ?? 0) }
                var id: UInt64 = 0
                IORegistryEntryGetRegistryEntryID(client, &id)
                seen[id] = total
                let before = gpuTime[id] ?? (first ? total : 0)
                guard total > before else { return }
                let parts = creator.dropFirst(4).split(separator: ",", maxSplits: 1)
                guard let pid = parts.first.flatMap({ pid_t($0) }) else { return }
                let name = parts.count > 1 ? parts[1].trimmingCharacters(in: .whitespaces) : "pid \(pid)"
                out.append((pid, name, Double(total - before)))
            }
        }
        gpuTime = seen
        return out
    }

    private func split(_ processes: [ProcessDelta], _ clients: [(pid: pid_t, name: String, time: Double)], _ gpuJoules: Double) -> [AppLoad] {
        var apps: [String: AppLoad] = [:]
        var nameOfPid: [pid_t: String] = [:]
        for p in processes {
            let name = names[p.key] ?? ProcessName.resolve(p.key.pid)
            names[p.key] = name
            nameOfPid[p.key.pid] = name
            var app = apps[name] ?? AppLoad(name: name)
            app.cpuJoules += p.joules
            app.memory += p.memory
            app.written += p.written
            apps[name] = app
        }
        let total = clients.reduce(0) { $0 + $1.time }
        for c in clients where total > 0 {
            let name = nameOfPid[c.pid] ?? ProcessName.system(c.name)
            apps[name, default: AppLoad(name: name)].gpuJoules += gpuJoules * c.time / total
        }
        return Array(apps.values)
    }

    private func cpuShare() -> Double? {
        var count: natural_t = 0
        var info: processor_info_array_t?
        var size: mach_msg_type_number_t = 0
        guard host_processor_info(mach_host_self(), PROCESSOR_CPU_LOAD_INFO, &count, &info, &size) == KERN_SUCCESS, let info else { return nil }
        defer { vm_deallocate(mach_task_self_, vm_address_t(bitPattern: info), vm_size_t(size) * vm_size_t(MemoryLayout<integer_t>.stride)) }
        var busy = 0.0, all = 0.0
        for core in 0..<Int(count) {
            for state in 0..<Int(CPU_STATE_MAX) {
                let t = Double(UInt32(bitPattern: info[core * Int(CPU_STATE_MAX) + state]))
                all += t
                if state != Int(CPU_STATE_IDLE) { busy += t }
            }
        }
        defer { ticks = (busy, all) }
        guard let ticks, all > ticks.all else { return nil }
        return max(0, min(100, (busy - ticks.busy) / (all - ticks.all) * 100))
    }

    private func gpuBusy() -> Double? {
        var out: Double?
        eachService("AGXAccelerator") { s in
            let stats = property(s, "PerformanceStatistics") as? [String: Any]
            out = (stats?["Device Utilization %"] as? NSNumber)?.doubleValue ?? out
        }
        return out
    }

    private func driveRates() -> (read: Double, written: Double)? {
        var read = 0.0, written = 0.0
        eachService("IOBlockStorageDriver") { s in
            let options = IOOptionBits(kIORegistryIterateRecursively | kIORegistryIterateParents)
            let place = IORegistryEntrySearchCFProperty(s, kIOServicePlane, "Protocol Characteristics" as CFString, kCFAllocatorDefault, options) as? [String: Any]
            guard place?["Physical Interconnect Location"] as? String == "Internal",
                  let stats = property(s, "Statistics") as? [String: Any] else { return }
            read += (stats["Bytes (Read)"] as? NSNumber)?.doubleValue ?? 0
            written += (stats["Bytes (Write)"] as? NSNumber)?.doubleValue ?? 0
        }
        defer { driveBytes = (read, written) }
        return driveBytes.map { (max(0, read - $0.read), max(0, written - $0.written)) }
    }

    private func readMemory(_ r: inout HardwareReading) {
        var stats = vm_statistics64()
        var count = mach_msg_type_number_t(MemoryLayout<vm_statistics64>.stride / MemoryLayout<integer_t>.stride)
        let ok = withUnsafeMutablePointer(to: &stats) { p in
            p.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics64(mach_host_self(), HOST_VM_INFO64, $0, &count)
            }
        }
        if ok == KERN_SUCCESS {
            let page = Double(vm_kernel_page_size)
            r.memoryCompressed = Double(stats.compressor_page_count) * page
            let app = Double(stats.internal_page_count) - Double(stats.purgeable_count)
            r.memoryUsed = (app + Double(stats.wire_count)) * page + r.memoryCompressed
        }
        var swap = xsw_usage()
        var size = MemoryLayout<xsw_usage>.size
        if sysctlbyname("vm.swapusage", &swap, &size, nil, 0) == 0 { r.swap = Double(swap.xsu_used) }
        var pressure: Int32 = 1
        size = MemoryLayout<Int32>.size
        if sysctlbyname("kern.memorystatus_vm_pressure_level", &pressure, &size, nil, 0) == 0 { r.memoryPressure = Int(pressure) }
    }

    private func readDrive(_ r: inout HardwareReading) {
        var fs = statfs()
        if statfs("/System/Volumes/Data", &fs) == 0 {
            r.driveFree = Double(fs.f_bavail) * Double(fs.f_bsize)
            r.driveTotal = Double(fs.f_blocks) * Double(fs.f_bsize)
        }
        if Date().timeIntervalSince(healthAt) > 3600 {
            healthAt = Date()
            if !sensor_drive_health(&health) { health = SensorDriveHealth() }
        }
        if health.written_bytes > 0 {
            r.driveWorn = Int(health.percent_used)
            r.driveWritten = health.written_bytes
        }
    }

    private func battery() -> HardwareReading.Battery? {
        var out: HardwareReading.Battery?
        eachService("AppleSmartBattery") { s in
            guard let percent = (property(s, "CurrentCapacity") as? NSNumber)?.doubleValue else { return }
            let data = property(s, "BatteryData") as? [String: Any]
            let full = (data?["NominalChargeCapacity"] as? NSNumber)?.doubleValue ?? 0
            let design = (data?["DesignCapacity"] as? NSNumber)?.doubleValue ?? 0
            out = .init(
                percent: percent,
                health: design > 0 ? min(100, full / design * 100) : 0,
                cycles: (property(s, "CycleCount") as? NSNumber)?.intValue ?? 0,
                plugged: (property(s, "ExternalConnected") as? NSNumber)?.boolValue ?? false
            )
        }
        return out
    }

    private func property(_ entry: io_registry_entry_t, _ key: String) -> Any? {
        IORegistryEntryCreateCFProperty(entry, key as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue()
    }

    private func eachService(_ name: String, _ body: (io_service_t) -> Void) {
        var iterator: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching(name), &iterator) == KERN_SUCCESS else { return }
        drain(iterator, body)
    }

    private func eachChild(_ parent: io_service_t, _ body: (io_service_t) -> Void) {
        var iterator: io_iterator_t = 0
        guard IORegistryEntryGetChildIterator(parent, kIOServicePlane, &iterator) == KERN_SUCCESS else { return }
        drain(iterator, body)
    }

    private func drain(_ iterator: io_iterator_t, _ body: (io_service_t) -> Void) {
        defer { IOObjectRelease(iterator) }
        while case let entry = IOIteratorNext(iterator), entry != 0 {
            autoreleasepool { body(entry) }
            IOObjectRelease(entry)
        }
    }
}

enum ProcessName {
    private static let interpreters = ["python", "node", "bun", "deno", "ruby"]

    private static let systemFolders = ["/System/", "/usr/libexec/", "/usr/sbin/", "/usr/bin/", "/sbin/", "/bin/", "/Library/Apple/"]

    static func resolve(_ pid: pid_t) -> String {
        let path = text(4096) { proc_pidpath(pid, $0, UInt32($1)) > 0 }
        let title = text(1024) { sensor_process_title(pid, $0, Int32($1)) }.split(separator: "/").last.map(String.init) ?? ""
        let program = path.split(separator: "/").last.map(String.init) ?? title
        if title.lowercased().hasPrefix("omlx") { return "oMLX" }
        if title == "claude" || path.contains("/claude/versions/") { return "Claude Code" }
        if interpreters.contains(where: program.lowercased().hasPrefix) {
            return repository(text(4096) { sensor_process_folder(pid, $0, Int32($1)) }) ?? program
        }
        if let bundle = path.split(separator: "/").first(where: { $0.hasSuffix(".app") }) {
            return bundle == "Xcode.app" && program != "Xcode" ? "App builds (Xcode tools)" : String(bundle.dropLast(4))
        }
        if path.isEmpty || systemFolders.contains(where: path.hasPrefix) { return system(program) }
        return program
    }

    static func system(_ name: String) -> String {
        name == "WindowServer" ? "Screen drawing" : "macOS background work"
    }

    private static func repository(_ folder: String) -> String? {
        var url = URL(fileURLWithPath: folder)
        while url.path.count > 1 {
            if FileManager.default.fileExists(atPath: url.appendingPathComponent(".git").path) { return url.lastPathComponent }
            url.deleteLastPathComponent()
        }
        return nil
    }

    private static func text(_ size: Int, _ fill: (UnsafeMutablePointer<CChar>, Int) -> Bool) -> String {
        var buffer = [CChar](repeating: 0, count: size)
        return fill(&buffer, size) ? String(cString: buffer) : ""
    }
}

struct MinuteTotals {
    private var minute = 0
    private var readings: [HardwareReading] = []

    mutating func add(_ r: HardwareReading) -> String? {
        let now = Int(r.at.timeIntervalSince1970) / 60 * 60
        defer {
            minute = now
            readings.append(r)
        }
        guard now != minute, !readings.isEmpty else { return nil }
        defer { readings.removeAll() }
        return encode()
    }

    private func encode() -> String? {
        let seconds = readings.reduce(0) { $0 + $1.seconds }
        func mean(_ value: (HardwareReading) -> Double?) -> Any {
            let known = readings.compactMap { r in value(r).map { ($0, r.seconds) } }
            let weight = known.reduce(0) { $0 + $1.1 }
            return weight > 0 ? known.reduce(0) { $0 + $1.0 * $1.1 } / weight : NSNull()
        }
        var apps: [String: AppLoad] = [:]
        for a in readings.flatMap(\.apps) {
            var sum = apps[a.name] ?? AppLoad(name: a.name)
            sum.gpuJoules += a.gpuJoules
            sum.cpuJoules += a.cpuJoules
            sum.written += a.written
            sum.memory = max(sum.memory, a.memory)
            apps[a.name] = sum
        }
        let heavy = Set(apps.values.sorted { $0.memory > $1.memory }.prefix(8).map(\.name))
        let kept = apps.values.filter { $0.joules >= 0.5 || $0.written >= 1e6 || heavy.contains($0.name) }
        let row: [String: Any] = [
            "ts": minute, "secs": seconds,
            "system_w": mean(\.systemWatts), "gpu_w": mean(\.gpuWatts), "apps_w": mean(\.appWatts),
            "chip_c": mean(\.chip), "drive_c": mean(\.drive), "fan_rpm": readings.compactMap(\.fan).max() ?? NSNull(),
            "cpu_pct": mean(\.cpu), "gpu_pct": mean(\.gpu),
            "mem_used": mean(\.memoryUsed), "mem_compressed": mean(\.memoryCompressed), "swap_used": mean(\.swap),
            "read_rate": mean(\.readRate), "write_rate": mean(\.writeRate), "battery_pct": mean { $0.battery?.percent },
            "apps": kept.map { ["name": $0.name, "gpu_j": $0.gpuJoules, "cpu_j": $0.cpuJoules, "mem": $0.memory, "written": $0.written] as [String: Any] }
        ]
        return (try? JSONSerialization.data(withJSONObject: row)).map { String(decoding: $0, as: UTF8.self) }
    }
}
