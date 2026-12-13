import Foundation

extension ShellModel {
    func previewDiagnostics() {
        diagnosticPreview = nil
        do {
            guard let bridge else {
                statusMessage = waypointString("error.manager_unavailable")
                return
            }
            let result = try bridge.request(["type": "preview-diagnostics"])
            let data = try JSONSerialization.data(withJSONObject: result, options: [.prettyPrinted, .sortedKeys])
            diagnosticPreview = String(decoding: data, as: UTF8.self)
            statusMessage = waypointString("status.diagnostics_preview_ready")
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    @discardableResult
    func perform(_ command: [String: Any], success: String) -> Bool {
        do {
            guard let bridge else {
                statusMessage = waypointString("error.manager_unavailable")
                return false
            }
            _ = try bridge.request(command)
            statusMessage = success
            refresh()
            return true
        } catch {
            statusMessage = error.localizedDescription
            return false
        }
    }
}
