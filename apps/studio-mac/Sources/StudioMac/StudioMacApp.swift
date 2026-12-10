import AppKit
import AvgFfiBridge
import Foundation
import Observation
import QuartzCore
import SwiftUI

/// 单条指令积木的不可变值类型视图项。
struct BlockRowItem: Identifiable, Hashable, Sendable {
    let id: String
    let kind: String
    let title: String
    let primaryText: String
    let secondaryText: String
}

/// macOS 原生壳主线程状态仓库（严格隔离在 `@MainActor`，包含 `CAMetalLayer` 硬件表面挂载与全部 M1 工作流指令）。
@MainActor
@Observable
final class StudioMacStore {
    private var handle: OpaquePointer?
    private(set) var localeRevision: UInt64 = 0
    private(set) var revision: UInt64 = 1
    private(set) var undoCount: Int = 0
    private(set) var redoCount: Int = 0
    private(set) var blocks: [BlockRowItem] = []
    private(set) var flowGraphLines: [String] = []
    private(set) var onstageCharactersSummary: String = "-"

    var selectedBlockId: String?
    var editPrimaryText: String = ""
    var editSecondaryText: String = ""

    init() {
        self.handle = avg_studio_create()
        reloadSnapshot()
    }

    func shutdown() {
        if let active = handle {
            avg_studio_detach_viewport(active)
            avg_studio_destroy(active)
            handle = nil
        }
    }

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

    func t(_ key: String) -> String {
        _ = localeRevision
        guard let active = handle else { return "" }
        return key.withCString { cKey in
            consumeRustString(avg_studio_translate(active, cKey))
        }
    }

    func switchLocale(_ code: String) {
        dispatchCommandObject(["cmd": "set_locale", "locale": code], reload: true)
        localeRevision &+= 1
    }

    func switchTheme(_ themeSlug: String) {
        dispatchCommandObject(["cmd": "set_project_theme", "theme": themeSlug], reload: true)
    }

    func createTimeMachineSnapshot() {
        dispatchCommandObject(["cmd": "create_time_machine_snapshot", "label": "v\(revision)"], reload: true)
    }

    func addSampleDatabaseItem() {
        dispatchCommandObject(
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

    func applyAnchor(_ anchorCode: String) {
        guard let targetId = selectedBlockId else { return }
        dispatchCommandObject(
            [
                "cmd": "apply_anchor_preset",
                "chapter_id": "ch-01",
                "fragment_id": "frag-main",
                "block_id": targetId,
                "anchor": anchorCode
            ],
            reload: true
        )
    }

    func createNewBlankProject() {
        dispatchCommandObject(
            ["cmd": "create_blank_project", "project_id": "proj-new", "project_name": "New Project"],
            reload: true
        )
    }

    func openProjectPanel() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        if panel.runModal() == .OK, let url = panel.url {
            dispatchCommandObject(["cmd": "open_project_file", "path": url.path], reload: true)
        }
    }

    func saveProjectPanel() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "project.json"
        if panel.runModal() == .OK, let url = panel.url {
            dispatchCommandObject(["cmd": "save_project_file", "path": url.path], reload: false)
        }
    }

    func exportStandalonePanel(target: String = "mac_os_app_bundle") {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        if panel.runModal() == .OK, let url = panel.url {
            dispatchCommandObject(
                ["cmd": "export_standalone_package", "output_dir": url.path, "target": target],
                reload: false
            )
        }
    }

    func runPerformanceAudit() {
        dispatchCommandObject(["cmd": "run_performance_audit"], reload: false)
    }

    func insertStandardBlock(_ kind: String) {
        let blockId = "blk-\(kind)-\(revision + 1)"
        var blockObj: [String: Any] = ["type": kind, "id": blockId]
        switch kind {
        case "dialogue":
            blockObj["speaker"] = "Makoto"
            blockObj["text"] = "..."
        case "scene":
            blockObj["scene_id"] = "classroom"
            blockObj["background_uri"] = "backgrounds/classroom.webp"
            blockObj["transition_ms"] = 500
        case "characterStage":
            blockObj["character_id"] = "makoto"
            blockObj["portrait_uri"] = "characters/makoto.webp"
            blockObj["x_percent"] = 50.0
            blockObj["y_percent"] = 55.0
        case "branch":
            blockObj["options"] = [
                ["label": "Option A", "target_fragment_id": "frag-main"],
                ["label": "Option B", "target_fragment_id": "frag-main"]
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
            blockObj["audio_uri"] = "bgm/theme.ogg"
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
            blockObj["target_fragment_id"] = "frag-main"
        case "performanceSegment":
            blockObj["name"] = "Climax"
            blockObj["duration_ms"] = 2000
            blockObj["keyframes"] = []
        default:
            blockObj["text"] = "..."
        }

        dispatchCommandObject(
            [
                "cmd": "insert_block",
                "chapter_id": "ch-01",
                "fragment_id": "frag-main",
                "index": blocks.count,
                "block": blockObj
            ],
            reload: true
        )
    }

    func removeSelectedBlock() {
        guard let targetId = selectedBlockId else { return }
        dispatchCommandObject(
            [
                "cmd": "remove_block",
                "chapter_id": "ch-01",
                "fragment_id": "frag-main",
                "block_id": targetId
            ],
            reload: true
        )
        selectedBlockId = nil
    }

    func syncSelectionToInspector() {
        guard let targetId = selectedBlockId,
              let row = blocks.first(where: { $0.id == targetId })
        else {
            editPrimaryText = ""
            editSecondaryText = ""
            return
        }
        editPrimaryText = row.primaryText
        editSecondaryText = row.secondaryText
    }

    func applyInspectorChanges() {
        guard let targetId = selectedBlockId,
              let row = blocks.first(where: { $0.id == targetId })
        else { return }

        var blockObj: [String: Any] = ["type": row.kind, "id": row.id]
        switch row.kind {
        case "dialogue":
            blockObj["speaker"] = editSecondaryText
            blockObj["text"] = editPrimaryText
        case "narration":
            blockObj["text"] = editPrimaryText
        case "scene":
            blockObj["scene_id"] = editSecondaryText
            blockObj["background_uri"] = editPrimaryText
            blockObj["transition_ms"] = 500
        case "characterStage":
            blockObj["character_id"] = editSecondaryText
            blockObj["portrait_uri"] = editPrimaryText
            blockObj["x_percent"] = 50.0
            blockObj["y_percent"] = 55.0
        case "sound":
            blockObj["channel"] = "bgm"
            blockObj["audio_uri"] = editPrimaryText
            blockObj["loop_playback"] = true
        default:
            return
        }

        dispatchCommandObject(
            [
                "cmd": "replace_block",
                "chapter_id": "ch-01",
                "fragment_id": "frag-main",
                "block": blockObj
            ],
            reload: true
        )
    }

    func playFromStart() { dispatchCommandObject(["cmd": "start_preview_from_start"], reload: false) }
    func playFromSelected() {
        guard let targetId = selectedBlockId else { return }
        dispatchCommandObject(["cmd": "start_preview_at_block", "block_id": targetId], reload: false)
    }
    func stepPreview() { dispatchCommandObject(["cmd": "step_preview"], reload: false) }
    func rollbackPreview() { dispatchCommandObject(["cmd": "rollback_preview", "steps": 1], reload: false) }
    func quickSavePreview() { dispatchCommandObject(["cmd": "save_preview_slot", "slot_index": 1], reload: false) }
    func quickLoadPreview() { dispatchCommandObject(["cmd": "load_preview_slot", "slot_index": 1], reload: false) }
    func undo() { dispatchCommandObject(["cmd": "undo"], reload: true) }
    func redo() { dispatchCommandObject(["cmd": "redo"], reload: true) }

    private func dispatchCommandObject(_ obj: [String: Any], reload: Bool) {
        guard let active = handle,
              let data = try? JSONSerialization.data(withJSONObject: obj),
              let json = String(data: data, encoding: .utf8)
        else { return }

        _ = json.withCString { cJson in
            consumeRustString(avg_studio_dispatch_command_json(active, cJson))
        }
        if reload {
            reloadSnapshot()
        }
        renderViewport()
    }

    private func reloadSnapshot() {
        guard let active = handle else { return }
        let raw = consumeRustString(avg_studio_snapshot_json(active))
        guard let data = raw.data(using: .utf8),
              let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return }

        revision = (root["revision"] as? NSNumber)?.uint64Value ?? revision
        undoCount = (root["undo_count"] as? NSNumber)?.intValue ?? 0
        redoCount = (root["redo_count"] as? NSNumber)?.intValue ?? 0

        var parsed: [BlockRowItem] = []
        if let project = root["project"] as? [String: Any],
           let chapters = project["chapters"] as? [[String: Any]],
           let firstChapter = chapters.first,
           let fragments = firstChapter["fragments"] as? [[String: Any]],
           let firstFrag = fragments.first,
           let rawBlocks = firstFrag["blocks"] as? [[String: Any]]
        {
            for item in rawBlocks {
                let id = (item["id"] as? String) ?? ""
                let kind = (item["type"] as? String) ?? "narration"
                let titleKey: String
                switch kind {
                case "dialogue": titleKey = "block.dialogue.title"
                case "scene": titleKey = "block.scene.title"
                case "characterStage": titleKey = "block.character_stage.title"
                case "branch": titleKey = "block.branch.title"
                case "if": titleKey = "block.if.title"
                case "setVar": titleKey = "block.set_var.title"
                case "sound": titleKey = "block.sound.title"
                default: titleKey = "block.narration.title"
                }
                let primary = (item["text"] as? String)
                    ?? (item["background_uri"] as? String)
                    ?? (item["portrait_uri"] as? String)
                    ?? (item["audio_uri"] as? String)
                    ?? id
                let secondary = (item["speaker"] as? String)
                    ?? (item["scene_id"] as? String)
                    ?? (item["character_id"] as? String)
                    ?? ""
                parsed.append(
                    BlockRowItem(
                        id: id,
                        kind: kind,
                        title: t(titleKey),
                        primaryText: primary,
                        secondaryText: secondary
                    )
                )
            }
        }
        blocks = parsed

        var flowLines: [String] = []
        if let fg = root["flow_graph"] as? [String: Any] {
            if let nodes = fg["nodes"] as? [[String: Any]] {
                for n in nodes {
                    let name = (n["name"] as? String) ?? ""
                    let count = (n["block_count"] as? NSNumber)?.intValue ?? 0
                    flowLines.append("[Node] \(name) (\(count))")
                }
            }
            if let diags = fg["diagnostics"] as? [[String: Any]] {
                for d in diags {
                    let sev = ((d["severity"] as? String) ?? "info").uppercased()
                    let msg = (d["message"] as? String) ?? ""
                    flowLines.append("[\(sev)] \(msg)")
                }
            }
        }
        flowGraphLines = flowLines

        if let assist = root["inspector_assist"] as? [String: Any],
           let onstage = assist["onstage_characters"] as? [String]
        {
            onstageCharactersSummary = onstage.isEmpty ? "-" : onstage.joined(separator: ", ")
        }
    }

    private func consumeRustString(_ ptr: UnsafeMutablePointer<CChar>?) -> String {
        guard let valid = ptr else { return "" }
        defer { avg_string_free(valid) }
        return String(cString: valid)
    }
}

/// 承载 `CAMetalLayer` 并自动同步窗口尺寸变化的原生 AppKit 视图宿主。
final class MetalHostNSView: NSView {
    weak var store: StudioMacStore?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer = CAMetalLayer()
    }

    required init?(coder: NSCoder) {
        nil
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window != nil {
            store?.attachMacOSViewport(self)
        }
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        let scale = window?.backingScaleFactor ?? 2.0
        store?.resizeMacOSViewport(
            width: UInt32(max(1.0, newSize.width * scale)),
            height: UInt32(max(1.0, newSize.height * scale))
        )
    }
}

struct MetalStageHostView: NSViewRepresentable {
    let store: StudioMacStore

    func makeNSView(context: Context) -> MetalHostNSView {
        let view = MetalHostNSView(frame: .zero)
        view.store = store
        return view
    }

    func updateNSView(_ nsView: MetalHostNSView, context: Context) {
        nsView.store = store
    }
}

/// macOS 原生工作台应用入口与系统级菜单栏绑定。
@main
struct StudioMacApp: App {
    @State private var store = StudioMacStore()

    var body: some Scene {
        WindowGroup(store.t("app.title")) {
            NavigationSplitView {
                List(store.blocks, selection: $store.selectedBlockId) { block in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(block.title).font(.headline)
                        Text(block.primaryText).font(.subheadline).foregroundStyle(.secondary)
                    }
                    .tag(block.id)
                }
                .onChange(of: store.selectedBlockId) { _, _ in
                    store.syncSelectionToInspector()
                }
                .navigationTitle(store.t("panel.blocks.title"))
            } content: {
                VSplitView {
                    MetalStageHostView(store: store)
                    List(store.flowGraphLines, id: \.self) { line in
                        Text(line).font(.caption)
                    }
                }
                .navigationTitle(store.t("panel.stage.title"))
            } detail: {
                Form {
                    LabeledContent(store.t("panel.inspector.onstage_characters"), value: store.onstageCharactersSummary)
                    TextField(store.t("inspector.field.speaker"), text: $store.editSecondaryText)
                    TextEditor(text: $store.editPrimaryText)
                        .frame(minHeight: 110)
                    Button(store.t("inspector.action.apply")) {
                        store.applyInspectorChanges()
                    }
                    .disabled(store.selectedBlockId == nil)
                    HStack {
                        Button("ML") { store.applyAnchor("middle_left") }
                        Button("C") { store.applyAnchor("center") }
                        Button("MR") { store.applyAnchor("middle_right") }
                    }
                    .disabled(store.selectedBlockId == nil)
                }
                .padding()
                .navigationTitle(store.t("panel.inspector.title"))
            }
        }
        .commands {
            CommandMenu(store.t("menu.file")) {
                Button(store.t("menu.file.new_project")) { store.createNewBlankProject() }
                    .keyboardShortcut("n", modifiers: .command)
                Button(store.t("menu.file.open_project")) { store.openProjectPanel() }
                    .keyboardShortcut("o", modifiers: .command)
                Button(store.t("menu.file.save_project")) { store.saveProjectPanel() }
                    .keyboardShortcut("s", modifiers: .command)
                Divider()
                Button(store.t("menu.file.export_macos")) { store.exportStandalonePanel(target: "mac_os_app_bundle") }
                Button(store.t("menu.file.export_game")) { store.exportStandalonePanel(target: "windows_desktop") }
                Button(store.t("menu.file.export_web")) { store.exportStandalonePanel(target: "web_playable_demo") }
            }
            CommandMenu(store.t("menu.edit")) {
                Button(store.t("menu.edit.undo")) { store.undo() }
                    .keyboardShortcut("z", modifiers: .command)
                Button(store.t("menu.edit.redo")) { store.redo() }
                    .keyboardShortcut("z", modifiers: [.command, .shift])
                Divider()
                Button(store.t("menu.edit.insert_dialogue")) { store.insertStandardBlock("dialogue") }
                Button(store.t("menu.edit.insert_narration")) { store.insertStandardBlock("narration") }
                Button(store.t("menu.edit.insert_scene")) { store.insertStandardBlock("scene") }
                Button(store.t("menu.edit.insert_character")) { store.insertStandardBlock("characterStage") }
                Button(store.t("menu.edit.insert_branch")) { store.insertStandardBlock("branch") }
                Button(store.t("menu.edit.insert_if")) { store.insertStandardBlock("if") }
                Button(store.t("menu.edit.insert_set_var")) { store.insertStandardBlock("setVar") }
                Button(store.t("menu.edit.insert_sound")) { store.insertStandardBlock("sound") }
                Button(store.t("menu.edit.insert_camera")) { store.insertStandardBlock("camera") }
                Button(store.t("menu.edit.insert_curtain")) { store.insertStandardBlock("curtain") }
                Button(store.t("menu.edit.insert_particle")) { store.insertStandardBlock("particle") }
                Button(store.t("menu.edit.insert_call_fragment")) { store.insertStandardBlock("callFragment") }
                Button(store.t("menu.edit.insert_performance")) { store.insertStandardBlock("performanceSegment") }
                Divider()
                Button(store.t("menu.edit.remove_selected")) { store.removeSelectedBlock() }
            }
            CommandMenu(store.t("menu.theme")) {
                Button(store.t("menu.theme.modern_minimal")) { store.switchTheme("modern-minimal") }
                Button(store.t("menu.theme.campus_notes")) { store.switchTheme("campus-notes") }
                Button(store.t("menu.theme.comic_ink")) { store.switchTheme("comic-ink") }
                Button(store.t("menu.theme.classical_folio")) { store.switchTheme("classical-folio") }
            }
            CommandMenu(store.t("menu.tools")) {
                Button(store.t("menu.tools.snapshot_create")) { store.createTimeMachineSnapshot() }
                Button(store.t("menu.tools.add_db_item")) { store.addSampleDatabaseItem() }
                Button(store.t("menu.tools.run_vram_audit")) { store.runPerformanceAudit() }
            }
            CommandMenu(store.t("menu.preview")) {
                Button(store.t("menu.preview.play_from_start")) { store.playFromStart() }
                Button(store.t("menu.preview.play_from_selected")) { store.playFromSelected() }
                Button(store.t("menu.preview.step_forward")) { store.stepPreview() }
                Button(store.t("menu.preview.rollback_step")) { store.rollbackPreview() }
                Divider()
                Button(store.t("menu.preview.quick_save")) { store.quickSavePreview() }
                Button(store.t("menu.preview.quick_load")) { store.quickLoadPreview() }
            }
            CommandMenu(store.t("menu.language")) {
                Button(store.t("menu.language.zh_cn")) { store.switchLocale("zh-CN") }
                Button(store.t("menu.language.en_us")) { store.switchLocale("en-US") }
                Button(store.t("menu.language.ja_jp")) { store.switchLocale("ja-JP") }
                Button(store.t("menu.language.de_de")) { store.switchLocale("de-DE") }
            }
        }
    }
}
