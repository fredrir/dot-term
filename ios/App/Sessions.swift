import Foundation
import Observation
import UIKit

struct MuxTab: Identifiable, Hashable {
    let session: HostSession
    let pane: PaneSummary

    var id: String { "\(session.id.uuidString)/\(pane.paneId)" }

    static func == (a: MuxTab, b: MuxTab) -> Bool { a.id == b.id }
    func hash(into hasher: inout Hasher) { hasher.combine(id) }
}

/// Every host's tabs as one list.
@MainActor
@Observable
final class Sessions {
    private(set) var all: [HostSession]

    init() {
        all = HostStorage.load().map(HostSession.init)
    }

    var hosts: [Host] { all.map(\.host) }

    func connect() { all.forEach { $0.connect() } }

    func suspend() {
        let application = UIApplication.shared
        let assertion = application.beginBackgroundTask()
        all.forEach(FittedTabs.restoreOpen)
        Task {
            try? await Task.sleep(for: .milliseconds(500))
            if application.applicationState == .background { all.forEach { $0.disconnect() } }
            application.endBackgroundTask(assertion)
        }
    }

    func save(_ host: Host) {
        if let index = all.firstIndex(where: { $0.id == host.id }) {
            guard all[index].host != host else { return }
            all[index].disconnect()
            all[index] = HostSession(host: host)
        } else {
            all.append(HostSession(host: host))
        }
        HostStorage.save(hosts)
        connect()
    }

    func remove(at offsets: IndexSet) {
        offsets.forEach { all[$0].disconnect() }
        all.remove(atOffsets: offsets)
        HostStorage.save(hosts)
    }

    /// Tabs grouped by the machine their shell runs on.
    func groups(matching query: String) -> [(machine: String, tabs: [MuxTab])] {
        let online = Set(all.filter { $0.status == .online }.map(\.host.name))
        var groups = Dictionary(uniqueKeysWithValues: hosts.map { ($0.name, [MuxTab]()) })
        for session in all where session.status == .online {
            for pane in session.panes where Self.isListed(pane, online: online) {
                let tab = MuxTab(session: session, pane: pane)
                guard query.isEmpty || tab.matches(query) else { continue }
                let machine = tab.machine.flatMap { groups[$0] == nil ? nil : $0 }
                groups[machine ?? session.host.name, default: []].append(tab)
            }
        }
        return hosts.map { ($0.name, groups[$0.name] ?? []) }
    }

    /// A shell opened from another host also has a hidden tab here; that host lists it while online.
    private static func isListed(_ pane: PaneSummary, online: Set<String>) -> Bool {
        let backing = "__backing:"
        if pane.workspace.hasPrefix(backing) {
            return !online.contains(String(pane.workspace.dropFirst(backing.count)))
        }
        return !pane.isHidden
    }
}

extension PaneSummary {
    var isHidden: Bool { workspace.hasPrefix("__") }
}

extension MuxTab {
    enum Activity {
        case working
        case waiting
    }

    private var rawTitle: String { pane.tabTitle.isEmpty ? pane.title : pane.tabTitle }

    /// Coding agents put a status glyph in front of the title.
    var activity: Activity? {
        guard let first = rawTitle.unicodeScalars.first else { return nil }
        switch first.value {
        case 0x25D0...0x25D3, 0x2801...0x28FF: return .working
        case 0x2733: return .waiting
        default: return nil
        }
    }

    var title: String {
        let title = activity == nil ? rawTitle : String(rawTitle.dropFirst())
        let trimmed = title.trimmingCharacters(in: .whitespaces)
        return trimmed.isEmpty ? "Shell" : trimmed
    }

    private var url: URL? { pane.directory.flatMap(URL.init(string:)) }

    var machine: String? {
        url?.host()?.split(separator: ".").first.map(String.init)
    }

    var directory: String? {
        guard let parts = url?.pathComponents.filter({ $0 != "/" }) else { return nil }
        let isHome = parts.count >= 2 && ["home", "Users"].contains(parts[0])
        let relative = isHome ? ["~"] + parts.dropFirst(2) : parts
        return relative.count > 3 ? "…/" + relative.suffix(2).joined(separator: "/")
            : relative.joined(separator: "/")
    }

    @MainActor var preview: String? { session.previews[pane.paneId] }

    func matches(_ query: String) -> Bool {
        [title, directory ?? "", machine ?? ""].contains { $0.localizedCaseInsensitiveContains(query) }
    }
}
