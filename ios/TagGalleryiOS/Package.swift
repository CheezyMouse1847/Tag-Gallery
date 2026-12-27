// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "TagGalleryiOS",
    platforms: [
        .iOS(.v17),
    ],
    products: [
        .library(
            name: "TagGalleryiOS",
            targets: ["TagGalleryiOS"]
        ),
    ],
    targets: [
        .target(
            name: "TagGalleryiOS",
            resources: [.process("Resources")]
        ),
    ]
)
