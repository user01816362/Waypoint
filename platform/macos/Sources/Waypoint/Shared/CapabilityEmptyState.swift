import SwiftUI

private struct CapabilityEmptyState: View {
    let title: String
    let description: String
    let symbol: String

    var body: some View {
        ContentUnavailableView {
            Label(title, systemImage: symbol)
        } description: {
            Text(description)
        }
        .frame(maxWidth: 720, alignment: .leading)
    }
}
