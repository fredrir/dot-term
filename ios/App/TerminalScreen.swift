import SwiftUI

struct TerminalScreen: View {
    let tab: MuxTab
    @State private var isFitted = false
    @State private var showsKeys = false
    @Environment(\.dismiss) private var dismiss

    private var pane: PaneSummary? {
        tab.session.panes.first { $0.paneId == tab.pane.paneId }
    }

    private var current: MuxTab { MuxTab(session: tab.session, pane: pane ?? tab.pane) }

    var body: some View {
        TerminalContainer(session: tab.session, pane: tab.pane.paneId, isFitted: isFitted, showsKeys: $showsKeys)
            .background { Color.black.ignoresSafeArea() }
            .navigationTitle(current.title)
            .navigationSubtitle(subtitle)
            .navigationBarTitleDisplayMode(.inline)
            .toolbarBackground(.black, for: .navigationBar)
            .toolbarBackground(.visible, for: .navigationBar)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                if current.pane.panesInTab == 1 {
                    Toggle(isOn: $isFitted) {
                        ToolbarIcon("Fit to screen", systemImage: "arrow.down.right.and.arrow.up.left")
                    }
                }
                Toggle(isOn: $showsKeys) {
                    ToolbarIcon("Extra keys", systemImage: "keyboard")
                }
            }
            .onChange(of: pane == nil && tab.session.status == .online) { _, isClosed in
                if isClosed { dismiss() }
            }
            .onDisappear { FittedTabs.leave(tab.pane.tabId, in: tab.session) }
    }

    private var subtitle: String {
        switch tab.session.status {
        case .online: current.directory ?? ""
        case .idle, .connecting: "Connecting"
        case .failed(let reason): reason
        }
    }
}

private struct TerminalContainer: UIViewRepresentable {
    let session: HostSession
    let pane: UInt64
    let isFitted: Bool
    @Binding var showsKeys: Bool

    func makeUIView(context: Context) -> TerminalView {
        let view = TerminalView(session: session, pane: pane)
        view.onKeyboardDismissed = { showsKeys = false }
        return view
    }

    func updateUIView(_ view: TerminalView, context: Context) {
        view.isFitted = isFitted
        view.showsKeys = showsKeys
    }

    static func dismantleUIView(_ view: TerminalView, coordinator: ()) {
        view.stop()
    }
}
