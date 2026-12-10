import AppKit
import SwiftUI

/// AppKit 生命周期代理：确保直接从终端启动裸可执行文件时也在 Dock 与系统菜单栏正常激活。
final class StudioMacAppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApplication.shared.setActivationPolicy(.regular)
        NSApplication.shared.activate(ignoringOtherApps: true)
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}

/// macOS 原生工作台应用入口与系统级菜单栏绑定。
@main
struct StudioMacApp: App {
    @NSApplicationDelegateAdaptor(StudioMacAppDelegate.self) private var appDelegate
    @State private var store = StudioMacStore()

    var body: some Scene {
        WindowGroup(store.windowTitle) {
            StudioRootContentView(store: store)
                .frame(minWidth: 1180, minHeight: 720)
                .onReceive(NotificationCenter.default.publisher(for: NSApplication.willTerminateNotification)) { _ in
                    store.shutdown()
                }
        }
        .defaultSize(width: 1520, height: 920)
        .commands {
            CommandGroup(replacing: .newItem) {
                Button(store.t("menu.file.new_project")) { store.createNewBlankProject() }
                    .keyboardShortcut("n", modifiers: .command)
            }

            CommandMenu(store.t("menu.file")) {
                Button(store.t("menu.file.welcome")) { store.returnToWelcome() }
                Divider()
                Button(store.t("menu.file.new_project")) { store.createNewBlankProject() }
                Button(store.t("menu.file.open_project")) { store.openProjectPanel() }
                    .keyboardShortcut("o", modifiers: .command)
                Button(store.t("menu.file.save_project")) { store.saveProject() }
                    .keyboardShortcut("s", modifiers: .command)
                Divider()
                Button(store.t("menu.file.export_game")) { store.exportStandalonePanel(target: "windows_desktop") }
                Button(store.t("menu.file.export_macos")) { store.exportStandalonePanel(target: "mac_os_app_bundle") }
                Button(store.t("menu.file.export_web")) { store.exportStandalonePanel(target: "web_playable_demo") }
            }

            CommandMenu(store.t("menu.edit")) {
                Button(store.t("menu.edit.undo")) { store.undo() }
                    .keyboardShortcut("z", modifiers: .command)
                Button(store.t("menu.edit.redo")) { store.redo() }
                    .keyboardShortcut("z", modifiers: [.command, .shift])
                Button(store.t("menu.edit.redo")) { store.redo() }
                    .keyboardShortcut("y", modifiers: .command)
                Divider()
                Button(store.t("menu.edit.insert_dialogue")) { store.insertStandardBlock("dialogue") }
                Button(store.t("menu.edit.insert_narration")) { store.insertStandardBlock("narration") }
                Button(store.t("menu.edit.insert_floating_text")) { store.insertStandardBlock("floatingText") }
                Button(store.t("menu.edit.insert_scene")) { store.insertStandardBlock("scene") }
                Button(store.t("menu.edit.insert_character")) { store.insertStandardBlock("characterStage") }
                Button(store.t("menu.edit.insert_camera")) { store.insertStandardBlock("camera") }
                Button(store.t("menu.edit.insert_curtain")) { store.insertStandardBlock("curtain") }
                Button(store.t("menu.edit.insert_particle")) { store.insertStandardBlock("particle") }
                Button(store.t("menu.edit.insert_branch")) { store.insertStandardBlock("branch") }
                Button(store.t("menu.edit.insert_if")) { store.insertStandardBlock("if") }
                Button(store.t("menu.edit.insert_set_var")) { store.insertStandardBlock("setVar") }
                Button(store.t("menu.edit.insert_sound")) { store.insertStandardBlock("sound") }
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
                Button(store.t("menu.tools.snapshot_restore_latest")) { store.restoreLatestTimeMachineSnapshot() }
                Divider()
                Button(store.t("menu.tools.export_csv")) { store.exportCsvPanel() }
                Button(store.t("menu.tools.import_csv")) { store.importCsvPanel() }
                Button(store.t("menu.tools.export_markdown")) { store.exportMarkdownPanel() }
                Divider()
                Button(store.t("menu.tools.add_db_item")) { store.addSampleDatabaseItem() }
                Button(store.t("menu.tools.run_vram_audit")) { store.runPerformanceAudit() }
                Divider()
                Button(store.t("menu.tools.copy_mcp_config")) { store.copyMcpClientConfig() }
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

/// 主工作台根视图（毛玻璃顶栏 + 可拖拽分栏工作区 + 叙事地图全屏层 + 欢迎启动台 + 底栏）。
struct StudioRootContentView: View {
    @Bindable var store: StudioMacStore

    var body: some View {
        let p = store.palette
        ZStack {
            VisualEffectGlassView(
                material: .underWindowBackground,
                blendingMode: .behindWindow,
                isDark: store.isDarkMode
            )
            .ignoresSafeArea()

            p.bgCanvas.ignoresSafeArea()

            VStack(spacing: 0) {
                StudioHeaderBar(store: store)

                ZStack {
                    if !store.isWelcomeOpen && !store.isFlowFullscreen {
                        HSplitView {
                            BlockStreamPanel(store: store)
                                .frame(minWidth: 360, idealWidth: 480)
                                .padding(.leading, 12)
                                .padding(.vertical, 10)

                            VSplitView {
                                StageViewportPanel(store: store)
                                    .frame(minHeight: 220, idealHeight: 420)
                                    .padding(.trailing, 12)
                                    .padding(.top, 10)

                                DrawerTabsPanel(store: store)
                                    .frame(minHeight: 220, idealHeight: 360)
                                    .padding(.trailing, 12)
                                    .padding(.bottom, 10)
                            }
                        }
                    }

                    if store.isFlowFullscreen && !store.isWelcomeOpen {
                        FlowMapTabView(store: store)
                            .padding(12)
                    }

                    if store.isWelcomeOpen {
                        WelcomeLauncherOverlay(store: store)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)

                // 底部状态栏
                HStack {
                    Text(store.statusText)
                        .font(.system(size: 11.5))
                        .foregroundStyle(p.textSecondary)
                        .lineLimit(1)
                    Spacer()
                    Text(store.blockCountLabel)
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(p.textMuted)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 5)
                .background(p.bgHeader)
                .overlay(alignment: .top) {
                    Rectangle().fill(p.borderHairline).frame(height: 1)
                }
            }
        }
        .preferredColorScheme(store.isDarkMode ? .dark : .light)
        .onKeyPress(.escape) {
            if store.isFlowFullscreen {
                store.isFlowFullscreen = false
                return .handled
            }
            return .ignored
        }
    }
}
