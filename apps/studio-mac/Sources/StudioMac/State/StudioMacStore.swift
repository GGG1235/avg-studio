import AppKit
import AvgFfiBridge
import Foundation
import ImageIO
import Observation

/// macOS 原生工作台全局状态仓库（严格隔离在 `@MainActor`，与 Rust `avg-studio-core` 单向 CQRS 同步）。
@MainActor
@Observable
final class StudioMacStore {
    private var handle: OpaquePointer?

    // MARK: - 界面全局状态与外观
    private(set) var localeRevision: UInt64 = 0
    private(set) var activeLocale: String = "zh-CN"
    private(set) var revision: UInt64 = 1
    private(set) var undoCount: Int = 0
    private(set) var redoCount: Int = 0
    private(set) var statusBanner: String = ""

    var isDarkMode: Bool = true
    var isWelcomeOpen: Bool = true
    var activeTab: StudioDrawerTab = .inspector
    var isFlowFullscreen: Bool = false

    var palette: StudioPalette { StudioPalette(isDark: isDarkMode) }

    // MARK: - 工程、章节与片段状态
    private(set) var currentProjectFilePath: String?
    private(set) var currentChapterId: String = "ch-01"
    private(set) var currentFragmentId: String = "frag-main"
    private(set) var fragments: [FragmentTabItem] = []
    private(set) var recentProjects: [RecentProjectItem] = []

    // MARK: - 积木编排流与搜索
    private var allFragmentBlocks: [BlockListItem] = []
    private(set) var blocks: [BlockListItem] = []
    var blockSearchQuery: String = "" {
        didSet { applyBlockSearchFilter() }
    }
    var selectedBlockId: String? {
        didSet { syncSelectionToInspector() }
    }

    // MARK: - 智能检查器与多语言剧本译文
    private(set) var speakerSuggestions: [String] = []
    private(set) var onstageCharactersSummary: String = "-"
    private var scriptTranslations: [String: [String: String]] = [:]
    private(set) var scriptLocaleOptions: [String] = ["default", "en-US", "ja-JP", "de-DE"]
    var scriptEditLocale: String = "default" {
        didSet {
            guard !isReloading else { return }
            let trimmed = scriptEditLocale.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty && !scriptLocaleOptions.contains(trimmed) {
                scriptLocaleOptions.append(trimmed)
            }
            reloadFromCoreSnapshot()
        }
    }

    var editPrimaryText: String = ""
    var editSecondaryText: String = ""
    var editableBranchOptions: [EditableBranchOption] = []

    var selectedBlock: BlockListItem? {
        guard let targetId = selectedBlockId else { return nil }
        return blocks.first(where: { $0.id == targetId }) ?? allFragmentBlocks.first(where: { $0.id == targetId })
    }

    var isBranchSelected: Bool {
        selectedBlock?.blockKind == "branch"
    }

    // MARK: - 镜头滤镜实时滑块
    var filterZoom: Double = 1.0
    var filterVignette: Double = 0.0
    var filterBloom: Double = 0.0
    var filterSaturation: Double = 1.0
    var filterTemperature: Double = 0.0

    // MARK: - 叙事流程图状态
    private(set) var flowNodes: [FlowNodeCard] = []
    private(set) var flowEdges: [FlowEdgeSegment] = []
    private(set) var flowGraphDiagnostics: [String] = []
    var flowZoom: Double = 1.0
    var flowOffset: CGSize = .zero

    // MARK: - 素材库
    private var allAssetTiles: [AssetTileItem] = []
    private(set) var filteredAssetTiles: [AssetTileItem] = []
    var assetCategoryFilter: AssetCategory = .all {
        didSet { applyAssetCategoryFilter() }
    }

    // MARK: - 游戏内 UI 皮肤自定义
    var skinAccentHex: String = "#F25C66"
    var skinBgHex: String = "#0F121A"
    var skinTextHex: String = "#F5F7FA"
    var skinOpacity: Double = 0.86
    var skinRadius: Double = 14.0

    // MARK: - 外部热重载监听防抖
    private var fileWatcherSource: DispatchSourceFileSystemObject?
    private var fileWatcherFd: Int32 = -1
    private var lastSelfSaveDate: Date = .distantPast
    private var lastExternalReloadDate: Date = .distantPast
    private var isReloading: Bool = false

    init() {
        self.handle = avg_studio_create()
        reloadFromCoreSnapshot()
        loadRecentProjectsList()
    }

    func shutdown() {
        stopWatchingCurrentProject()
        if let active = handle {
            avg_studio_detach_viewport(active)
            avg_studio_destroy(active)
            handle = nil
        }
    }

    // MARK: - i18n 本地化查询与热切换
    func t(_ key: String) -> String {
        _ = localeRevision
        guard let active = handle else { return key }
        return key.withCString { cKey in
            consumeRustString(avg_studio_translate(active, cKey))
        }
    }

    var windowTitle: String {
        "\(t("app.title")) — \(t("app.subtitle"))"
    }

    var statusText: String {
        if !statusBanner.isEmpty {
            return "\(statusBanner) | \(activeLocale) | v\(revision)"
        }
        return "\(activeLocale) | v\(revision) | Undo: \(undoCount) | Redo: \(redoCount)"
    }

    var blockCountLabel: String {
        "\(blocks.count) \(t("panel.blocks.count_suffix"))"
    }

    var inspectorTextFieldLabel: String {
        let loc = effectiveScriptTranslationLocale()
        if let loc {
            return "\(t("inspector.field.text")) [\(loc)]"
        }
        return t("inspector.field.text")
    }

    var assetCatAllLabel: String { "\(t("assets.cat_all")) (\(allAssetTiles.count))" }
    var assetCatBgLabel: String { "\(t("assets.cat_bg")) (\(allAssetTiles.filter { $0.category == .bg }.count))" }
    var assetCatCharacterLabel: String { "\(t("assets.cat_character")) (\(allAssetTiles.filter { $0.category == .character }.count))" }
    var assetCatAudioLabel: String { "\(t("assets.cat_audio")) (\(allAssetTiles.filter { $0.category == .audio }.count))" }

    func switchLocale(_ code: String) {
        let normalized = code.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !normalized.isEmpty else { return }
        activeLocale = normalized
        _ = dispatchCommandObject(["cmd": "set_locale", "locale": normalized], reload: true)
        localeRevision &+= 1
        statusBanner = ""
    }

    func toggleLocale() {
        let currentIdx = StudioPresets.localeCycle.firstIndex(of: activeLocale) ?? 0
        let nextIdx = (currentIdx + 1) % StudioPresets.localeCycle.count
        switchLocale(StudioPresets.localeCycle[nextIdx])
    }

    func toggleAppearance() {
        isDarkMode.toggle()
    }

    // MARK: - 原生 CAMetalLayer 视口挂载
    func attachMacOSViewport(_ view: NSView) {
        guard let active = handle else { return }
        let rawPtr = Unmanaged.passUnretained(view).toOpaque()
        let scale = view.window?.backingScaleFactor ?? 2.0
        let width = UInt32(max(1.0, view.bounds.width * scale))
        let height = UInt32(max(1.0, view.bounds.height * scale))
        _ = avg_studio_attach_macos_viewport(active, rawPtr, width, height)
        _ = avg_studio_render_viewport(active)
    }

    func resizeMacOSViewport(width: UInt32, height: UInt32) {
        guard let active = handle else { return }
        avg_studio_resize_viewport(active, max(1, width), max(1, height))
        _ = avg_studio_render_viewport(active)
    }

    func renderViewport() {
        guard let active = handle else { return }
        _ = avg_studio_render_viewport(active)
    }

    // MARK: - 欢迎页与工程生命周期
    func returnToWelcome() {
        isWelcomeOpen = true
        loadRecentProjectsList()
    }

    func createNewBlankProject() {
        stopWatchingCurrentProject()
        currentProjectFilePath = nil
        currentFragmentId = "frag-main"
        statusBanner = ""
        _ = dispatchCommandObject(
            ["cmd": "create_blank_project", "project_id": "proj-new", "project_name": "New Project"],
            reload: true
        )
        isWelcomeOpen = false
    }

    func openProjectFromDisk(_ path: String) {
        guard FileManager.default.fileExists(atPath: path) else { return }
        currentProjectFilePath = path
        currentFragmentId = "frag-main"
        statusBanner = ""
        _ = dispatchCommandObject(["cmd": "open_project_file", "path": path], reload: true)
        isWelcomeOpen = false
        recordRecentProject(path: path)
        startWatchingCurrentProject(path: path)
    }

    func openProjectPanel() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowedContentTypes = [.json]
        if panel.runModal() == .OK, let url = panel.url {
            openProjectFromDisk(url.path)
        }
    }

    func saveProject() {
        if let path = currentProjectFilePath, !path.isEmpty {
            saveProjectToDisk(path)
        } else {
            saveProjectAsPanel()
        }
    }

    func saveProjectAsPanel() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "project.json"
        if panel.runModal() == .OK, let url = panel.url {
            saveProjectToDisk(url.path)
        }
    }

    private func saveProjectToDisk(_ path: String) {
        lastSelfSaveDate = Date()
        currentProjectFilePath = path
        _ = dispatchCommandObject(["cmd": "save_project_file", "path": path], reload: false)
        recordRecentProject(path: path)
        startWatchingCurrentProject(path: path)
    }

    func exportStandalonePanel(target: String) {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        if panel.runModal() == .OK, let url = panel.url {
            _ = dispatchCommandObject(
                ["cmd": "export_standalone_package", "output_dir": url.path, "target": target],
                reload: false
            )
            statusBanner = url.path
        }
    }

    // MARK: - 片段管理与积木增删改查
    func selectFragment(_ fragmentId: String) {
        guard !fragmentId.isEmpty else { return }
        currentFragmentId = fragmentId
        selectedBlockId = nil
        reloadFromCoreSnapshot()
    }

    func createNewFragment() {
        let name = String(format: "route_%02d", fragments.count + 1)
        let prevIds = Set(fragments.map(\.id))
        _ = dispatchCommandObject(
            ["cmd": "create_fragment", "chapter_id": currentChapterId, "name": name],
            reload: true
        )
        if let created = fragments.first(where: { !prevIds.contains($0.id) }) {
            selectFragment(created.id)
        } else if let byName = fragments.last(where: { $0.name == name }) {
            selectFragment(byName.id)
        }
    }

    func insertStandardBlock(_ kind: String) {
        let blockId = "blk-\(kind)-\(revision + 1)"
        var blockObj: [String: Any] = ["type": kind, "id": blockId]
        switch kind {
        case "dialogue":
            blockObj["speaker"] = speakerSuggestions.first ?? "Makoto"
            blockObj["text"] = "..."
        case "narration", "floatingText":
            blockObj["text"] = "..."
        case "scene":
            blockObj["scene_id"] = "classroom"
            blockObj["background_uri"] = "assets/bg/classroom.webp"
            blockObj["transition_ms"] = 500
        case "characterStage":
            blockObj["character_id"] = "makoto"
            blockObj["portrait_uri"] = "assets/characters/makoto.webp"
            blockObj["x_percent"] = 50.0
            blockObj["y_percent"] = 58.0
            blockObj["scale"] = 1.0
        case "branch":
            let fallbackTarget = fragments.first?.id ?? currentFragmentId
            blockObj["options"] = [
                ["label": "Option A", "target_fragment_id": fallbackTarget],
                ["label": "Option B", "target_fragment_id": fallbackTarget]
            ]
        case "if":
            blockObj["variable_key"] = "affection"
            blockObj["op"] = "gte"
            blockObj["expected"] = 10
            blockObj["then_blocks"] = []
            blockObj["else_blocks"] = []
        case "setVar":
            blockObj["variable_key"] = "affection"
            blockObj["value"] = 10
        case "sound":
            blockObj["channel"] = "bgm"
            blockObj["audio_uri"] = "assets/audio/theme.ogg"
            blockObj["loop_playback"] = true
        case "camera":
            blockObj["offset_x"] = 0.0
            blockObj["offset_y"] = 0.0
            blockObj["zoom"] = 1.05
            blockObj["duration_ms"] = 600
        case "curtain":
            blockObj["closed"] = true
            blockObj["mode"] = "cinematic_letterbox"
            blockObj["color_hex"] = "#000000"
            blockObj["duration_ms"] = 400
        case "particle":
            blockObj["enabled"] = true
            blockObj["preset"] = "snow"
            blockObj["intensity"] = 0.75
        case "callFragment":
            blockObj["target_fragment_id"] = currentFragmentId
        case "performanceSegment":
            blockObj["name"] = "Climax"
            blockObj["duration_ms"] = 2000
            blockObj["keyframes"] = []
        default:
            blockObj["text"] = "..."
        }

        _ = dispatchCommandObject(
            [
                "cmd": "insert_block",
                "chapter_id": currentChapterId,
                "fragment_id": currentFragmentId,
                "index": allFragmentBlocks.count,
                "block": blockObj
            ],
            reload: true
        )
        selectedBlockId = blockId
    }

    func insertAssetTile(_ tile: AssetTileItem) {
        let blockId = "blk-\(tile.category.rawValue)-\(revision + 1)"
        var blockObj: [String: Any] = ["id": blockId]
        let baseStem = (tile.fileName as NSString).deletingPathExtension

        switch tile.category {
        case .bg, .all:
            blockObj["type"] = "scene"
            blockObj["scene_id"] = baseStem
            blockObj["background_uri"] = tile.relativeUri
            blockObj["transition_ms"] = 500
        case .character:
            blockObj["type"] = "characterStage"
            blockObj["character_id"] = baseStem
            blockObj["portrait_uri"] = tile.relativeUri
            blockObj["x_percent"] = 50.0
            blockObj["y_percent"] = 58.0
            blockObj["scale"] = 1.0
        case .audio:
            blockObj["type"] = "sound"
            let channel: String
            switch tile.kindBadge {
            case "VOICE": channel = "voice"
            case "SFX": channel = "se"
            default: channel = "bgm"
            }
            blockObj["channel"] = channel
            blockObj["audio_uri"] = tile.relativeUri
            blockObj["loop_playback"] = (channel == "bgm")
        }

        _ = dispatchCommandObject(
            [
                "cmd": "insert_block",
                "chapter_id": currentChapterId,
                "fragment_id": currentFragmentId,
                "index": allFragmentBlocks.count,
                "block": blockObj
            ],
            reload: true
        )
        selectedBlockId = blockId
        _ = dispatchCommandObject(["cmd": "start_preview_at_block", "block_id": blockId], reload: false)
    }

    func moveBlock(id: String, delta: Int) {
        _ = dispatchCommandObject(
            [
                "cmd": "move_block",
                "chapter_id": currentChapterId,
                "fragment_id": currentFragmentId,
                "block_id": id,
                "delta": delta
            ],
            reload: true
        )
        selectedBlockId = id
    }

    func removeBlock(id: String) {
        _ = dispatchCommandObject(
            [
                "cmd": "remove_block",
                "chapter_id": currentChapterId,
                "fragment_id": currentFragmentId,
                "block_id": id
            ],
            reload: true
        )
        if selectedBlockId == id {
            selectedBlockId = nil
        }
    }

    func removeSelectedBlock() {
        guard let targetId = selectedBlockId else { return }
        removeBlock(id: targetId)
    }

    // MARK: - 智能检查器编辑与多语言译文
    func addBranchOptionRow() {
        let fallbackTarget = fragments.first?.id ?? currentFragmentId
        editableBranchOptions.append(
            EditableBranchOption(
                label: "Option \(editableBranchOptions.count + 1)",
                targetFragmentId: fallbackTarget
            )
        )
    }

    func removeBranchOptionRow(id: UUID) {
        guard editableBranchOptions.count > 1 else { return }
        editableBranchOptions.removeAll(where: { $0.id == id })
    }

    func applyInspectorChanges() {
        guard let row = selectedBlock else { return }

        // 若处于非默认译文语种下编辑，对台词/旁白/浮字/分支选项写入独立译文表。
        if let targetLocale = effectiveScriptTranslationLocale() {
            if row.blockKind == "dialogue" || row.blockKind == "narration" || row.blockKind == "floatingText" {
                _ = dispatchCommandObject(
                    [
                        "cmd": "set_block_translation",
                        "key": row.id,
                        "locale": targetLocale,
                        "text": editPrimaryText
                    ],
                    reload: true
                )
                return
            }
            if row.blockKind == "branch" {
                for (index, opt) in editableBranchOptions.enumerated() {
                    _ = dispatchCommandObject(
                        [
                            "cmd": "set_block_translation",
                            "key": "\(row.id)#opt\(index)",
                            "locale": targetLocale,
                            "text": opt.label
                        ],
                        reload: index == editableBranchOptions.count - 1
                    )
                }
                return
            }
        }

        var blockObj = parseJsonDict(row.rawJson) ?? ["type": row.blockKind, "id": row.id]
        blockObj["type"] = row.blockKind
        blockObj["id"] = row.id

        switch row.blockKind {
        case "dialogue":
            blockObj["speaker"] = editSecondaryText
            blockObj["text"] = editPrimaryText
        case "narration", "floatingText":
            blockObj["text"] = editPrimaryText
        case "scene":
            blockObj["scene_id"] = editSecondaryText
            blockObj["background_uri"] = editPrimaryText
            if blockObj["transition_ms"] == nil { blockObj["transition_ms"] = 500 }
        case "characterStage":
            blockObj["character_id"] = editSecondaryText
            blockObj["portrait_uri"] = editPrimaryText
            if blockObj["x_percent"] == nil { blockObj["x_percent"] = 50.0 }
            if blockObj["y_percent"] == nil { blockObj["y_percent"] = 58.0 }
        case "sound":
            if blockObj["channel"] == nil { blockObj["channel"] = "bgm" }
            blockObj["audio_uri"] = editPrimaryText
            if blockObj["loop_playback"] == nil { blockObj["loop_playback"] = true }
        case "branch":
            blockObj["options"] = editableBranchOptions.map { opt -> [String: Any] in
                var item: [String: Any] = [
                    "label": opt.label,
                    "target_fragment_id": opt.targetFragmentId
                ]
                if let vis = opt.visibleIfFlag, !vis.isEmpty { item["visible_if_flag"] = vis }
                if let req = opt.requiredFlag, !req.isEmpty { item["required_flag"] = req }
                return item
            }
        case "particle":
            blockObj["preset"] = editPrimaryText
            blockObj["enabled"] = true
        case "switchDialogueStyle":
            blockObj["style"] = editPrimaryText
        case "callFragment":
            blockObj["target_fragment_id"] = editPrimaryText
        case "setVar":
            blockObj["variable_key"] = editSecondaryText
            blockObj["value"] = parseVariableLiteral(editPrimaryText)
        default:
            return
        }

        _ = dispatchCommandObject(
            [
                "cmd": "replace_block",
                "chapter_id": currentChapterId,
                "fragment_id": currentFragmentId,
                "block": blockObj
            ],
            reload: true
        )
    }

    func applyStageMatrix(xPercent: Double, yPercent: Double, scale: Double) {
        guard let targetId = selectedBlockId else { return }
        _ = dispatchCommandObject(
            [
                "cmd": "apply_stage_matrix",
                "chapter_id": currentChapterId,
                "fragment_id": currentFragmentId,
                "block_id": targetId,
                "x_percent": xPercent,
                "y_percent": yPercent,
                "scale": scale
            ],
            reload: true
        )
        _ = dispatchCommandObject(["cmd": "start_preview_at_block", "block_id": targetId], reload: false)
    }

    func applyAnchor(_ anchorCode: String) {
        guard let targetId = selectedBlockId else { return }
        _ = dispatchCommandObject(
            [
                "cmd": "apply_anchor_preset",
                "chapter_id": currentChapterId,
                "fragment_id": currentFragmentId,
                "block_id": targetId,
                "anchor": anchorCode
            ],
            reload: true
        )
    }

    // MARK: - 实时镜头滤镜与游戏 UI 皮肤
    func applyLiveCameraFilters() {
        _ = dispatchCommandObject(
            [
                "cmd": "set_preview_camera_filter",
                "zoom": filterZoom,
                "vignette": filterVignette,
                "bloom": filterBloom,
                "saturation": filterSaturation,
                "temperature": filterTemperature
            ],
            reload: false
        )
    }

    func resetPreviewFilters() {
        filterZoom = 1.0
        filterVignette = 0.0
        filterBloom = 0.0
        filterSaturation = 1.0
        filterTemperature = 0.0
        applyLiveCameraFilters()
    }

    func setSkinAccent(_ hex: String) {
        skinAccentHex = hex
        applyInGameUiSkin()
    }

    func setSkinBackdrop(bgHex: String, textHex: String) {
        skinBgHex = bgHex
        skinTextHex = textHex
        applyInGameUiSkin()
    }

    func applyInGameUiSkin() {
        _ = dispatchCommandObject(
            [
                "cmd": "update_in_game_ui_skin",
                "skin": [
                    "accent_hex": skinAccentHex,
                    "dialogue_bg_hex": skinBgHex,
                    "dialogue_opacity": skinOpacity,
                    "text_hex": skinTextHex,
                    "corner_radius_px": skinRadius,
                    "hud_visible": true
                ]
            ],
            reload: false
        )
    }

    func resetInGameUiSkin() {
        skinAccentHex = "#F25C66"
        skinBgHex = "#0F121A"
        skinTextHex = "#F5F7FA"
        skinOpacity = 0.86
        skinRadius = 14.0
        applyInGameUiSkin()
    }

    // MARK: - 主题、工具链、时光机与数据库
    func switchTheme(_ themeSlug: String) {
        _ = dispatchCommandObject(["cmd": "set_project_theme", "theme": themeSlug], reload: true)
    }

    func createTimeMachineSnapshot() {
        _ = dispatchCommandObject(["cmd": "create_time_machine_snapshot", "label": "v\(revision)"], reload: true)
    }

    func restoreLatestTimeMachineSnapshot() {
        guard let active = handle else { return }
        let raw = consumeRustString(avg_studio_snapshot_json(active))
        guard let root = parseJsonDict(raw),
              let snapshots = root["snapshots"] as? [[String: Any]],
              let firstId = (snapshots.first?["id"] as? NSNumber)?.int64Value
        else { return }
        _ = dispatchCommandObject(["cmd": "restore_time_machine_snapshot", "snapshot_id": firstId], reload: true)
    }

    func exportCsvPanel() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "script.csv"
        if panel.runModal() == .OK, let url = panel.url {
            _ = dispatchCommandObject(["cmd": "export_script_csv", "path": url.path], reload: false)
        }
    }

    func importCsvPanel() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        if panel.runModal() == .OK, let url = panel.url {
            _ = dispatchCommandObject(["cmd": "import_script_csv", "path": url.path], reload: true)
        }
    }

    func exportMarkdownPanel() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "script.md"
        if panel.runModal() == .OK, let url = panel.url {
            _ = dispatchCommandObject(["cmd": "export_script_markdown", "path": url.path], reload: false)
        }
    }

    func addSampleDatabaseItem() {
        _ = dispatchCommandObject(
            [
                "cmd": "upsert_database_row",
                "collection_id": "items",
                "row": [
                    "id": "item-\(revision + 1)",
                    "fields": ["title": "Charm", "count": 1]
                ]
            ],
            reload: true
        )
    }

    func runPerformanceAudit() {
        _ = dispatchCommandObject(["cmd": "run_performance_audit"], reload: false)
    }

    // MARK: - 预览控制、独立播放器启动与 MCP 配置复制
    func playFromStart() { _ = dispatchCommandObject(["cmd": "start_preview_from_start"], reload: false) }
    func playFromSelected() {
        guard let targetId = selectedBlockId else { return }
        _ = dispatchCommandObject(["cmd": "start_preview_at_block", "block_id": targetId], reload: false)
    }
    func stepPreview() { _ = dispatchCommandObject(["cmd": "step_preview"], reload: false) }
    func rollbackPreview() { _ = dispatchCommandObject(["cmd": "rollback_preview", "steps": 1], reload: false) }
    func quickSavePreview() { _ = dispatchCommandObject(["cmd": "save_preview_slot", "slot_index": 1], reload: false) }
    func quickLoadPreview() { _ = dispatchCommandObject(["cmd": "load_preview_slot", "slot_index": 1], reload: false) }
    func undo() { _ = dispatchCommandObject(["cmd": "undo"], reload: true) }
    func redo() { _ = dispatchCommandObject(["cmd": "redo"], reload: true) }

    func launchStandalonePlayer() {
        guard let projectFile = currentProjectFilePath, !projectFile.isEmpty else { return }
        let projectDir = (projectFile as NSString).deletingLastPathComponent
        guard let playerBin = findWorkspaceBinary("avg-player-desktop") else { return }

        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: playerBin)
        proc.arguments = ["--project", projectDir]
        proc.currentDirectoryURL = URL(fileURLWithPath: projectDir)
        try? proc.run()
    }

    func copyMcpClientConfig() {
        let serverBin = findWorkspaceBinary("avg-mcp-server") ?? "avg-mcp-server"
        let projectDir = currentProjectFilePath.map { ($0 as NSString).deletingLastPathComponent } ?? "."
        let configObj: [String: Any] = [
            "mcpServers": [
                "avg-studio": [
                    "command": serverBin,
                    "args": ["--project", projectDir]
                ]
            ]
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: configObj, options: [.prettyPrinted, .sortedKeys]),
              let json = String(data: data, encoding: .utf8)
        else { return }

        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setString(json, forType: .string)
        statusBanner = t("status.mcp_config_copied")
    }

    // MARK: - 叙事流程图视图操作
    func zoomFlowMap(factor: Double) {
        flowZoom = min(2.5, max(0.35, flowZoom * factor))
    }

    func resetFlowMapView() {
        flowZoom = 1.0
        flowOffset = .zero
    }

    // MARK: - 内部 FFI 分发与快照同步
    @discardableResult
    private func dispatchCommandObject(_ obj: [String: Any], reload: Bool) -> Bool {
        guard let active = handle,
              let data = try? JSONSerialization.data(withJSONObject: obj),
              let json = String(data: data, encoding: .utf8)
        else { return false }

        let deltaRaw = json.withCString { cJson in
            consumeRustString(avg_studio_dispatch_command_json(active, cJson))
        }
        applyDeltaEnvelope(deltaRaw)
        if reload {
            reloadFromCoreSnapshot()
        }
        renderViewport()
        return true
    }

    private func applyDeltaEnvelope(_ deltaRaw: String) {
        guard let root = parseJsonDict(deltaRaw),
              let ok = root["ok"] as? Bool, ok,
              let data = root["data"] as? [String: Any]
        else { return }
        if let rev = (data["revision"] as? NSNumber)?.uint64Value { revision = rev }
        if let u = (data["undo_count"] as? NSNumber)?.intValue { undoCount = u }
        if let r = (data["redo_count"] as? NSNumber)?.intValue { redoCount = r }
    }

    func reloadFromCoreSnapshot() {
        guard let active = handle else { return }
        isReloading = true
        defer { isReloading = false }

        let raw = consumeRustString(avg_studio_snapshot_json(active))
        guard let root = parseJsonDict(raw) else { return }

        revision = (root["revision"] as? NSNumber)?.uint64Value ?? revision
        undoCount = (root["undo_count"] as? NSNumber)?.intValue ?? 0
        redoCount = (root["redo_count"] as? NSNumber)?.intValue ?? 0

        if let project = root["project"] as? [String: Any] {
            parseScriptTranslations(project["script_translations"] as? [String: Any])
            parseChaptersAndBlocks(project)
        }
        if let fg = root["flow_graph"] as? [String: Any] {
            parseFlowGraph(fg)
        }
        if let assist = root["inspector_assist"] as? [String: Any] {
            speakerSuggestions = (assist["speaker_suggestions"] as? [String]) ?? []
            let onstage = (assist["onstage_characters"] as? [String]) ?? []
            onstageCharactersSummary = onstage.isEmpty ? "-" : onstage.joined(separator: ", ")
        }

        scanProjectAssets()
        syncSelectionToInspector()
    }

    private func parseScriptTranslations(_ rawDict: [String: Any]?) {
        var parsed: [String: [String: String]] = [:]
        var locales = ["default", "en-US", "ja-JP", "de-DE"]
        if let rawDict {
            for (loc, entriesAny) in rawDict {
                if !locales.contains(loc) { locales.append(loc) }
                if let entries = entriesAny as? [String: Any] {
                    var strMap: [String: String] = [:]
                    for (k, v) in entries {
                        if let s = v as? String { strMap[k] = s }
                    }
                    parsed[loc] = strMap
                }
            }
        }
        let currentTrimmed = scriptEditLocale.trimmingCharacters(in: .whitespacesAndNewlines)
        if !currentTrimmed.isEmpty && !locales.contains(currentTrimmed) {
            locales.append(currentTrimmed)
        }
        scriptTranslations = parsed
        scriptLocaleOptions = locales
    }

    private func parseChaptersAndBlocks(_ project: [String: Any]) {
        guard let chapters = project["chapters"] as? [[String: Any]],
              let firstChapter = chapters.first
        else {
            fragments = []
            allFragmentBlocks = []
            applyBlockSearchFilter()
            return
        }

        currentChapterId = (firstChapter["id"] as? String) ?? "ch-01"
        let rawFragments = (firstChapter["fragments"] as? [[String: Any]]) ?? []
        if rawFragments.isEmpty {
            fragments = []
            allFragmentBlocks = []
            applyBlockSearchFilter()
            return
        }

        let targetFrag = rawFragments.first(where: { ($0["id"] as? String) == currentFragmentId }) ?? rawFragments[0]
        currentFragmentId = (targetFrag["id"] as? String) ?? "frag-main"

        fragments = rawFragments.map { frag in
            let fid = (frag["id"] as? String) ?? ""
            let name = (frag["name"] as? String) ?? fid
            return FragmentTabItem(id: fid, name: name, isActive: fid == currentFragmentId)
        }

        let rawBlocks = (targetFrag["blocks"] as? [[String: Any]]) ?? []
        allFragmentBlocks = rawBlocks.enumerated().map { idx, item in
            parseBlockRow(item, index: idx + 1)
        }
        applyBlockSearchFilter()
    }

    private func parseBlockRow(_ item: [String: Any], index: Int) -> BlockListItem {
        let id = (item["id"] as? String) ?? ""
        let kind = (item["type"] as? String) ?? "narration"
        let rawData = try? JSONSerialization.data(withJSONObject: item)
        let rawJson = rawData.flatMap { String(data: $0, encoding: .utf8) } ?? "{}"

        let primaryDefault = (item["text"] as? String)
            ?? (item["background_uri"] as? String)
            ?? (item["portrait_uri"] as? String)
            ?? (item["audio_uri"] as? String)
            ?? (item["preset"] as? String)
            ?? (item["style"] as? String)
            ?? (item["target_fragment_id"] as? String)
            ?? stringifiedValue(item["value"])
            ?? id

        let primary = resolveScriptTranslation(key: id, fallback: primaryDefault)
        let secondary = (item["speaker"] as? String)
            ?? (item["scene_id"] as? String)
            ?? (item["character_id"] as? String)
            ?? (item["variable_key"] as? String)
            ?? (item["channel"] as? String)
            ?? (item["name"] as? String)
            ?? ""

        let initialSource = secondary.isEmpty ? kind : secondary
        let initial = String(initialSource.prefix(1)).uppercased()

        return BlockListItem(
            id: id,
            blockKind: kind,
            indexLabel: String(format: "%02d", index),
            displayTitle: t(titleKeyForBlockKind(kind)),
            primaryText: primary,
            secondaryText: secondary,
            accentHex: accentHexForBlockKind(kind),
            avatarInitial: initial.isEmpty ? "B" : initial,
            rawJson: rawJson
        )
    }

    private func parseFlowGraph(_ fg: [String: Any]) {
        var nodePosById: [String: (x: Double, y: Double)] = [:]
        var nodes: [FlowNodeCard] = []
        if let rawNodes = fg["nodes"] as? [[String: Any]] {
            for n in rawNodes {
                let fid = (n["fragment_id"] as? String) ?? ""
                let name = (n["name"] as? String) ?? fid
                let x = (n["x"] as? NSNumber)?.doubleValue ?? 0.0
                let y = (n["y"] as? NSNumber)?.doubleValue ?? 0.0
                let count = (n["block_count"] as? NSNumber)?.intValue ?? 0
                nodePosById[fid] = (x, y)
                nodes.append(FlowNodeCard(fragmentId: fid, name: name, blockCount: count, x: x, y: y))
            }
        }
        flowNodes = nodes

        let nodeWidth = 164.0
        let nodeHeight = 58.0
        var edges: [FlowEdgeSegment] = []
        if let rawEdges = fg["edges"] as? [[String: Any]] {
            for (idx, e) in rawEdges.enumerated() {
                guard let fromId = e["from_fragment"] as? String,
                      let toId = e["to_fragment"] as? String,
                      let p1 = nodePosById[fromId],
                      let p2 = nodePosById[toId]
                else { continue }

                let sameColumn = abs(p1.x - p2.x) < 1.0
                let start: CGPoint
                let end: CGPoint
                if sameColumn {
                    start = CGPoint(x: p1.x + nodeWidth * 0.5, y: p2.y >= p1.y ? p1.y + nodeHeight : p1.y)
                    end = CGPoint(x: p2.x + nodeWidth * 0.5, y: p2.y >= p1.y ? p2.y : p2.y + nodeHeight)
                } else {
                    start = CGPoint(x: p1.x + nodeWidth, y: p1.y + nodeHeight * 0.5)
                    end = CGPoint(x: p2.x, y: p2.y + nodeHeight * 0.5)
                }
                edges.append(FlowEdgeSegment(id: "\(fromId)->\(toId)#\(idx)", start: start, end: end))
            }
        }
        flowEdges = edges

        var diags: [String] = []
        if let rawDiags = fg["diagnostics"] as? [[String: Any]] {
            for d in rawDiags {
                let sev = ((d["severity"] as? String) ?? "info").uppercased()
                let msg = (d["message"] as? String) ?? ""
                diags.append("[\(sev)] \(msg)")
            }
        }
        flowGraphDiagnostics = diags
    }

    private func applyBlockSearchFilter() {
        let query = blockSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if query.isEmpty {
            blocks = allFragmentBlocks
            return
        }
        blocks = allFragmentBlocks.filter { item in
            item.primaryText.lowercased().contains(query)
                || item.secondaryText.lowercased().contains(query)
                || item.displayTitle.lowercased().contains(query)
        }
    }

    func syncSelectionToInspector() {
        guard let row = selectedBlock else {
            editPrimaryText = ""
            editSecondaryText = ""
            editableBranchOptions = []
            return
        }
        editPrimaryText = row.primaryText
        editSecondaryText = row.secondaryText
        if row.blockKind == "branch",
           let dict = parseJsonDict(row.rawJson),
           let opts = dict["options"] as? [[String: Any]]
        {
            editableBranchOptions = opts.enumerated().map { idx, o in
                let rawLabel = (o["label"] as? String) ?? ""
                let translated = resolveScriptTranslation(key: "\(row.id)#opt\(idx)", fallback: rawLabel)
                return EditableBranchOption(
                    label: translated,
                    targetFragmentId: (o["target_fragment_id"] as? String) ?? currentFragmentId,
                    visibleIfFlag: o["visible_if_flag"] as? String,
                    requiredFlag: o["required_flag"] as? String
                )
            }
        } else {
            editableBranchOptions = []
        }
    }

    // MARK: - 素材库扫描与缩略图生成
    func scanProjectAssets() {
        guard let projectFile = currentProjectFilePath, !projectFile.isEmpty else {
            allAssetTiles = []
            applyAssetCategoryFilter()
            return
        }
        let projectDir = URL(fileURLWithPath: projectFile).deletingLastPathComponent()
        let assetsDir = projectDir.appendingPathComponent("assets")
        guard FileManager.default.fileExists(atPath: assetsDir.path) else {
            allAssetTiles = []
            applyAssetCategoryFilter()
            return
        }

        let allowedExts: Set<String> = ["png", "jpg", "jpeg", "webp", "gif", "glb", "gltf", "wav", "ogg"]
        var collected: [AssetTileItem] = []

        if let enumerator = FileManager.default.enumerator(
            at: assetsDir,
            includingPropertiesForKeys: [.fileSizeKey, .isRegularFileKey],
            options: [.skipsHiddenFiles]
        ) {
            for case let fileUrl as URL in enumerator {
                let ext = fileUrl.pathExtension.lowercased()
                guard allowedExts.contains(ext) else { continue }
                let relPath = fileUrl.path.replacingOccurrences(of: projectDir.path + "/", with: "")
                let lowerRel = relPath.lowercased()

                let category: AssetCategory
                let badge: String
                if ext == "wav" || ext == "ogg" {
                    category = .audio
                    if lowerRel.contains("voice") {
                        badge = "VOICE"
                    } else if lowerRel.contains("sfx") || lowerRel.contains("se/") {
                        badge = "SFX"
                    } else {
                        badge = "BGM"
                    }
                } else if lowerRel.contains("char") || lowerRel.contains("portrait") || lowerRel.contains("sprite") {
                    category = .character
                    badge = (ext == "glb" || ext == "gltf") ? "3D" : (ext == "gif" ? "ANIM" : "SPRITE")
                } else {
                    category = .bg
                    badge = (ext == "glb" || ext == "gltf") ? "3D" : (ext == "gif" ? "ANIM" : "CG")
                }

                let fileSize = (try? fileUrl.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
                let sizeLabel = fileSize >= 1_048_576
                    ? String(format: "%.1f MB", Double(fileSize) / 1_048_576.0)
                    : "\(max(1, fileSize / 1024)) KB"

                var thumb: NSImage?
                if ["png", "jpg", "jpeg", "webp", "gif"].contains(ext) {
                    thumb = loadThumbnail(at: fileUrl, maxPixelSize: 160)
                }

                collected.append(
                    AssetTileItem(
                        relativeUri: relPath,
                        fileName: fileUrl.lastPathComponent,
                        kindBadge: badge,
                        category: category,
                        sizeLabel: sizeLabel,
                        thumbnail: thumb
                    )
                )
            }
        }

        let order: [AssetCategory: Int] = [.bg: 0, .character: 1, .audio: 2, .all: 3]
        allAssetTiles = collected.sorted { a, b in
            let oa = order[a.category] ?? 9
            let ob = order[b.category] ?? 9
            if oa != ob { return oa < ob }
            return a.fileName.localizedCaseInsensitiveCompare(b.fileName) == .orderedAscending
        }
        applyAssetCategoryFilter()
    }

    private func applyAssetCategoryFilter() {
        if assetCategoryFilter == .all {
            filteredAssetTiles = allAssetTiles
        } else {
            filteredAssetTiles = allAssetTiles.filter { $0.category == assetCategoryFilter }
        }
    }

    private func loadThumbnail(at url: URL, maxPixelSize: Int) -> NSImage? {
        guard let src = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        let opts: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
            kCGImageSourceCreateThumbnailWithTransform: true
        ]
        guard let cgImg = CGImageSourceCreateThumbnailAtIndex(src, 0, opts as CFDictionary) else { return nil }
        return NSImage(cgImage: cgImg, size: NSSize(width: cgImg.width, height: cgImg.height))
    }

    // MARK: - 历史项目持久化与内置示例发现
    private var recentProjectsFileUrl: URL {
        let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support")
        return appSupport.appendingPathComponent("AvgStudio/recent_projects.json")
    }

    private func loadRecentProjectsList() {
        var list: [RecentProjectItem] = []
        if let data = try? Data(contentsOf: recentProjectsFileUrl),
           let decoded = try? JSONDecoder().decode([RecentProjectItem].self, from: data)
        {
            list = decoded.filter { FileManager.default.fileExists(atPath: $0.filePath) }
        }

        // 向上扫描内置 examples/*/project.json
        for example in discoverExampleProjects() {
            if !list.contains(where: { $0.filePath == example.filePath }) {
                list.append(example)
            }
        }
        recentProjects = list
    }

    private func recordRecentProject(path: String) {
        let name = readProjectName(from: path) ?? URL(fileURLWithPath: path).deletingLastPathComponent().lastPathComponent
        let formatter = DateFormatter()
        formatter.dateFormat = "yyyy-MM-dd HH:mm"
        let entry = RecentProjectItem(name: name, filePath: path, lastOpenedLabel: formatter.string(from: Date()))

        var persisted: [RecentProjectItem] = []
        if let data = try? Data(contentsOf: recentProjectsFileUrl),
           let decoded = try? JSONDecoder().decode([RecentProjectItem].self, from: data)
        {
            persisted = decoded.filter { $0.filePath != path && FileManager.default.fileExists(atPath: $0.filePath) }
        }
        persisted.insert(entry, at: 0)
        if persisted.count > 12 {
            persisted = Array(persisted.prefix(12))
        }

        let dir = recentProjectsFileUrl.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        if let encoded = try? JSONEncoder().encode(persisted) {
            try? encoded.write(to: recentProjectsFileUrl)
        }
        loadRecentProjectsList()
    }

    private func discoverExampleProjects() -> [RecentProjectItem] {
        var results: [RecentProjectItem] = []
        let roots = [
            URL(fileURLWithPath: FileManager.default.currentDirectoryPath),
            Bundle.main.bundleURL,
            URL(fileURLWithPath: CommandLine.arguments.first ?? "").deletingLastPathComponent()
        ]
        var checkedRoots = Set<String>()
        for start in roots {
            var cur = start
            for _ in 0..<8 {
                let examplesDir = cur.appendingPathComponent("examples")
                if !checkedRoots.contains(examplesDir.path),
                   let subdirs = try? FileManager.default.contentsOfDirectory(at: examplesDir, includingPropertiesForKeys: nil)
                {
                    checkedRoots.insert(examplesDir.path)
                    for sub in subdirs.sorted(by: { $0.lastPathComponent < $1.lastPathComponent }) {
                        let projFile = sub.appendingPathComponent("project.json")
                        if FileManager.default.fileExists(atPath: projFile.path) {
                            let name = readProjectName(from: projFile.path) ?? sub.lastPathComponent
                            results.append(RecentProjectItem(name: name, filePath: projFile.path, lastOpenedLabel: "Example"))
                        }
                    }
                    if !results.isEmpty { return results }
                }
                let parent = cur.deletingLastPathComponent()
                if parent.path == cur.path { break }
                cur = parent
            }
        }
        return results
    }

    private func readProjectName(from path: String) -> String? {
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: path)),
              let dict = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let name = dict["name"] as? String, !name.isEmpty
        else { return nil }
        return name
    }

    // MARK: - 外部修改热重载监听 (FileSystemObject)
    private func startWatchingCurrentProject(path: String) {
        stopWatchingCurrentProject()
        let fd = open(path, O_EVTONLY)
        guard fd >= 0 else { return }
        fileWatcherFd = fd

        let source = DispatchSource.makeFileSystemObjectSource(
            fileDescriptor: fd,
            eventMask: [.write, .extend, .rename],
            queue: .main
        )
        source.setEventHandler { [weak self] in
            MainActor.assumeIsolated {
                guard let self, let currentPath = self.currentProjectFilePath else { return }
                let now = Date()
                if now.timeIntervalSince(self.lastSelfSaveDate) < 0.6 { return }
                if now.timeIntervalSince(self.lastExternalReloadDate) < 0.25 { return }
                self.lastExternalReloadDate = now
                _ = self.dispatchCommandObject(["cmd": "open_project_file", "path": currentPath], reload: true)
            }
        }
        source.setCancelHandler { [fd] in
            close(fd)
        }
        source.resume()
        fileWatcherSource = source
    }

    private func stopWatchingCurrentProject() {
        fileWatcherSource?.cancel()
        fileWatcherSource = nil
        fileWatcherFd = -1
    }

    // MARK: - 工具函数
    private func findWorkspaceBinary(_ name: String) -> String? {
        if let exeDir = Bundle.main.executableURL?.deletingLastPathComponent() {
            let bundled = exeDir.appendingPathComponent(name).path
            if FileManager.default.isExecutableFile(atPath: bundled) { return bundled }
        }
        let starts = [
            URL(fileURLWithPath: FileManager.default.currentDirectoryPath),
            Bundle.main.bundleURL,
            URL(fileURLWithPath: CommandLine.arguments.first ?? "").deletingLastPathComponent()
        ]
        for start in starts {
            var cur = start
            for _ in 0..<8 {
                let rel = cur.appendingPathComponent("target/release/\(name)").path
                if FileManager.default.isExecutableFile(atPath: rel) { return rel }
                let dbg = cur.appendingPathComponent("target/debug/\(name)").path
                if FileManager.default.isExecutableFile(atPath: dbg) { return dbg }
                let parent = cur.deletingLastPathComponent()
                if parent.path == cur.path { break }
                cur = parent
            }
        }
        return nil
    }

    private func effectiveScriptTranslationLocale() -> String? {
        let trimmed = scriptEditLocale.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty && trimmed != "default" {
            return trimmed
        }
        if activeLocale != "zh-CN" {
            return activeLocale
        }
        return nil
    }

    private func resolveScriptTranslation(key: String, fallback: String) -> String {
        guard let loc = effectiveScriptTranslationLocale(),
              let table = scriptTranslations[loc],
              let translated = table[key],
              !translated.isEmpty
        else { return fallback }
        return translated
    }

    private func parseJsonDict(_ json: String) -> [String: Any]? {
        guard let data = json.data(using: .utf8) else { return nil }
        return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    }

    private func stringifiedValue(_ val: Any?) -> String? {
        guard let val else { return nil }
        if let s = val as? String { return s }
        if let n = val as? NSNumber {
            if CFGetTypeID(n) == CFBooleanGetTypeID() {
                return n.boolValue ? "true" : "false"
            }
            return n.stringValue
        }
        return nil
    }

    private func parseVariableLiteral(_ raw: String) -> Any {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.caseInsensitiveCompare("true") == .orderedSame { return true }
        if trimmed.caseInsensitiveCompare("false") == .orderedSame { return false }
        if let intVal = Int64(trimmed) { return intVal }
        if let dblVal = Double(trimmed) { return dblVal }
        return raw
    }

    private func titleKeyForBlockKind(_ kind: String) -> String {
        switch kind {
        case "dialogue": return "block.dialogue.title"
        case "narration": return "block.narration.title"
        case "floatingText": return "block.floating_text.title"
        case "switchDialogueStyle": return "block.switch_dialogue_style.title"
        case "comment": return "block.comment.title"
        case "scene": return "block.scene.title"
        case "destroyScene": return "block.destroy_scene.title"
        case "characterStage": return "block.character_stage.title"
        case "removeCharacter": return "block.remove_character.title"
        case "animateSprite": return "block.animate_sprite.title"
        case "portraitStyleRule": return "block.portrait_style_rule.title"
        case "camera": return "block.camera.title"
        case "resetCamera": return "block.reset_camera.title"
        case "curtain": return "block.curtain.title"
        case "particle": return "block.particle.title"
        case "sound": return "block.sound.title"
        case "stopSound": return "block.stop_sound.title"
        case "video": return "block.video.title"
        case "stopVideo": return "block.stop_video.title"
        case "branch": return "block.branch.title"
        case "if": return "block.if.title"
        case "setVar": return "block.set_var.title"
        case "wait": return "block.wait.title"
        case "callFragment": return "block.call_fragment.title"
        case "returnToEntry": return "block.return_to_entry.title"
        case "performanceSegment": return "block.performance_segment.title"
        case "showExtensionUi": return "block.show_extension_ui.title"
        case "callExtensionFunction": return "block.call_extension_fn.title"
        default: return "block.narration.title"
        }
    }

    private func accentHexForBlockKind(_ kind: String) -> String {
        switch kind {
        case "dialogue", "narration", "floatingText":
            return "#F25C66"
        case "scene", "destroyScene", "curtain":
            return "#4ECDC4"
        case "characterStage", "removeCharacter", "animateSprite", "portraitStyleRule":
            return "#A78BFA"
        case "branch", "if", "setVar", "callFragment":
            return "#F5B971"
        case "sound", "stopSound", "video", "stopVideo":
            return "#59C98D"
        case "camera", "resetCamera", "particle":
            return "#56B6F7"
        default:
            return "#8C95A6"
        }
    }

    private func consumeRustString(_ ptr: UnsafeMutablePointer<CChar>?) -> String {
        guard let valid = ptr else { return "" }
        defer { avg_string_free(valid) }
        return String(cString: valid)
    }
}
