import SwiftUI

struct ModsDropOverlay: View {
    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 16)
                .fill(.ultraThinMaterial)
            RoundedRectangle(cornerRadius: 16)
                .strokeBorder(
                    Color.accentColor,
                    style: StrokeStyle(lineWidth: 2, dash: [8, 5])
                )
            VStack(spacing: 10) {
                Image(systemName: "square.and.arrow.down")
                    .font(.largeTitle)
                    .foregroundStyle(Color.accentColor)
                Text(waypointString("mods.drop_overlay_title"))
                    .font(.title3.weight(.semibold))
                Text(waypointString("mods.local_package_description"))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
            }
            .padding(24)
        }
        .padding(20)
        .allowsHitTesting(false)
    }
}
