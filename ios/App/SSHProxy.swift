import Foundation
import NIOCore
import NIOSSH
import NIOTransportServices

enum SSHError: LocalizedError {
    case rejectedKey
    case changedHostKey
    case closed(String)

    var errorDescription: String? {
        switch self {
        case .rejectedKey: "Key not accepted"
        case .changedHostKey: "Host key changed"
        case .closed(let reason): reason
        }
    }
}

/// One SSH channel running the mux proxy command.
final class SSHProxy: Sendable {
    let inbound: AsyncThrowingStream<Data, Error>
    private let connection: Channel
    private let session: Channel

    private init(connection: Channel, session: Channel, inbound: AsyncThrowingStream<Data, Error>) {
        self.connection = connection
        self.session = session
        self.inbound = inbound
    }

    static func connect(to host: Host, key: NIOSSHPrivateKey) async throws -> SSHProxy {
        let failure = FirstError()
        let bootstrap = NIOTSConnectionBootstrap(group: NIOTSEventLoopGroup.singleton)
            .connectTimeout(.seconds(8))
            .channelOption(ChannelOptions.socket(.init(IPPROTO_TCP), .init(TCP_NODELAY)), value: 1)
            .channelInitializer { channel in
                channel.eventLoop.makeCompletedFuture {
                    let client = SSHClientConfiguration(
                        userAuthDelegate: KeyAuthentication(user: host.user, key: key, failure: failure),
                        serverAuthDelegate: KnownHost(id: host.id, failure: failure))
                    try channel.pipeline.syncOperations.addHandlers([
                        NIOSSHHandler(
                            role: .client(client), allocator: channel.allocator,
                            inboundChildChannelInitializer: nil),
                        ErrorRecorder(failure: failure),
                    ])
                }
            }
        let connection = try await bootstrap.connect(host: host.address, port: host.port).get()
        let (stream, continuation) = AsyncThrowingStream<Data, Error>.makeStream()
        do {
            let session = try await openSession(on: connection, output: continuation, failure: failure)
            return SSHProxy(connection: connection, session: session, inbound: stream)
        } catch {
            connection.close(promise: nil)
            throw failure.value ?? error
        }
    }

    private static func openSession(
        on connection: Channel, output: AsyncThrowingStream<Data, Error>.Continuation,
        failure: FirstError
    ) async throws -> Channel {
        let promise = connection.eventLoop.makePromise(of: Channel.self)
        connection.closeFuture.whenComplete { _ in
            promise.fail(failure.value ?? SSHError.closed("Connection closed"))
        }
        connection.pipeline.handler(type: NIOSSHHandler.self).whenComplete { result in
            switch result {
            case .failure(let error): promise.fail(error)
            case .success(let ssh):
                ssh.createChannel(promise, channelType: .session) { child, _ in
                    child.eventLoop.makeCompletedFuture {
                        try child.syncOptions?.setOption(.allowRemoteHalfClosure, value: true)
                        try child.pipeline.syncOperations.addHandler(ProxyHandler(output: output))
                    }
                }
            }
        }
        let child = try await promise.futureResult.get()
        try await child.triggerUserOutboundEvent(
            SSHChannelRequestEvent.ExecRequest(command: DeviceKey.proxyCommand, wantReply: true)
        ).get()
        return child
    }

    func send(_ data: Data) {
        session.writeAndFlush(
            SSHChannelData(type: .channel, data: .byteBuffer(ByteBuffer(bytes: data))), promise: nil)
    }

    func close() {
        connection.close(promise: nil)
    }
}

private final class FirstError: @unchecked Sendable {
    private let lock = NSLock()
    private var stored: Error?

    var value: Error? { lock.withLock { stored } }

    func record(_ error: Error) {
        lock.withLock { stored = stored ?? error }
    }
}

private final class ErrorRecorder: ChannelInboundHandler, Sendable {
    typealias InboundIn = Any
    let failure: FirstError

    init(failure: FirstError) {
        self.failure = failure
    }

    func errorCaught(context: ChannelHandlerContext, error: Error) {
        failure.record(error)
        context.close(promise: nil)
    }
}

private final class ProxyHandler: ChannelInboundHandler {
    typealias InboundIn = SSHChannelData
    private let output: AsyncThrowingStream<Data, Error>.Continuation
    private var errorText = ""

    init(output: AsyncThrowingStream<Data, Error>.Continuation) {
        self.output = output
    }

    func channelRead(context: ChannelHandlerContext, data: NIOAny) {
        let message = unwrapInboundIn(data)
        guard case .byteBuffer(let buffer) = message.data else { return }
        if message.type == .channel {
            output.yield(Data(buffer.readableBytesView))
        } else {
            errorText += String(buffer: buffer)
        }
    }

    func channelInactive(context: ChannelHandlerContext) {
        let reason = errorText.split(separator: "\n").last.map(String.init)
        output.finish(throwing: SSHError.closed(reason ?? "Connection closed"))
        context.fireChannelInactive()
    }

    func userInboundEventTriggered(context: ChannelHandlerContext, event: Any) {
        if case ChannelEvent.inputClosed = event {
            context.close(promise: nil)
        }
    }

    func errorCaught(context: ChannelHandlerContext, error: Error) {
        output.finish(throwing: error)
        context.close(promise: nil)
    }
}

private final class KeyAuthentication: NIOSSHClientUserAuthenticationDelegate {
    private let user: String
    private var key: NIOSSHPrivateKey?
    private let failure: FirstError

    init(user: String, key: NIOSSHPrivateKey, failure: FirstError) {
        self.user = user
        self.key = key
        self.failure = failure
    }

    func nextAuthenticationType(
        availableMethods: NIOSSHAvailableUserAuthenticationMethods,
        nextChallengePromise: EventLoopPromise<NIOSSHUserAuthenticationOffer?>
    ) {
        guard let key, availableMethods.contains(.publicKey) else {
            failure.record(SSHError.rejectedKey)
            nextChallengePromise.fail(SSHError.rejectedKey)
            return
        }
        self.key = nil
        nextChallengePromise.succeed(
            NIOSSHUserAuthenticationOffer(
                username: user, serviceName: "", offer: .privateKey(.init(privateKey: key))))
    }
}

/// Trusts the first key a host presents, and only that key afterwards.
private final class KnownHost: NIOSSHClientServerAuthenticationDelegate {
    private let storageKey: String
    private let failure: FirstError

    init(id: UUID, failure: FirstError) {
        storageKey = "host-key-\(id.uuidString)"
        self.failure = failure
    }

    func validateHostKey(hostKey: NIOSSHPublicKey, validationCompletePromise: EventLoopPromise<Void>) {
        let presented = String(openSSHPublicKey: hostKey)
        let defaults = UserDefaults.standard
        if let known = defaults.string(forKey: storageKey), known != presented {
            failure.record(SSHError.changedHostKey)
            validationCompletePromise.fail(SSHError.changedHostKey)
            return
        }
        defaults.set(presented, forKey: storageKey)
        validationCompletePromise.succeed(())
    }
}
