import SwiftUI
import UniformTypeIdentifiers

enum ProfileEditMode: Equatable {
    case create
    case rename
    case duplicate

    var title: String {
        switch self {
        case .create: waypointString("profile.create_title")
        case .rename: waypointString("profile.rename_title")
        case .duplicate: waypointString("profile.duplicate_title")
        }
    }

    var actionTitle: String {
        switch self {
        case .create: waypointString("action.create")
        case .rename: waypointString("action.save")
        case .duplicate: waypointString("action.duplicate")
        }
    }

    var message: String {
        switch self {
        case .create: waypointString("profile.create_description")
        case .rename: waypointString("profile.rename_description")
        case .duplicate: waypointString("profile.duplicate_description")
        }
    }
}

struct TextExportDocument: FileDocument {
    static let readableContentTypes: [UTType] = [.json]
    var text: String

    init(text: String) {
        self.text = text
    }

    init(configuration: ReadConfiguration) throws {
        guard let data = configuration.file.regularFileContents,
              let decoded = String(data: data, encoding: .utf8) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        text = decoded
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: Data(text.utf8))
    }
}
