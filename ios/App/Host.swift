import Foundation

struct Host: Codable, Hashable, Identifiable {
    var id = UUID()
    var name = ""
    var address = ""
    var user = ""
    var port = 22

    var isComplete: Bool {
        !name.isEmpty && !address.isEmpty && !user.isEmpty && (1...65535).contains(port)
    }
}

enum HostStorage {
    private static let key = "hosts"

    static func load() -> [Host] {
        guard let json = UserDefaults.standard.string(forKey: key) else { return [] }
        return (try? JSONDecoder().decode([Host].self, from: Data(json.utf8))) ?? []
    }

    static func save(_ hosts: [Host]) {
        guard let data = try? JSONEncoder().encode(hosts) else { return }
        UserDefaults.standard.set(String(decoding: data, as: UTF8.self), forKey: key)
    }
}
