import SwiftUI

/// 实时 GPU 镜头与后处理滤镜调色板标签页。
struct FiltersTabView: View {
    @Bindable var store: StudioMacStore

    var body: some View {
        let p = store.palette
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                filterSliderRow(title: store.t("filter.zoom"), value: $store.filterZoom, range: 0.6...1.8, p: p)
                filterSliderRow(title: store.t("filter.vignette"), value: $store.filterVignette, range: 0.0...1.0, p: p)
                filterSliderRow(title: store.t("filter.bloom"), value: $store.filterBloom, range: 0.0...1.0, p: p)
                filterSliderRow(title: store.t("filter.saturation"), value: $store.filterSaturation, range: 0.0...2.0, p: p)
                filterSliderRow(title: store.t("filter.temperature"), value: $store.filterTemperature, range: -1.0...1.0, p: p)

                HStack {
                    Spacer()
                    Button(store.t("filter.reset")) {
                        store.resetPreviewFilters()
                    }
                    .buttonStyle(StudioPillButtonStyle(palette: p))
                }
            }
            .padding(12)
        }
    }

    private func filterSliderRow(
        title: String,
        value: Binding<Double>,
        range: ClosedRange<Double>,
        p: StudioPalette
    ) -> some View {
        HStack(spacing: 12) {
            Text(title)
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(p.textSecondary)
                .frame(width: 110, alignment: .leading)

            Slider(value: value, in: range)
                .tint(p.accentCoral)
                .onChange(of: value.wrappedValue) { _, _ in
                    store.applyLiveCameraFilters()
                }

            Text(String(format: "%.2f", value.wrappedValue))
                .font(.system(size: 11.5, weight: .medium, design: .monospaced))
                .foregroundStyle(p.textPrimary)
                .frame(width: 48, alignment: .trailing)
        }
    }
}

/// 游戏内 SDF 毛玻璃 UI 皮肤实时自定义标签页。
struct UiSkinTabView: View {
    @Bindable var store: StudioMacStore

    var body: some View {
        let p = store.palette
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                // 主题强调色色块
                VStack(alignment: .leading, spacing: 6) {
                    Text(store.t("skin.accent_label"))
                        .font(.system(size: 11.5, weight: .semibold))
                        .foregroundStyle(p.textSecondary)

                    HStack(spacing: 8) {
                        ForEach(StudioPresets.skinAccentSwatches, id: \.self) { hex in
                            let selected = store.skinAccentHex.caseInsensitiveCompare(hex) == .orderedSame
                            Button {
                                store.setSkinAccent(hex)
                            } label: {
                                Circle()
                                    .fill(Color(hex: hex))
                                    .frame(width: 24, height: 24)
                                    .overlay(
                                        Circle()
                                            .stroke(Color.white, lineWidth: selected ? 2.5 : 0)
                                    )
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                // 对话框磨砂底色预设
                VStack(alignment: .leading, spacing: 6) {
                    Text(store.t("skin.bg_label"))
                        .font(.system(size: 11.5, weight: .semibold))
                        .foregroundStyle(p.textSecondary)

                    HStack(spacing: 8) {
                        ForEach(StudioPresets.skinBackdropPresets, id: \.titleKey) { preset in
                            let selected = store.skinBgHex.caseInsensitiveCompare(preset.bgHex) == .orderedSame
                            Button(store.t(preset.titleKey)) {
                                store.setSkinBackdrop(bgHex: preset.bgHex, textHex: preset.textHex)
                            }
                            .buttonStyle(StudioPillButtonStyle(palette: p, isActive: selected))
                        }
                    }
                }

                // 透明度与圆角半径滑块
                HStack(spacing: 12) {
                    Text(store.t("skin.opacity"))
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(p.textSecondary)
                        .frame(width: 120, alignment: .leading)
                    Slider(value: $store.skinOpacity, in: 0.30...1.0)
                        .tint(p.accentCoral)
                        .onChange(of: store.skinOpacity) { _, _ in store.applyInGameUiSkin() }
                    Text(String(format: "%.2f", store.skinOpacity))
                        .font(.system(size: 11.5, design: .monospaced))
                        .foregroundStyle(p.textPrimary)
                        .frame(width: 44, alignment: .trailing)
                }

                HStack(spacing: 12) {
                    Text(store.t("skin.radius"))
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(p.textSecondary)
                        .frame(width: 120, alignment: .leading)
                    Slider(value: $store.skinRadius, in: 0.0...28.0)
                        .tint(p.accentCoral)
                        .onChange(of: store.skinRadius) { _, _ in store.applyInGameUiSkin() }
                    Text(String(format: "%.0f px", store.skinRadius))
                        .font(.system(size: 11.5, design: .monospaced))
                        .foregroundStyle(p.textPrimary)
                        .frame(width: 44, alignment: .trailing)
                }

                HStack {
                    Spacer()
                    Button(store.t("skin.reset")) {
                        store.resetInGameUiSkin()
                    }
                    .buttonStyle(StudioPillButtonStyle(palette: p))
                }
            }
            .padding(12)
        }
    }
}
