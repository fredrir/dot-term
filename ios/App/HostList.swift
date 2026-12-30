import SwiftUI

struct HostList: View {
    @Environment(Sessions.self) private var sessions
    @Environment(\.dismiss) private var dismiss
    @State private var editing: Host?
    @State private var keyError: String?
    @State private var hasCopied = false

    var body: some View {
        NavigationStack {
            List {
                Section {
                    ForEach(sessions.hosts) { host in
                        Button { editing = host } label: {
                            LabeledContent(host.name, value: "\(host.user)@\(host.address)")
                        }
                        .tint(.primary)
                    }
                    .onDelete(perform: sessions.remove)
                    Button("Add host", systemImage: "plus") { editing = Host() }
                }
                Section {
                    Button(action: copyKey) {
                        Label(
                            hasCopied ? "Copied" : "Copy authorized_keys line",
                            systemImage: hasCopied ? "checkmark" : "key")
                    }
                } footer: {
                    if let keyError { Text(keyError).foregroundStyle(.red) }
                }
            }
            .navigationTitle("Hosts")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Done", systemImage: "checkmark") { dismiss() } }
            .sheet(item: $editing) { HostEditor(host: $0) }
        }
    }

    private func copyKey() {
        do {
            UIPasteboard.general.string = try DeviceKey.shared.authorizedKeysLine()
            hasCopied = true
            keyError = nil
        } catch {
            keyError = error.message
        }
    }
}

private struct HostEditor: View {
    @Environment(Sessions.self) private var sessions
    @Environment(\.dismiss) private var dismiss
    @State var host: Host

    var body: some View {
        NavigationStack {
            Form {
                TextField("Name", text: $host.name)
                TextField("Address", text: $host.address).keyboardType(.URL)
                TextField("User", text: $host.user)
                TextField("Port", value: $host.port, format: .number.grouping(.never))
                    .keyboardType(.numberPad)
            }
            .autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .navigationTitle("Host")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", systemImage: "xmark") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save", systemImage: "checkmark") {
                        sessions.save(host)
                        dismiss()
                    }
                    .disabled(!host.isComplete)
                }
            }
        }
        .presentationDetents([.medium])
    }
}
