import SwiftUI

/// 顶部 44px 毛玻璃工作台工具栏（品牌标识、独立试玩、快照、深浅外观、语言热切、打包导出）。
struct StudioHeaderBar: View {
    @Bindable var store: StudioMacStore

    var body: some View {
        let p = store.palette
        HStack(spacing: 10) {
            // 品牌徽章
            HStack(spacing: 4) {
                Text("AVG")
                    .font(.system(size: 12.5, weight: .bold))
                    .foregroundStyle(p.textPrimary)
                Text("Studio")
                    .font(.system(size: 12.5, weight: .bold))
                    .foregroundStyle(p.accentCoral)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 4)
            .background(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(p.accentCoralSubtle)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .stroke(p.accentCoral.opacity(0.45), lineWidth: 1)
            )
            .onTapGesture {
                store.returnToWelcome()
            }

            Spacer()

            // 右侧快捷操作区
            HStack(spacing: 7) {
                Button(store.t("toolbar.run_player")) {
                    store.launchStandalonePlayer()
                }
                .buttonStyle(StudioPillButtonStyle(palette: p))
                .disabled(store.currentProjectFilePath == nil)

                Button(store.t("toolbar.snapshot")) {
                    store.createTimeMachineSnapshot()
                }
                .buttonStyle(StudioPillButtonStyle(palette: p))

                Button(store.t("toolbar.appearance_toggle")) {
                    store.toggleAppearance()
                }
                .buttonStyle(StudioPillButtonStyle(palette: p))

                Button(store.t("toolbar.locale_toggle")) {
                    store.toggleLocale()
                }
                .buttonStyle(StudioPillButtonStyle(palette: p))

                Button(store.t("toolbar.export")) {
                    store.exportStandalonePanel(target: "mac_os_app_bundle")
                }
                .buttonStyle(StudioPrimaryCoralButtonStyle())
            }
        }
        .padding(.horizontal, 14)
        .frame(height: 44)
        .background(p.bgHeader)
        .overlay(alignment: .bottom) {
            Rectangle().fill(p.borderHairline).frame(height: 1)
        }
    }
}

/// 启动欢迎页 / 项目启动台浮层（支持新建空白项目、打开项目与历史/示例列表）。
struct WelcomeLauncherOverlay: View {
    @Bindable var store: StudioMacStore

    var body: some View {
        let p = store.palette
        ZStack {
            Rectangle()
                .fill(Color.black.opacity(store.isDarkMode ? 0.55 : 0.25))
                .ignoresSafeArea()

            VStack(alignment: .leading, spacing: 20) {
                // 标题区
                HStack(alignment: .center, spacing: 12) {
                    HStack(spacing: 4) {
                        Text("AVG").font(.system(size: 16, weight: .bold)).foregroundStyle(p.textPrimary)
                        Text("Studio").font(.system(size: 16, weight: .bold)).foregroundStyle(p.accentCoral)
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(RoundedRectangle(cornerRadius: 8).fill(p.accentCoralSubtle))

                    VStack(alignment: .leading, spacing: 3) {
                        Text(store.t("welcome.title"))
                            .font(.system(size: 20, weight: .bold))
                            .foregroundStyle(p.textPrimary)
                        Text(store.t("welcome.subtitle"))
                            .font(.system(size: 12.5))
                            .foregroundStyle(p.textSecondary)
                    }
                    Spacer()
                }

                // 新建与打开两张主操作卡片
                HStack(spacing: 14) {
                    VStack(alignment: .leading, spacing: 8) {
                        Button(store.t("welcome.new_project")) {
                            store.createNewBlankProject()
                        }
                        .buttonStyle(StudioPrimaryCoralButtonStyle())

                        Text(store.t("welcome.new_project_desc"))
                            .font(.system(size: 11.5))
                            .foregroundStyle(p.textSecondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(14)
                    .background(RoundedRectangle(cornerRadius: 10).fill(p.bgCard))
                    .overlay(RoundedRectangle(cornerRadius: 10).stroke(p.borderHairline, lineWidth: 1))

                    VStack(alignment: .leading, spacing: 8) {
                        Button(store.t("welcome.open_project")) {
                            store.openProjectPanel()
                        }
                        .buttonStyle(StudioPillButtonStyle(palette: p))

                        Text(store.t("welcome.open_project_desc"))
                            .font(.system(size: 11.5))
                            .foregroundStyle(p.textSecondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(14)
                    .background(RoundedRectangle(cornerRadius: 10).fill(p.bgCard))
                    .overlay(RoundedRectangle(cornerRadius: 10).stroke(p.borderHairline, lineWidth: 1))
                }

                // 历史项目与内置示例列表
                VStack(alignment: .leading, spacing: 8) {
                    Text(store.t("welcome.recent_title"))
                        .font(.system(size: 12.5, weight: .semibold))
                        .foregroundStyle(p.textSecondary)

                    if store.recentProjects.isEmpty {
                        Text(store.t("welcome.recent_empty"))
                            .font(.system(size: 12))
                            .foregroundStyle(p.textMuted)
                            .frame(maxWidth: .infinity, alignment: .center)
                            .padding(.vertical, 32)
                    } else {
                        ScrollView {
                            LazyVStack(spacing: 6) {
                                ForEach(store.recentProjects) { item in
                                    Button {
                                        store.openProjectFromDisk(item.filePath)
                                    } label: {
                                        HStack {
                                            VStack(alignment: .leading, spacing: 2) {
                                                Text(item.name)
                                                    .font(.system(size: 13, weight: .semibold))
                                                    .foregroundStyle(p.textPrimary)
                                                Text(item.filePath)
                                                    .font(.system(size: 11))
                                                    .foregroundStyle(p.textMuted)
                                                    .lineLimit(1)
                                                    .truncationMode(.middle)
                                            }
                                            Spacer()
                                            Text(item.lastOpenedLabel)
                                                .font(.system(size: 11, weight: .medium))
                                                .foregroundStyle(p.accentCoral)
                                                .padding(.horizontal, 8)
                                                .padding(.vertical, 3)
                                                .background(Capsule().fill(p.accentCoralSubtle))
                                        }
                                        .padding(.horizontal, 12)
                                        .padding(.vertical, 9)
                                        .background(RoundedRectangle(cornerRadius: 8).fill(p.bgCard))
                                        .overlay(RoundedRectangle(cornerRadius: 8).stroke(p.borderHairline, lineWidth: 1))
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                        }
                        .frame(maxHeight: 280)
                    }
                }
            }
            .padding(28)
            .frame(maxWidth: 820)
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(p.bgSurface)
                    .background(VisualEffectGlassView(material: .hudWindow, blendingMode: .withinWindow, isDark: store.isDarkMode))
                    .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .stroke(p.borderHairline, lineWidth: 1)
            )
            .shadow(color: .black.opacity(0.45), radius: 24, y: 12)
            .padding(24)
        }
    }
}
