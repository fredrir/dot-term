import CryptoKit
import Foundation
import LocalAuthentication
import NIOSSH
import Security

/// An SSH key that never leaves this device.
@MainActor
final class DeviceKey {
    static let shared = DeviceKey()

    static let proxyCommand =
        "env WEZTERM_UNIX_SOCKET=$HOME/.local/share/dot-term/localmux.sock "
        + "$HOME/.local/bin/dot-term cli --prefer-mux --no-auto-start proxy"

    private let context = LAContext()
    private var loaded: NIOSSHPrivateKey?

    func privateKey() throws -> NIOSSHPrivateKey {
        if let loaded { return loaded }
        let key = try load()
        loaded = key
        return key
    }

    func authorizedKeysLine() throws -> String {
        let key = String(openSSHPublicKey: try privateKey().publicKey)
        return "restrict,command=\"\(Self.proxyCommand)\" \(key) dot-term-ios"
    }

    #if targetEnvironment(simulator)
    private func load() throws -> NIOSSHPrivateKey {
        if let stored = try Keychain.read() {
            return NIOSSHPrivateKey(p256Key: try P256.Signing.PrivateKey(rawRepresentation: stored))
        }
        let key = P256.Signing.PrivateKey()
        try Keychain.write(key.rawRepresentation)
        return NIOSSHPrivateKey(p256Key: key)
    }
    #else
    private func load() throws -> NIOSSHPrivateKey {
        if let stored = try Keychain.read() {
            let key = try SecureEnclave.P256.Signing.PrivateKey(
                dataRepresentation: stored, authenticationContext: context)
            return NIOSSHPrivateKey(secureEnclaveP256Key: key)
        }
        var error: Unmanaged<CFError>?
        guard let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            [.privateKeyUsage, .userPresence], &error)
        else { throw error!.takeRetainedValue() }
        let key = try SecureEnclave.P256.Signing.PrivateKey(
            accessControl: access, authenticationContext: context)
        try Keychain.write(key.dataRepresentation)
        return NIOSSHPrivateKey(secureEnclaveP256Key: key)
    }
    #endif
}

private enum Keychain {
    private static var query: [CFString: Any] {
        [
            kSecClass: kSecClassGenericPassword,
            kSecAttrService: "com.fredrir.dot-term",
            kSecAttrAccount: "ssh-key",
        ]
    }

    static func read() throws -> Data? {
        var result: CFTypeRef?
        let status = SecItemCopyMatching(
            query.merging([kSecReturnData: true]) { $1 } as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess else { throw KeychainError(status: status) }
        return result as? Data
    }

    static func write(_ data: Data) throws {
        let item = query.merging([
            kSecValueData: data,
            kSecAttrAccessible: kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
        ]) { $1 }
        let status = SecItemAdd(item as CFDictionary, nil)
        guard status == errSecSuccess else { throw KeychainError(status: status) }
    }
}

struct KeychainError: LocalizedError {
    let status: OSStatus
    var errorDescription: String? { SecCopyErrorMessageString(status, nil) as String? }
}
