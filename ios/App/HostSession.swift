import Foundation
import Observation
import UIKit

private struct OpenTabError: LocalizedError {
    let errorDescription: String?
}

/// The live connection to one host's mux.
@MainActor
@Observable
final class HostSession: Identifiable {
    enum Status: Equatable {
        case idle
        case connecting
        case online
        case failed(String)
    }

    let host: Host
    private(set) var status = Status.idle
    private(set) var panes: [PaneSummary] = []
    private(set) var previews: [UInt64: String] = [:]

    @ObservationIgnored private(set) var client = MuxClient(device: UIDevice.current.name)
    @ObservationIgnored private var proxy: SSHProxy?
    @ObservationIgnored private var task: Task<Void, Never>?
    @ObservationIgnored private var previewTask: Task<Void, Never>?
    @ObservationIgnored private var observers: [UInt64: () -> Void] = [:]
    @ObservationIgnored private var opening: CheckedContinuation<PaneSummary, Error>?
    @ObservationIgnored private var openedPane: UInt64?

    nonisolated var id: UUID { host.id }

    init(host: Host) {
        self.host = host
    }

    func connect() {
        guard task == nil else {
            observers.values.forEach { $0() }
            return
        }
        task = Task {
            var delay = Duration.seconds(1)
            while !Task.isCancelled {
                let wasOnline = await run()
                delay = wasOnline ? .seconds(1) : min(delay * 2, .seconds(30))
                try? await Task.sleep(for: delay)
            }
        }
    }

    func disconnect() {
        task?.cancel()
        task = nil
        proxy?.close()
        proxy = nil
        status = .idle
    }

    private func run() async -> Bool {
        if case .failed = status {} else { status = .connecting }
        var wasOnline = false
        do {
            let proxy = try await SSHProxy.connect(to: host, key: DeviceKey.shared.privateKey())
            defer { proxy.close() }
            try Task.checkCancellation()
            self.proxy = proxy
            client = MuxClient(device: UIDevice.current.name)
            try client.start()
            flush()
            for try await data in proxy.inbound {
                for event in try client.receive(bytes: data) {
                    if case .ready = event { wasOnline = true }
                    handle(event)
                }
                flush()
            }
        } catch {
            if !Task.isCancelled { status = .failed(error.message) }
        }
        proxy = nil
        finishOpening(.failure(OpenTabError(errorDescription: "Connection closed")))
        return wasOnline
    }

    func openTab() async throws -> PaneSummary {
        let window = panes.filter { !$0.isHidden }.map(\.windowId).min()
        return try await withCheckedThrowingContinuation { continuation in
            finishOpening(.failure(CancellationError()))
            opening = continuation
            perform { try $0.openTab(windowId: window) }
        }
    }

    private func finishOpening(_ result: Result<PaneSummary, Error>) {
        opening?.resume(with: result)
        opening = nil
        openedPane = nil
    }

    private func handle(_ event: MuxEvent) {
        switch event {
        case .ready:
            status = .online
        case .incompatible(let server, let app):
            status = .failed("Mux protocol \(server), app \(app)")
            proxy?.close()
        case .panes(let panes):
            self.panes = panes
            FittedTabs.restoreAbandoned(in: self)
            for pane in panes { try? client.refresh(paneId: pane.paneId) }
            observers.values.forEach { $0() }
            if let openedPane {
                let pane = panes.first { $0.paneId == openedPane }
                finishOpening(
                    pane.map(Result.success) ?? .failure(OpenTabError(errorDescription: "Shell exited")))
            }
        case .tabOpened(let pane):
            openedPane = pane
            try? client.listPanes()
        case .openTabFailed(let reason):
            finishOpening(.failure(OpenTabError(errorDescription: reason)))
        case .panesChanged:
            try? client.listPanes()
        case .paneUpdated(let pane):
            observers[pane]?()
            schedulePreviews()
        case .paneClosed(let pane):
            panes.removeAll { $0.paneId == pane }
            previews[pane] = nil
        case .clipboard(let text):
            UIPasteboard.general.string = text
        case .clipboardQuery(let pane, let primary):
            let isShown = observers[pane] != nil && UIApplication.shared.applicationState == .active
            try? client.answerClipboard(
                paneId: pane, primary: primary, text: isShown ? UIPasteboard.general.string : nil)
        case .bell, .failed:
            break
        }
    }

    private func schedulePreviews() {
        guard previewTask == nil else { return }
        previewTask = Task {
            try? await Task.sleep(for: .milliseconds(500))
            for pane in panes {
                let line = client.preview(paneId: pane.paneId)
                if previews[pane.paneId] != line { previews[pane.paneId] = line }
            }
            previewTask = nil
        }
    }

    func observe(_ pane: UInt64, _ update: (() -> Void)?) {
        observers[pane] = update
    }

    func perform(_ action: (MuxClient) throws -> Void) {
        try? action(client)
        flush()
    }

    func flush() {
        let data = client.takeOutbound()
        if !data.isEmpty { proxy?.send(data) }
    }
}
