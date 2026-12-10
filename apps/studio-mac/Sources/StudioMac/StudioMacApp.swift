import AppKit
import AvgFfiBridge
import Foundation
import Observation
import QuartzCore
import SwiftUI

/// 单条指令积木的不可变值类型视图项。
struct BlockRowItem: Identifiable, Sendable {
    let id: String
    let title: String
    let summary: String
}

/// macOS 原生壳主线程状态仓库（严格隔离在 `@MainActor`，所有文本与状态均由 Rust `avg-ffi` 驱动）。
@MainActor
@Observable
final class StudioMacStore {
    private var handle: OpaquePointer?
    private(set) var localeRevision: UInt64 = 0
    private(set) var revision: UInt64 = 1
    private(set) var undoCount: Int = 0
    private(set) var redoCount: Int = 0
    private(set) var blocks: [BlockRowItem] = []

    init() {
        self.handle = avg_studio_create()
        reloadSnapshot()
    }

    /// 显式释放底层 Rust 实例句柄。
    func shutdown() {
        if let active = handle {
            avg_studio_destroy(active)
            handle = nil
        }
    }

    /// 按键查询当前激活语言下的界面译文；访问 `localeRevision` 使 SwiftUI 在语言热切换时自动重绘依赖视图。
    func t(_ key: String) -> String {
        _ = localeRevision
        guard let active = handle else { return "" }
        return key.withCString { cKey in
            consumeRustString(avg_studio_translate(active, cKey))
        }
    }

    /// 运行时热切换界面语言（默认 `zh-CN`，可无缝切至 `en-US`）。
    func switchLocale(_ code: String) {
        let cmd = #"{"cmd":"set_locale","locale":"\#(code)"}"#
        dispatchCommandJson(cmd)
        localeRevision &+= 1
        reloadSnapshot()
    }

    func undo() {
        dispatchCommandJson(#"{"cmd":"undo"}"#)
        reloadSnapshot()
    }

    func redo() {
        dispatchCommandJson(#"{"cmd":"redo"}"#)
        reloadSnapshot()
    }

    private func dispatchCommandJson(_ json: String) {
        guard let active = handle else { return }
        _ = json.withCString { cJson in
            consumeRustString(avg_studio_dispatch_command_json(active, cJson))
        }
    }

    private func reloadSnapshot() {
        guard let active = handle else { return }
        let raw = consumeRustString(avg_studio_snapshot_json(active))
        guard let data = raw.data(using: .utf8),
              let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return
        }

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
                let titleKey = kind == "scene" ? "block.scene.title" : "block.narration.title"
                let summary = (item["text"] as? String) ?? id
                parsed.append(BlockRowItem(id: id, title: t(titleKey), summary: summary))
            }
        }
        blocks = parsed
    }

    private func consumeRustString(_ ptr: UnsafeMutablePointer<CChar>?) -> String {
        guard let valid = ptr else { return "" }
        defer { avg_string_free(valid) }
        return String(cString: valid)
    }
}

/// 承载 `CAMetalLayer` 的原生 AppKit 视图包装器，供 Rust `wgpu` Metal 后端零拷贝绑定渲染表面。
struct MetalStageHostView: NSViewRepresentable {
    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        view.wantsLayer = true
        view.layer = CAMetalLayer()
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {}
}

/// macOS 原生工作台应用入口与系统级菜单栏绑定。
@main
struct StudioMacApp: App {
    @State private var store = StudioMacStore()

    var body: some Scene {
        WindowGroup(store.t("app.title")) {
            NavigationSplitView {
                List(store.blocks) { block in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(block.title).font(.headline)
                        Text(block.summary).font(.subheadline).foregroundStyle(.secondary)
                    }
                }
                .navigationTitle(store.t("panel.blocks.title"))
            } content: {
                ZStack {
                    MetalStageHostView()
                    Text(store.t("panel.stage.placeholder_hint"))
                        .foregroundStyle(.secondary)
                }
                .navigationTitle(store.t("panel.stage.title"))
            } detail: {
                Text(store.t("panel.inspector.empty"))
                    .foregroundStyle(.secondary)
                    .padding()
                    .navigationTitle(store.t("panel.inspector.title"))
            }
        }
        .commands {
            CommandMenu(store.t("menu.edit")) {
                Button(store.t("menu.edit.undo")) { store.undo() }
                    .keyboardShortcut("z", modifiers: .command)
                Button(store.t("menu.edit.redo")) { store.redo() }
                    .keyboardShortcut("z", modifiers: [.command, .shift])
            }
            CommandMenu(store.t("menu.language")) {
                Button(store.t("menu.language.zh_cn")) { store.switchLocale("zh-CN") }
                Button(store.t("menu.language.en_us")) { store.switchLocale("en-US") }
            }
        }
    }
}
