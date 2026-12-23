// swift-tools-version: 6.0
import PackageDescription
let package = Package(
    name: "AIMon",
    platforms: [.macOS(.v14)],
    targets: [
        .target(name: "Sensors", path: "Sources/Sensors", linkerSettings: [
            .linkedFramework("IOKit"), .linkedFramework("CoreFoundation"), .linkedLibrary("IOReport")
        ]),
        .executableTarget(name: "AIMon", dependencies: ["Sensors"], path: "Sources/AIMon", swiftSettings: [.swiftLanguageMode(.v5)])
    ]
)
