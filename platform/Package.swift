// swift-tools-version: 6.0
import Foundation
import PackageDescription

let rustLibraryDirectory = ProcessInfo.processInfo.environment["WAYPOINT_RUST_LIB_DIR"]
    ?? "../target/aarch64-apple-darwin/release"

let package = Package(
    name: "WaypointMacShell",
    defaultLocalization: "en",
    platforms: [.macOS(.v14)],
    products: [
        .executable(name: "Waypoint", targets: ["Waypoint"]),
    ],
    targets: [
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
