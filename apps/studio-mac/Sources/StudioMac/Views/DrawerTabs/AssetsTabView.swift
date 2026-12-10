import SwiftUI

/// 工程素材库标签页（四语分类筛选胶囊 + 实时缩略图网格 + 点击一键插入剧本）。
struct AssetsTabView: View {
    @Bindable var store: StudioMacStore

    private let columns = [
        GridItem(.adaptive(minimum: 136, maximum: 152), spacing: 10)
    ]

    var body: some View {
        let p = store.palette
        VStack(alignment: .leading, spacing: 8) {
            // 分类筛选胶囊栏
            HStack(spacing: 6) {
                Button(store.assetCatAllLabel) { store.assetCategoryFilter = .all }
                    .buttonStyle(StudioPillButtonStyle(palette: p, isActive: store.assetCategoryFilter == .all))
                Button(store.assetCatBgLabel) { store.assetCategoryFilter = .bg }
                    .buttonStyle(StudioPillButtonStyle(palette: p, isActive: store.assetCategoryFilter == .bg))
                Button(store.assetCatCharacterLabel) { store.assetCategoryFilter = .character }
                    .buttonStyle(StudioPillButtonStyle(palette: p, isActive: store.assetCategoryFilter == .character))
                Button(store.assetCatAudioLabel) { store.assetCategoryFilter = .audio }
                    .buttonStyle(StudioPillButtonStyle(palette: p, isActive: store.assetCategoryFilter == .audio))

                Spacer()

                Text(store.t("assets.insert_hint"))
                    .font(.system(size: 11))
                    .foregroundStyle(p.textMuted)
            }

            if store.filteredAssetTiles.isEmpty {
                Text(store.t("assets.empty"))
                    .font(.system(size: 12))
                    .foregroundStyle(p.textMuted)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    LazyVGrid(columns: columns, spacing: 10) {
                        ForEach(store.filteredAssetTiles) { tile in
                            Button {
                                store.insertAssetTile(tile)
                            } label: {
                                VStack(alignment: .leading, spacing: 5) {
                                    ZStack(alignment: .topTrailing) {
                                        RoundedRectangle(cornerRadius: 6)
                                            .fill(p.bgInput)
                                            .frame(height: 72)

                                        if let img = tile.thumbnail {
                                            Image(nsImage: img)
                                                .resizable()
                                                .scaledToFit()
                                                .frame(maxWidth: .infinity, maxHeight: 72)
                                                .clipped()
                                                .cornerRadius(6)
                                        } else {
                                            Image(systemName: iconForBadge(tile.kindBadge))
                                                .font(.system(size: 22))
                                                .foregroundStyle(p.textMuted)
                                                .frame(maxWidth: .infinity, maxHeight: 72)
                                        }

                                        Text(tile.kindBadge)
                                            .font(.system(size: 9.5, weight: .bold))
                                            .foregroundStyle(Color.white)
                                            .padding(.horizontal, 5)
                                            .padding(.vertical, 2)
                                            .background(Capsule().fill(p.accentCoral.opacity(0.9)))
                                            .padding(4)
                                    }

                                    Text(tile.fileName)
                                        .font(.system(size: 11.5, weight: .medium))
                                        .foregroundStyle(p.textPrimary)
                                        .lineLimit(1)
                                        .truncationMode(.middle)

                                    Text(tile.sizeLabel)
                                        .font(.system(size: 10))
                                        .foregroundStyle(p.textMuted)
                                }
                                .padding(7)
                                .background(RoundedRectangle(cornerRadius: 8).fill(p.bgCard))
                                .overlay(RoundedRectangle(cornerRadius: 8).stroke(p.borderHairline, lineWidth: 1))
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.vertical, 2)
                }
            }
        }
        .padding(10)
    }

    private func iconForBadge(_ badge: String) -> String {
        switch badge {
        case "BGM", "VOICE", "SFX": return "waveform"
        case "3D": return "cube.transparent"
        default: return "photo"
        }
    }
}
