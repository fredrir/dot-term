import SwiftUI

struct TabList: View {
    @Environment(Sessions.self) private var sessions
    @State private var query = ""
    @State private var isEditingHosts = false

    var body: some View {
        NavigationStack {
            List {
                ForEach(sessions.groups(matching: query), id: \.machine) { group in
                    Section {
                        ForEach(group.tabs) { tab in
                            NavigationLink(value: tab) { TabRow(tab: tab) }
                        }
                    } header: {
                        MachineHeader(name: group.machine, status: status(of: group.machine))
                    } footer: {
                        if case .failed(let reason) = status(of: group.machine) {
                            Text(reason).foregroundStyle(.red)
                        }
                    }
                }
            }
            .listStyle(.insetGrouped)
            .navigationTitle("Tabs")
            .navigationDestination(for: MuxTab.self) { TerminalScreen(tab: $0) }
            .searchable(text: $query)
            .toolbar {
                Button("Hosts", systemImage: "desktopcomputer") { isEditingHosts = true }
            }
            .overlay {
                if sessions.all.isEmpty {
                    ContentUnavailableView {
                        Label("No hosts", systemImage: "desktopcomputer")
                    } actions: {
                        Button("Add host") { isEditingHosts = true }
                            .buttonStyle(.glassProminent)
                    }
                }
            }
            .sheet(isPresented: $isEditingHosts) { HostList() }
        }
    }

    private func status(of machine: String) -> HostSession.Status {
        sessions.all.first { $0.host.name == machine }?.status ?? .idle
    }
}

private struct MachineHeader: View {
    let name: String
    let status: HostSession.Status

    var body: some View {
        HStack(spacing: 8) {
            Text(name).font(.headline).foregroundStyle(.primary)
            Spacer()
            if status == .connecting { ProgressView().controlSize(.small) }
        }
        .textCase(nil)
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
                    Text(directory).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                }
                if let preview = tab.preview {
                    Text(preview)
                        .font(.caption.monospaced())
                        .foregroundStyle(.tertiary)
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
                Image(systemName: "sparkle").foregroundStyle(.orange).accessibilityLabel("Waiting")
            case nil:
                Image(systemName: "terminal").foregroundStyle(.secondary).accessibilityHidden(true)
            }
        }
        .frame(width: 24)
    }
}
