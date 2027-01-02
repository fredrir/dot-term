import SwiftUI

struct TabList: View {
    @Environment(Sessions.self) private var sessions
    @State private var query = ""
    @State private var isSearching = false
    @State private var isEditingHosts = false
    @State private var path: [MuxTab] = []
    @State private var isOpening = false
    @State private var openError: String?

    var body: some View {
        NavigationStack(path: $path) {
            Group {
                if sessions.all.isEmpty {
                    ContentUnavailableView {
                        Label("No hosts", systemImage: "desktopcomputer")
                    } actions: {
                        Button("Add host") { isEditingHosts = true }
                            .buttonStyle(.glassProminent)
                    }
                } else if isSearching {
                    tabList
                        .searchable(text: $query, isPresented: $isSearching, prompt: "Search tabs")
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                } else {
                    tabList
                }
            }
            .navigationBarTitleDisplayMode(.inline)
            .navigationDestination(for: MuxTab.self) { TerminalScreen(tab: $0) }
            .toolbar {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    Button {
                        isEditingHosts = true
                    } label: {
                        ToolbarIcon("Hosts", systemImage: "desktopcomputer")
                    }
                    if !sessions.all.isEmpty {
                        Button {
                            isSearching = true
                        } label: {
                            ToolbarIcon("Search", systemImage: "magnifyingglass")
                        }
                    }
                }
                if !sessions.all.isEmpty && !isSearching {
                    ToolbarSpacer(.flexible, placement: .bottomBar)
                    ToolbarItem(placement: .bottomBar) { newPaneMenu }
                }
            }
            .sheet(isPresented: $isEditingHosts) { HostList() }
            .alert(
                openError ?? "",
                isPresented: Binding { openError != nil } set: { if !$0 { openError = nil } }
            ) {}
        }
    }

    private var newPaneMenu: some View {
        Menu {
            ForEach(sessions.all) { session in
                Button(session.host.name) { openPane(in: session) }
                    .disabled(session.status != .online)
            }
        } label: {
            ToolbarIcon("New pane", systemImage: "plus")
        }
        .menuOrder(.fixed)
        .disabled(isOpening)
    }

    private func openPane(in session: HostSession) {
        isOpening = true
        Task {
            defer { isOpening = false }
            do {
                path = [MuxTab(session: session, pane: try await session.openTab())]
            } catch {
                openError = error.message
            }
        }
    }

    private var tabList: some View {
        let groups = sessions.groups(matching: query).filter { query.isEmpty || !$0.tabs.isEmpty }
        return List {
            ForEach(groups, id: \.machine) { group in
                Section {
                    ForEach(group.tabs) { tab in
                        NavigationLink(value: tab) { TabRow(tab: tab) }
                    }
                } header: {
                    MachineHeader(
                        name: group.machine, status: status(of: group.machine), isEmpty: group.tabs.isEmpty)
                }
            }
        }
        .listStyle(.insetGrouped)
        .listSectionSpacing(.compact)
        .overlay {
            if groups.isEmpty { ContentUnavailableView.search(text: query) }
        }
    }

    private func status(of machine: String) -> HostSession.Status {
        sessions.all.first { $0.host.name == machine }?.status ?? .idle
    }
}

struct ToolbarIcon: View {
    let title: LocalizedStringKey
    let systemImage: String

    init(_ title: LocalizedStringKey, systemImage: String) {
        self.title = title
        self.systemImage = systemImage
    }

    var body: some View {
        Image(systemName: systemImage)
            .font(.system(size: 16, weight: .medium))
            .imageScale(.medium)
            .frame(width: 26, height: 36)
            .accessibilityLabel(Text(title))
    }
}

private struct MachineHeader: View {
    let name: String
    let status: HostSession.Status
    let isEmpty: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(name).font(.headline).foregroundStyle(Color.primary)
                Spacer()
                if status == .connecting {
                    ProgressView().controlSize(.small)
                } else if status == .online && isEmpty {
                    Text("No tabs").font(.footnote)
                }
            }
            if case .failed(let reason) = status {
                Text(reason).font(.footnote).foregroundStyle(.red)
            }
        }
        .textCase(nil)
        .listRowInsets(.horizontal, 0)
    }
}

private struct TabRow: View {
    let tab: MuxTab

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            ActivityIcon(activity: tab.activity)
            VStack(alignment: .leading, spacing: 3) {
                Text(tab.title).font(.body.weight(.medium)).lineLimit(2)
                if let directory = tab.directory {
                    Text(directory)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                if let preview = tab.preview {
                    Text(preview)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
        }
        .padding(.vertical, 2)
    }
}

private struct ActivityIcon: View {
    let activity: MuxTab.Activity?

    var body: some View {
        Group {
            switch activity {
            case .working:
                Image(systemName: "progress.indicator")
                    .symbolEffect(.variableColor.iterative, options: .repeat(.continuous))
                    .foregroundStyle(.tint)
                    .accessibilityLabel("Working")
            case .waiting:
                Image(systemName: "questionmark.bubble.fill").foregroundStyle(.orange).accessibilityLabel("Waiting")
            case nil:
                Image(systemName: "terminal").foregroundStyle(.secondary).accessibilityHidden(true)
            }
        }
        .frame(width: 24)
    }
}
