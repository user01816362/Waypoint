import AppKit
import Foundation
import SwiftUI

enum AppearancePreference: String, CaseIterable, Identifiable, Equatable, Sendable {
    case system
    case light
    case dark

    var id: String { rawValue }

    var colorScheme: ColorScheme? {
        switch self {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }

    var nsAppearance: NSAppearance? {
        switch self {
        case .system: nil
        case .light: NSAppearance(named: .aqua)
        case .dark: NSAppearance(named: .darkAqua)
        }
    }

    @MainActor
    func applyToApplication() {
        let target = nsAppearance
        NSApplication.shared.appearance = target
        for window in NSApplication.shared.windows {
            window.appearance = target
        }
    }
}
