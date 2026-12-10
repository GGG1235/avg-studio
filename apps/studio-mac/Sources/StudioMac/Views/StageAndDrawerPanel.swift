import SwiftUI

/// 右上实时 `wgpu` Metal 舞台预览区（含从头预览 / 步进 / 回退控制栏）。
struct StageViewportPanel: View {
    @Bindable var store: StudioMacStore

    var body: some View {
        let p = store.palette
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text(store.t("panel.stage.title"))
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(p.textPrimary)
                    .lineLimit(1)

                Text(store.t("panel.stage.live_badge"))
                    .font(.system(size: 10.5, weight: .semibold))
                    .foregroundStyle(p.accentCoral)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background(Capsule().fill(p.accentCoralSubtle))

                Spacer()

                HStack(spacing: 6) {
                    Button(store.t("toolbar.play")) {
                        store.playFromStart()
                    }
                    .buttonStyle(StudioPrimaryCoralButtonStyle())

                    Button(store.t("toolbar.step")) {
                        store.stepPreview()
                    }
                    .buttonStyle(StudioPillButtonStyle(palette: p))

                    Button(store.t("toolbar.rollback")) {
                        store.rollbackPreview()
                    }
                    .buttonStyle(StudioPillButtonStyle(palette: p))
                }
            }

            MetalStageHostView(store: store)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Color(hex: "#08090D"))
                .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .stroke(p.borderHairline, lineWidth: 1)
                )
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(p.bgSurface))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).stroke(p.borderHairline, lineWidth: 1))
    }
}

/// 右下五标签毛玻璃功能抽屉（检查器 / 镜头滤镜 / 叙事地图 / 素材库 / 游戏 UI 皮肤）。
struct DrawerTabsPanel: View {
    @Bindable var store: StudioMacStore

    var body: some View {
        let p = store.palette
        VStack(spacing: 0) {
            // 顶部标签栏（选中态底部 2px 珊瑚红指示条）
            HStack(spacing: 4) {
                tabButton(.inspector, titleKey: "tab.inspector", p: p)
                tabButton(.filters, titleKey: "tab.filters", p: p)
                tabButton(.flowMap, titleKey: "tab.flow_map", p: p)
                tabButton(.assets, titleKey: "tab.assets", p: p)
                tabButton(.uiSkin, titleKey: "tab.ui_skin", p: p)
                Spacer()
            }
            .padding(.horizontal, 10)
            .padding(.top, 6)
            .overlay(alignment: .bottom) {
                Rectangle().fill(p.borderHairline).frame(height: 1)
            }

            // 内容区
            Group {
                switch store.activeTab {
                case .inspector:
                    InspectorTabView(store: store)
                case .filters:
                    FiltersTabView(store: store)
                case .flowMap:
                    FlowMapTabView(store: store)
                case .assets:
                    AssetsTabView(store: store)
                case .uiSkin:
                    UiSkinTabView(store: store)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(p.bgSurface))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).stroke(p.borderHairline, lineWidth: 1))
    }

    private func tabButton(_ tab: StudioDrawerTab, titleKey: String, p: StudioPalette) -> some View {
        let selected = store.activeTab == tab
        return Button {
            store.activeTab = tab
        } label: {
            VStack(spacing: 5) {
                Text(store.t(titleKey))
                    .font(.system(size: 12, weight: selected ? .semibold : .medium))
                    .foregroundStyle(selected ? p.textPrimary : p.textSecondary)
                Rectangle()
                    .fill(selected ? p.accentCoral : Color.clear)
                    .frame(height: 2)
            }
            .padding(.horizontal, 10)
            .padding(.top, 4)
        }
        .buttonStyle(.plain)
    }
}
