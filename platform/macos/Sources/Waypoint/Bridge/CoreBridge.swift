import Foundation
import WaypointCore

final class CoreBridge: @unchecked Sendable {
    private let handle: OpaquePointer
    let updateStagingDirectory: URL

    init() throws {
        guard waypoint_core_abi_version() == 6 else {
            throw CoreBridgeError.versionMismatch
        }
        let appSupport = try FileManager.default.url(
            for: .applicationSupportDirectory,
            in: .userDomainMask,
            appropriateFor: nil,
            create: true
        )
        let dataDirectory = appSupport.appendingPathComponent("Waypoint", isDirectory: true)
        try FileManager.default.createDirectory(
            at: dataDirectory,
            withIntermediateDirectories: true
        )
        let bytes = Array(dataDirectory.path.utf8)
        guard let created = bytes.withUnsafeBufferPointer({ buffer in
            waypoint_core_create(buffer.baseAddress, buffer.count)
        }) else {
            throw CoreBridgeError.unavailable
        }
        updateStagingDirectory = dataDirectory
            .resolvingSymlinksInPath()
            .appendingPathComponent("updates", isDirectory: true)
            .standardizedFileURL
        handle = created
    }

    deinit {
        waypoint_core_destroy(handle)
    }

    func request(_ command: [String: Any]) throws -> Any {
        let request: [String: Any] = [
            "schema_version": 6,
            "request_id": UUID().uuidString,
            "command": command,
        ]
        guard JSONSerialization.isValidJSONObject(request) else {
            throw CoreBridgeError.invalidResponse
        }
        let data = try JSONSerialization.data(withJSONObject: request)
        let buffer = data.withUnsafeBytes { bytes in
            waypoint_core_dispatch(
                handle,
                bytes.bindMemory(to: UInt8.self).baseAddress,
                bytes.count
            )
        }
        defer { waypoint_core_buffer_free(buffer) }
        guard let responseBytes = buffer.data, buffer.length > 0 else {
            throw CoreBridgeError.invalidResponse
        }
        let responseData = Data(bytes: responseBytes, count: buffer.length)
        guard
            let response = try JSONSerialization.jsonObject(with: responseData) as? [String: Any],
            let succeeded = response["success"] as? Bool
        else {
            throw CoreBridgeError.invalidResponse
        }
        if succeeded, let result = response["result"] {
            return result
        }
        let error = response["error"] as? [String: Any]
        let code = error?["code"] as? String ?? "operation_failed"
        let key = "manager.error.\(code)"
        let text = waypointString(key)
        throw CoreBridgeError.requestFailed(text == key ? waypointString("error.request_failed") : text)
    }

}
