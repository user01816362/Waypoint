import SwiftUI

struct PageScaffold<Content: View>: View {
    let title: String
    let subtitle: String
    let content: Content
    @State private var isCompactWidth = false

    init(title: String, subtitle: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.subtitle = subtitle
        self.content = content()
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                VStack(alignment: .leading, spacing: 5) {
                    Text(title).font(.largeTitle.weight(.bold))
                    Text(subtitle).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                content
            }
            .frame(maxWidth: 920, alignment: .leading)
            .padding(.horizontal, isCompactWidth ? 16 : 32)
            .padding(.vertical, 26)
            .frame(maxWidth: .infinity, alignment: .topLeading)
        }
        .onGeometryChange(for: Bool.self) { proxy in
            proxy.size.width < 640
        } action: { compact in
            isCompactWidth = compact
        }
    }
}
