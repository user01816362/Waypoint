import SwiftUI

enum ModVersionEditKind {
    case pin
    case ignore
}

func profileModSourceLabel(_ source: ProfileModSource) -> String {
    switch source.kind {
    case "local":
        waypointString("mods.source_local", source.originalFilename ?? "")
    case "catalog":
        waypointString("mods.source_catalog", source.catalogID ?? "")
    default:
        waypointString("mods.source_unknown")
    }
}

func formattedByteCount(_ value: UInt64) -> String {
    ByteCountFormatter.string(fromByteCount: Int64(clamping: value), countStyle: .file)
}
