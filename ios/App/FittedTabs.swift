import Foundation

/// Tabs resized to this screen, kept on disk so their size comes back after a lost connection.
@MainActor
enum FittedTabs {
    private struct Original: Codable {
        let pane: UInt64
        let columns: UInt32
        let rows: UInt32
    }

    private static let key = "fitted-tabs"
    private static var open: Set<String> = []

    private static var stored: [String: Original] {
        get {
            UserDefaults.standard.data(forKey: key)
                .flatMap { try? JSONDecoder().decode([String: Original].self, from: $0) } ?? [:]
        }
        set { UserDefaults.standard.set(try? JSONEncoder().encode(newValue), forKey: key) }
    }

    private static func name(_ session: HostSession, _ tab: UInt64) -> String {
        "\(session.id.uuidString)/\(tab)"
    }

    static func fit(_ pane: PaneSummary, in session: HostSession, columns: UInt32, rows: UInt32) {
        let name = name(session, pane.tabId)
        open.insert(name)
        if pane.columns == columns, pane.rows == rows { return }
        if stored[name] == nil {
            stored[name] = Original(pane: pane.paneId, columns: pane.columns, rows: pane.rows)
        }
        session.perform {
            try $0.resize(tabId: pane.tabId, paneId: pane.paneId, columns: columns, rows: rows)
        }
    }

    static func leave(_ tab: UInt64, in session: HostSession) {
        open.remove(name(session, tab))
        restore(tab, in: session)
    }

    static func restoreOpen(in session: HostSession) {
        for tab in Set(session.panes.map(\.tabId)) where open.contains(name(session, tab)) {
            restore(tab, in: session)
        }
    }

    private static func restore(_ tab: UInt64, in session: HostSession) {
        let name = name(session, tab)
        guard session.status == .online, let original = stored[name] else { return }
        session.perform {
            try $0.resize(
                tabId: tab, paneId: original.pane, columns: original.columns, rows: original.rows)
        }
        stored[name] = nil
    }

    static func restoreAbandoned(in session: HostSession) {
        for pane in session.panes where !open.contains(name(session, pane.tabId)) {
            guard stored[name(session, pane.tabId)]?.pane == pane.paneId else { continue }
            restore(pane.tabId, in: session)
        }
    }
}
