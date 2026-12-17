// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "Hifz",
    platforms: [.macOS(.v14), .iOS(.v16)],
    dependencies: [
        .package(url: "https://github.com/yazinsai/tilawa.git", exact: "2.5.1")
    ],
    targets: [
        .systemLibrary(name: "HifzCore"),
        .target(name: "HifzAudio", dependencies: [.product(name: "Tilawa", package: "tilawa")]),
        .executableTarget(name: "RecitationCheck", dependencies: ["HifzAudio", .product(name: "Tilawa", package: "tilawa")]),
        .executableTarget(
            name: "Hifz",
            dependencies: ["HifzCore", "HifzAudio", .product(name: "Tilawa", package: "tilawa")],
            linkerSettings: [
                .linkedLibrary("hifz_macos"), .linkedLibrary("iconv"),
                .linkedFramework("AppKit", .when(platforms: [.macOS])),
                .linkedFramework("Carbon", .when(platforms: [.macOS])),
                .linkedFramework("IOKit", .when(platforms: [.macOS])),
                .linkedFramework("ApplicationServices", .when(platforms: [.macOS])),
                .linkedFramework("UIKit", .when(platforms: [.iOS])),
                .linkedFramework("PhotosUI", .when(platforms: [.iOS])),
                .linkedFramework("Metal"), .linkedFramework("QuartzCore"),
                .linkedFramework("Network"), .linkedFramework("UniformTypeIdentifiers"),
                .linkedFramework("CoreVideo"), .linkedFramework("CoreText"), .linkedFramework("ImageIO")
            ]
        ),
    ]
)
