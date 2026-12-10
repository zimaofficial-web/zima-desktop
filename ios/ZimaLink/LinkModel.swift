import Foundation
import UIKit

/// The Rust core (crates/zima-link-ios): the same Zima Link code as Zima Desktop and the Android launcher.
enum LinkCore {
    private static func take(_ p: UnsafeMutablePointer<CChar>?) -> String? {
        guard let p = p else { return nil }
        defer { zl_free(p) }
        return String(cString: p)
    }

    static func start(dataDir: String, name: String, inbox: String) -> String? { take(zl_start(dataDir, name, inbox)) }
    static func overview() -> String? { take(zl_overview()) }
    static func showCode() -> String? { take(zl_show_code()) }
    static func hideCode() -> String? { take(zl_hide_code()) }
    static func pair(_ target: String, _ code: String) -> String? { take(zl_pair(target, code)) }
    static func remove(_ id: String) -> String? { take(zl_remove(id)) }
    static func sendText(_ id: String, _ text: String) -> String? { take(zl_send_text(id, text)) }
    static func sendFiles(_ id: String, _ pathsJSON: String) -> String? { take(zl_send_files(id, pathsJSON)) }
    static func setStatus(_ json: String) -> String? { take(zl_set_status(json)) }
    static func nearbyFound(_ id: String, _ name: String, _ kind: String, _ addressesJSON: String) { zl_nearby_found(id, name, kind, addressesJSON) }
    static func nearbyLost(_ id: String) { zl_nearby_lost(id) }
    static func nextEvent(timeoutMs: UInt32) -> String? { take(zl_next_event(timeoutMs)) }

    /// `{"ok":false,"error":…}` → the error; nil when it worked.
    static func error(of json: String?) -> String? {
        guard let json = json, let data = json.data(using: .utf8),
              let o = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return "?" }
        return (o["ok"] as? Bool) == true ? nil : (o["error"] as? String ?? "?")
    }
}

struct LinkDevice: Identifiable {
    let id: String
    let name: String
    let kind: String
    let fingerprint: String
    let features: [String]
    let joinedAt: Date
}

struct NearbyDevice: Identifiable {
    let id: String
    let name: String
    let kind: String
    let paired: Bool
}

let kindLabel = ["windows": "Windows", "macos": "macOS", "linux": "Linux", "android": "Android", "ios": "iOS"]

/// Zima Link on the iPhone: starts the core, announces and finds devices with Bonjour, and turns what arrives into
/// the clipboard and files (in Files › On My iPhone › Zima Link › Zima). iOS pauses apps in the background, so
/// the phone is reachable while Zima Link is open. Pairings are kept in the app's storage and never expire.
final class LinkModel: NSObject, ObservableObject {
    static let shared = LinkModel()
    private static let service = "_zima-link._tcp."

    @Published private(set) var ready = false
    @Published private(set) var error: String?
    @Published private(set) var name = ""
    @Published private(set) var fingerprint = ""
    @Published private(set) var port = 0
    @Published private(set) var code: String?
    @Published private(set) var devices: [LinkDevice] = []
    @Published private(set) var nearby: [NearbyDevice] = []
    @Published var banner: String?

    private var myId = ""
    private var started = false
    private var published: NetService?
    private let browser = NetServiceBrowser()
    private var resolving: [NetService] = []

    static var inbox: URL {
        let docs = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        let dir = docs.appendingPathComponent("Zima", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    func start() {
        guard !started else { return }
        started = true
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("link")
        let name = UIDevice.current.name
        let inbox = LinkModel.inbox.path
        DispatchQueue.global(qos: .userInitiated).async {
            let result = LinkCore.start(dataDir: support.path, name: name, inbox: inbox)
            self.refresh()
            guard LinkCore.error(of: result) == nil,
                  let data = result?.data(using: .utf8),
                  let o = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let port = o["port"] as? Int else { return }
            var shownName = name
            if let ov = LinkCore.overview()?.data(using: .utf8),
               let j = try? JSONSerialization.jsonObject(with: ov) as? [String: Any],
               let me = j["me"] as? [String: Any] {
                self.myId = me["id"] as? String ?? ""
                shownName = me["name"] as? String ?? name
            }
            DispatchQueue.main.async {
                self.startBonjour(port: port, name: shownName)
                self.startBatteryReports()
            }
            self.eventLoop()
        }
    }

    /// Keeps the battery a paired computer sees up to date (the dock's « phone battery »).
    private func startBatteryReports() {
        UIDevice.current.isBatteryMonitoringEnabled = true
        let report: (Notification?) -> Void = { _ in
            let d = UIDevice.current
            guard d.batteryLevel >= 0 else { return }
            let charging = d.batteryState == .charging || d.batteryState == .full
            let json = "{\"battery\":\(Int((d.batteryLevel * 100).rounded())),\"charging\":\(charging)}"
            DispatchQueue.global(qos: .utility).async { _ = LinkCore.setStatus(json) }
        }
        report(nil)
        NotificationCenter.default.addObserver(forName: UIDevice.batteryLevelDidChangeNotification, object: nil, queue: .main, using: report)
        NotificationCenter.default.addObserver(forName: UIDevice.batteryStateDidChangeNotification, object: nil, queue: .main, using: report)
    }

    func refresh() {
        DispatchQueue.global(qos: .userInitiated).async {
            guard let json = LinkCore.overview(), let data = json.data(using: .utf8),
                  let o = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
            let me = o["me"] as? [String: Any]
            let devices = (o["devices"] as? [[String: Any]] ?? []).map { d in
                LinkDevice(id: d["id"] as? String ?? "", name: d["name"] as? String ?? "", kind: d["kind"] as? String ?? "",
                           fingerprint: d["fingerprint"] as? String ?? "", features: d["features"] as? [String] ?? [],
                           joinedAt: Date(timeIntervalSince1970: TimeInterval(d["joinedAt"] as? Int ?? 0)))
            }
            let nearby = (o["nearby"] as? [[String: Any]] ?? []).map { n in
                NearbyDevice(id: n["id"] as? String ?? "", name: n["name"] as? String ?? "", kind: n["kind"] as? String ?? "", paired: n["paired"] as? Bool ?? false)
            }
            DispatchQueue.main.async {
                self.ready = o["ready"] as? Bool ?? false
                self.error = o["error"] as? String
                self.name = me?["name"] as? String ?? ""
                self.fingerprint = me?["fingerprint"] as? String ?? ""
                self.port = o["port"] as? Int ?? 0
                self.code = o["code"] as? String
                self.devices = devices
                self.nearby = nearby
            }
        }
    }

    private func eventLoop() {
        while true {
            guard let json = LinkCore.nextEvent(timeoutMs: 2000), let data = json.data(using: .utf8),
                  let e = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { continue }
            refresh()
            DispatchQueue.main.async { self.handle(e) }
        }
    }

    private func nameOf(_ id: String) -> String { devices.first { $0.id == id }?.name ?? id }

    private func handle(_ e: [String: Any]) {
        switch e["type"] as? String {
        case "clipboardReceived":
            UIPasteboard.general.string = e["text"] as? String
            banner = String(format: NSLocalizedString("clipboard_from", comment: ""), nameOf(e["from"] as? String ?? ""))
        case "fileReceived":
            banner = String(format: NSLocalizedString("file_from", comment: ""), nameOf(e["from"] as? String ?? ""), e["name"] as? String ?? "")
        case "paired":
            let device = e["device"] as? [String: Any]
            banner = String(format: NSLocalizedString("paired_toast", comment: ""), device?["name"] as? String ?? "")
        default:
            break
        }
    }

    /// Runs a Link call off the main thread; `done` gets its error (nil when it worked) on the main thread.
    func run(_ job: @escaping () -> String?, done: @escaping (String?) -> Void) {
        DispatchQueue.global(qos: .userInitiated).async {
            let error = LinkCore.error(of: job())
            self.refresh()
            DispatchQueue.main.async { done(error) }
        }
    }

    /// The phone's Wi-Fi address, for "pair by address" on a computer.
    var address: String? {
        guard port > 0 else { return nil }
        var result: String?
        var ifaddr: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&ifaddr) == 0, let first = ifaddr else { return nil }
        defer { freeifaddrs(ifaddr) }
        for ptr in sequence(first: first, next: { $0.pointee.ifa_next }) {
            let ifa = ptr.pointee
            guard let sa = ifa.ifa_addr, sa.pointee.sa_family == sa_family_t(AF_INET),
                  String(cString: ifa.ifa_name).hasPrefix("en") else { continue }
            var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
            if getnameinfo(sa, socklen_t(sa.pointee.sa_len), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST) == 0 {
                result = "\(String(cString: host)):\(port)"
                break
            }
        }
        return result
    }

    // MARK: Bonjour (NetService works from iOS 13 and needs no special entitlement)

    private func startBonjour(port: Int, name: String) {
        let service = NetService(domain: "local.", type: LinkModel.service, name: myId, port: Int32(port))
        let txt: [String: Data] = ["id": myId, "name": name, "kind": "ios", "v": "1", "vmin": "1"].mapValues { Data($0.utf8) }
        service.setTXTRecord(NetService.data(fromTXTRecord: txt))
        service.publish()
        published = service
        browser.delegate = self
        browser.searchForServices(ofType: LinkModel.service, inDomain: "local.")
    }
}

extension LinkModel: NetServiceBrowserDelegate, NetServiceDelegate {
    func netServiceBrowser(_ browser: NetServiceBrowser, didFind service: NetService, moreComing: Bool) {
        guard service.name != myId else { return }
        service.delegate = self
        resolving.append(service)
        service.resolve(withTimeout: 10)
    }

    func netServiceBrowser(_ browser: NetServiceBrowser, didRemove service: NetService, moreComing: Bool) {
        let id = service.name
        DispatchQueue.global().async { LinkCore.nearbyLost(id); self.refresh() }
    }

    func netServiceDidResolveAddress(_ sender: NetService) {
        resolving.removeAll { $0 === sender }
        let txt = sender.txtRecordData().map { NetService.dictionary(fromTXTRecord: $0) } ?? [:]
        func attr(_ key: String) -> String { txt[key].flatMap { String(data: $0, encoding: .utf8) } ?? "" }
        let id = attr("id").isEmpty ? sender.name : attr("id")
        guard id != myId else { return }
        let port = sender.port
        var v4: [String] = []
        var v6: [String] = []
        for data in sender.addresses ?? [] {
            data.withUnsafeBytes { (raw: UnsafeRawBufferPointer) in
                guard let sa = raw.baseAddress?.assumingMemoryBound(to: sockaddr.self) else { return }
                var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
                guard getnameinfo(sa, socklen_t(data.count), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST) == 0 else { return }
                let h = String(cString: host)
                if sa.pointee.sa_family == sa_family_t(AF_INET) { v4.append("\(h):\(port)") }
                else if !h.lowercased().hasPrefix("fe80") { v6.append("[\(h)]:\(port)") }
            }
        }
        let addresses = v4 + v6
        guard !addresses.isEmpty,
              let json = try? JSONSerialization.data(withJSONObject: addresses),
              let list = String(data: json, encoding: .utf8) else { return }
        let name = attr("name").isEmpty ? id : attr("name")
        let kind = attr("kind")
        DispatchQueue.global().async { LinkCore.nearbyFound(id, name, kind, list); self.refresh() }
    }

    func netService(_ sender: NetService, didNotResolve errorDict: [String: NSNumber]) {
        resolving.removeAll { $0 === sender }
    }
}
