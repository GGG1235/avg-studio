// swift-tools-version: 6.0
// macOS 原生工作台外壳构建清单（开启 Swift 6 严格并发安全检查，直接链接 Rust 编译出的 libavg_ffi）。

import PackageDescription

let package = Package(
    name: "StudioMac",
    platforms: [
        .macOS(.v14)
    ],
    products: [
        .executable(name: "StudioMac", targets: ["StudioMac"])
    ],
    targets: [
        .systemLibrary(
            name: "AvgFfiBridge",
            path: "Sources/AvgFfiBridge"
        ),
        .executableTarget(
            name: "StudioMac",
            dependencies: ["AvgFfiBridge"],
            path: "Sources/StudioMac",
            swiftSettings: [
                .unsafeFlags(["-strict-concurrency=complete"])
            ],
            linkerSettings: [
                .unsafeFlags([
                    "-L../../target/debug",
                    "-L../../target/release",
                    "-lavg_ffi",
                    "-Xlinker", "-rpath", "-Xlinker", "@executable_path/../../../../../target/debug",
                    "-Xlinker", "-rpath", "-Xlinker", "@executable_path/../../../../../../target/debug",
                    "-Xlinker", "-rpath", "-Xlinker", "@executable_path/../../../../../target/release",
                    "-Xlinker", "-rpath", "-Xlinker", "@executable_path/../../../../../../target/release"
                ])
            ]
        )
    ]
)
