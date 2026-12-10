import AppKit
import Foundation
import SwiftUI

/// 单条剧本积木在列表中的不可变视图模型。
struct BlockListItem: Identifiable, Hashable, Sendable {
    let id: String
    let blockKind: String
    let indexLabel: String
    let displayTitle: String
    let primaryText: String
    let secondaryText: String
    let accentHex: String
    let avatarInitial: String
    let rawJson: String
}

/// 片段切换条中的单个片段标签项。
struct FragmentTabItem: Identifiable, Hashable, Sendable {
    let id: String
    let name: String
    let isActive: Bool
}

/// 分支选项编辑器中的单行可编辑模型（保留条件标记字段防丢失）。
struct EditableBranchOption: Identifiable, Hashable, Sendable {
    let id: UUID
    var label: String
    var targetFragmentId: String
    var visibleIfFlag: String?
    var requiredFlag: String?

    init(
        id: UUID = UUID(),
        label: String,
        targetFragmentId: String,
        visibleIfFlag: String? = nil,
        requiredFlag: String? = nil
    ) {
        self.id = id
        self.label = label
        self.targetFragmentId = targetFragmentId
        self.visibleIfFlag = visibleIfFlag
        self.requiredFlag = requiredFlag
    }
}

/// 叙事流程图中的节点卡片数据。
struct FlowNodeCard: Identifiable, Hashable, Sendable {
    var id: String { fragmentId }
    let fragmentId: String
    let name: String
    let blockCount: Int
    let x: Double
    let y: Double
}

/// 叙事流程图中的有向连线起点与终点坐标。
struct FlowEdgeSegment: Identifiable, Hashable, Sendable {
    let id: String
    let start: CGPoint
    let end: CGPoint
}

/// 素材库中单个资源卡片数据（含异步/缩略图句柄）。
struct AssetTileItem: Identifiable, @unchecked Sendable {
    var id: String { relativeUri }
    let relativeUri: String
    let fileName: String
    let kindBadge: String
    let category: AssetCategory
    let sizeLabel: String
    let thumbnail: NSImage?
}

/// 素材库分类过滤枚举。
enum AssetCategory: String, CaseIterable, Sendable {
    case all
    case bg
    case character
    case audio
}

/// 欢迎页中的历史项目与内置示例条目。
struct RecentProjectItem: Identifiable, Codable, Hashable, Sendable {
    var id: String { filePath }
    let name: String
    let filePath: String
    let lastOpenedLabel: String
}

/// 右下角五标签功能抽屉枚举。
enum StudioDrawerTab: String, CaseIterable, Sendable {
    case inspector
    case filters
    case flowMap
    case assets
    case uiSkin
}

/// 3×5 距离×站位矩阵预设点。
struct StageMatrixCell: Identifiable, Hashable, Sendable {
    let id: String
    let labelKey: String
    let xPercent: Double
    let yPercent: Double
    let scale: Double
}

/// 3×5 站位矩阵行定义。
struct StageMatrixRow: Identifiable, Hashable, Sendable {
    let id: String
    let titleKey: String
    let cells: [StageMatrixCell]
}

/// 游戏内 UI 皮肤预设与色板常量。
enum StudioPresets {
    static let skinAccentSwatches: [String] = [
        "#F25C66", "#3B82F6", "#EC4899", "#10B981", "#F59E0B", "#8B5CF6"
    ]

    static let skinBackdropPresets: [(titleKey: String, bgHex: String, textHex: String)] = [
        ("skin.bg_obsidian", "#0F121A", "#F5F7FA"),
        ("skin.bg_midnight", "#111A2E", "#EEF4FF"),
        ("skin.bg_espresso", "#1F1715", "#FAF3EB"),
        ("skin.bg_frost", "#F2F4F8", "#1A1D26")
    ]

    static let localeCycle: [String] = ["zh-CN", "en-US", "ja-JP", "de-DE"]

    static let matrixRows: [StageMatrixRow] = {
        let depths: [(id: String, key: String, y: Double, scale: Double)] = [
            ("far", "inspector.matrix.far", 52.0, 0.72),
            ("mid", "inspector.matrix.mid", 58.0, 1.00),
            ("near", "inspector.matrix.near", 64.0, 1.30)
        ]
        let columns: [(key: String, x: Double)] = [
            ("inspector.matrix.left", 15.0),
            ("inspector.matrix.mid_left", 32.0),
            ("inspector.matrix.center", 50.0),
            ("inspector.matrix.mid_right", 68.0),
            ("inspector.matrix.right", 85.0)
        ]
        return depths.map { depth in
            let cells = columns.map { col in
                StageMatrixCell(
                    id: "\(depth.id)-\(col.key)",
                    labelKey: col.key,
                    xPercent: col.x,
                    yPercent: depth.y,
                    scale: depth.scale
                )
            }
            return StageMatrixRow(id: depth.id, titleKey: depth.key, cells: cells)
        }
    }()
}
