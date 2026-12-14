// swift-tools-version: 6.4
import Foundation
import PackageDescription

let rustLibraryDirectory = ProcessInfo.processInfo.environment["WAYPOINT_RUST_LIB_DIR"]
    ?? "../target/aarch64-apple-darwin/release"

let package = Package(
    name: "WaypointMacShell",
    defaultLocalization: "en",
    platforms: [.macOS(.v27)],
    products: [
        .executable(name: "Waypoint", targets: ["Waypoint"]),
    ],
    targets: [
        .testTarget(
            name: "WaypointTests",
            dependencies: ["Waypoint"],
            path: "macos/Tests"
        ),
        .systemLibrary(name: "WaypointCore", path: "include"),
        .executableTarget(
            name: "Waypoint",
            dependencies: ["WaypointCore"],
            path: "macos/Sources/Waypoint",
            resources: [.process("Resources")],
            linkerSettings: [
                .unsafeFlags(["-L\(rustLibraryDirectory)"]),
                .linkedLibrary("waypoint_desktop_ffi"),
            ]
        ),
    ]
)
