// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "Hifz",
    platforms: [.macOS(.v14)],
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
                .linkedFramework("AppKit"), .linkedFramework("Carbon"), .linkedFramework("Metal"),
                .linkedFramework("QuartzCore"), .linkedFramework("Network"), .linkedFramework("IOKit"),
                .linkedFramework("UniformTypeIdentifiers"), .linkedFramework("ApplicationServices"),
                .linkedFramework("CoreVideo"), .linkedFramework("CoreText"), .linkedFramework("ImageIO")
            ]
        ),
    ]
)
