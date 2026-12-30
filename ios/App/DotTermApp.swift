import SwiftUI

@main
struct DotTermApp: App {
    @Environment(\.scenePhase) private var scenePhase
    @State private var sessions = Sessions()

    var body: some Scene {
        WindowGroup {
            TabList()
                .environment(sessions)
        }
        .onChange(of: scenePhase, initial: true) { _, phase in
            switch phase {
            case .active: sessions.connect()
            case .background: sessions.suspend()
            default: break
            }
        }
    }
}
