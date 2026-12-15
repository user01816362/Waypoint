import Foundation

extension ShellModel {
    func previewDiagnostics() {
        diagnosticPreview = nil
        guard let bridge else {
            statusMessage = waypointString("error.manager_unavailable")
            return
        }
        Task { [weak self] in
            let result: Result<String, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    let payload = try bridge.request(["type": "preview-diagnostics"])
                    let data = try JSONSerialization.data(
                        withJSONObject: payload,
                        options: [.prettyPrinted, .sortedKeys]
                    )
                    return .success(String(decoding: data, as: UTF8.self))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            switch result {
            case .success(let preview):
                diagnosticPreview = preview
                statusMessage = waypointString("status.diagnostics_preview_ready")
            case .failure(let error):
                statusMessage = error.localizedDescription
            }
        }
    }

    func perform(_ command: [String: Any], success: String) {
        guard let bridge else {
            statusMessage = waypointString("error.manager_unavailable")
            return
        }
        guard JSONSerialization.isValidJSONObject(command),
              let encoded = try? JSONSerialization.data(withJSONObject: command) else {
            statusMessage = waypointString("error.invalid_response")
            return
        }
        Task { [weak self] in
            _ = await self?.performEncodedCommand(encoded, bridge: bridge, success: success)
        }
    }

    @discardableResult
    func performAsync(_ command: [String: Any], success: String) async -> Bool {
        guard let bridge else {
            statusMessage = waypointString("error.manager_unavailable")
            return false
        }
        guard JSONSerialization.isValidJSONObject(command),
              let encoded = try? JSONSerialization.data(withJSONObject: command) else {
            statusMessage = waypointString("error.invalid_response")
            return false
        }
        return await performEncodedCommand(encoded, bridge: bridge, success: success)
    }

    private func performEncodedCommand(_ encoded: Data, bridge: CoreBridge, success: String) async -> Bool {
        let errorMessage: String? = await Task.detached(priority: .userInitiated) {
            do {
                guard let payload = try JSONSerialization.jsonObject(with: encoded) as? [String: Any] else {
                    throw CoreBridgeError.invalidResponse
                }
                _ = try bridge.request(payload)
                return nil
            } catch {
                return error.localizedDescription
            }
        }.value

        if let errorMessage {
            statusMessage = errorMessage
            return false
        }
        statusMessage = success
        await refreshAsync()
        return true
    }
}
