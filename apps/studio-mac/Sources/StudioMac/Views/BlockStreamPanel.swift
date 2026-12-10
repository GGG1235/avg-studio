import SwiftUI

/// 左侧剧本积木编排流面板（片段标签切换、实时搜索、快捷插入与虚拟化卡片列表）。
struct BlockStreamPanel: View {
    @Bindable var store: StudioMacStore

    var body: some View {
        let p = store.palette
        VStack(alignment: .leading, spacing: 8) {
            // 顶部标题与撤销重做
            HStack(spacing: 8) {
                Text(store.t("panel.blocks.title"))
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(p.textPrimary)

                Text(store.blockCountLabel)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(p.textSecondary)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background(Capsule().fill(p.bgSurfaceElevated))

                Spacer()

                Button("↶") { store.undo() }
                    .buttonStyle(StudioPillButtonStyle(palette: p))
                    .disabled(store.undoCount == 0)

                Button("↷") { store.redo() }
                    .buttonStyle(StudioPillButtonStyle(palette: p))
                    .disabled(store.redoCount == 0)
            }

            // 多片段切换条 + 新建片段
            HStack(spacing: 6) {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 5) {
                        ForEach(store.fragments) { frag in
                            Button(frag.name) {
                                store.selectFragment(frag.id)
                            }
                            .buttonStyle(StudioPillButtonStyle(palette: p, isActive: frag.isActive))
                        }
                    }
                }

                Button(store.t("blocks.new_fragment")) {
                    store.createNewFragment()
                }
                .buttonStyle(StudioPillButtonStyle(palette: p))
            }

            // 实时搜索框
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass")
                    .font(.system(size: 11.5))
                    .foregroundStyle(p.textMuted)
                TextField(store.t("blocks.search_placeholder"), text: $store.blockSearchQuery)
                    .textFieldStyle(.plain)
                    .font(.system(size: 12))
                    .foregroundStyle(p.textPrimary)
                if !store.blockSearchQuery.isEmpty {
                    Button("✕") {
                        store.blockSearchQuery = ""
                    }
                    .buttonStyle(.plain)
                    .font(.system(size: 11))
                    .foregroundStyle(p.textMuted)
                }
            }
            .padding(.horizontal, 9)
            .padding(.vertical, 6)
            .background(RoundedRectangle(cornerRadius: 6).fill(p.bgInput))
            .overlay(RoundedRectangle(cornerRadius: 6).stroke(p.borderHairline, lineWidth: 1))

            // 快捷插入胶囊栏
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 5) {
                    Button(store.t("toolbar.add_dialogue")) { store.insertStandardBlock("dialogue") }
                    Button(store.t("toolbar.add_scene")) { store.insertStandardBlock("scene") }
                    Button(store.t("toolbar.add_character")) { store.insertStandardBlock("characterStage") }
                    Button(store.t("toolbar.add_branch")) { store.insertStandardBlock("branch") }
                    Button(store.t("toolbar.add_sound")) { store.insertStandardBlock("sound") }
                    Button(store.t("toolbar.add_particle")) { store.insertStandardBlock("particle") }
                }
                .buttonStyle(StudioPillButtonStyle(palette: p))
            }

            // 虚拟化积木卡片流
            ScrollView {
                LazyVStack(spacing: 5) {
                    ForEach(store.blocks) { block in
                        BlockCardRowView(
                            block: block,
                            isSelected: store.selectedBlockId == block.id,
                            palette: p,
                            onSelect: {
                                store.selectedBlockId = block.id
                                store.playFromSelected()
                            },
                            onMoveUp: { store.moveBlock(id: block.id, delta: -1) },
                            onMoveDown: { store.moveBlock(id: block.id, delta: 1) },
                            onDelete: { store.removeBlock(id: block.id) }
                        )
                        .contextMenu {
                            Button(store.t("ctx.preview_here")) {
                                store.selectedBlockId = block.id
                                store.playFromSelected()
                            }
                            Divider()
                            Button(store.t("ctx.move_up")) { store.moveBlock(id: block.id, delta: -1) }
                            Button(store.t("ctx.move_down")) { store.moveBlock(id: block.id, delta: 1) }
                            Divider()
                            Button(store.t("ctx.delete"), role: .destructive) { store.removeBlock(id: block.id) }
                        }
                    }
                }
                .padding(.vertical, 2)
            }
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(p.bgSurface))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).stroke(p.borderHairline, lineWidth: 1))
    }
}

/// 单条剧本积木卡片（左侧色条 + 序号 + 圆形头像徽章 + 标题/文本 + 行内排序删除）。
private struct BlockCardRowView: View {
    let block: BlockListItem
    let isSelected: Bool
    let palette: StudioPalette
    let onSelect: () -> Void
    let onMoveUp: () -> Void
    let onMoveDown: () -> Void
    let onDelete: () -> Void

    @State private var isHovering = false

    var body: some View {
        let accent = Color(hex: block.accentHex)
        HStack(spacing: 8) {
            // 3px 类型色条
            RoundedRectangle(cornerRadius: 1.5)
                .fill(accent)
                .frame(width: 3, height: 34)

            // 序号
            Text(block.indexLabel)
                .font(.system(size: 10.5, weight: .semibold, design: .monospaced))
                .foregroundStyle(palette.textMuted)
                .frame(width: 20, alignment: .leading)

            // 26x26 圆形头像徽章
            ZStack {
                Circle()
                    .fill(accent.opacity(0.22))
                Text(block.avatarInitial)
                    .font(.system(size: 11, weight: .bold))
                    .foregroundStyle(accent)
            }
            .frame(width: 26, height: 26)

            // 文案内容
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(block.displayTitle)
                        .font(.system(size: 11.5, weight: .semibold))
                        .foregroundStyle(accent)
                    if !block.secondaryText.isEmpty {
                        Text(block.secondaryText)
                            .font(.system(size: 11.5, weight: .medium))
                            .foregroundStyle(palette.textSecondary)
                            .lineLimit(1)
                    }
                }
                Text(block.primaryText)
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textPrimary)
                    .lineLimit(2)
                    .truncationMode(.tail)
            }

            Spacer(minLength: 4)

            // 行内微操作按钮
            HStack(spacing: 3) {
                Button("↑", action: onMoveUp)
                Button("↓", action: onMoveDown)
                Button("×", action: onDelete)
            }
            .buttonStyle(MicroIconButtonStyle(palette: palette))
            .opacity(isHovering || isSelected ? 1.0 : 0.45)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .background(
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .fill(isSelected ? palette.accentCoralSubtle : (isHovering ? palette.bgCardHover : palette.bgCard))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .stroke(isSelected ? palette.accentCoral.opacity(0.85) : palette.borderHairline, lineWidth: 1)
        )
        .contentShape(Rectangle())
        .onTapGesture(perform: onSelect)
        .onHover { hovering in isHovering = hovering }
    }
}

private struct MicroIconButtonStyle: ButtonStyle {
    let palette: StudioPalette

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(palette.textSecondary)
            .frame(width: 22, height: 22)
            .background(
                RoundedRectangle(cornerRadius: 4, style: .continuous)
                    .fill(configuration.isPressed ? palette.bgSurfaceElevated.opacity(1.5) : palette.bgSurfaceElevated)
            )
    }
}
