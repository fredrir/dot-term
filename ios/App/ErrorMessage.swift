import Foundation
import LocalAuthentication
import NIOCore
import Network

extension Error {
    /// Library errors without a description of their own get a generic system text.
    var message: String {
        let error: any Error = self
        switch error {
        case let error as LocalizedError where error.errorDescription != nil:
            return error.errorDescription ?? ""
        case ChannelError.connectTimeout:
            return "Unreachable"
        case NWError.posix(let code):
            return String(cString: strerror(code.rawValue))
        case NWError.dns:
            return "Address not found"
        case is LAError:
            return error.localizedDescription
        default:
            return type(of: error) is NSError.Type ? error.localizedDescription : String(describing: error)
        }
    }
}
