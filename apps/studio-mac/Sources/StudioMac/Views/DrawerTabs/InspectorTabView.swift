import SwiftUI

/// 智能属性检查器标签页（说话人联想、多语言译文切换编辑、分支选项编辑器与 3×5 站位矩阵）。
struct InspectorTabView: View {
    @Bindable var store: StudioMacStore

    var body: some View {
        let p = store.palette
        ScrollView {
            HStack(alignment: .top, spacing: 14) {
                // 左栏：属性表单与分支选项编辑器
                VStack(alignment: .leading, spacing: 10) {
                    // 说话人 / 次要参数 + 历史联想下拉菜单
                    VStack(alignment: .leading, spacing: 4) {
                        HStack {
                            Text(store.t("inspector.field.speaker"))
                                .font(.system(size: 11.5, weight: .semibold))
                                .foregroundStyle(p.textSecondary)
                            Spacer()
                            if !store.speakerSuggestions.isEmpty {
                                Menu(store.t("panel.inspector.suggestions")) {
                                    ForEach(store.speakerSuggestions, id: \.self) { speaker in
                                        Button(speaker) {
                                            store.editSecondaryText = speaker
                                        }
                                    }
                                }
                                .menuStyle(.borderlessButton)
                                .font(.system(size: 11))
                                .foregroundStyle(p.accentCoral)
                            }
                        }
                        TextField("", text: $store.editSecondaryText)
                            .textFieldStyle(.plain)
                            .font(.system(size: 12))
                            .foregroundStyle(p.textPrimary)
                            .padding(.horizontal, 9)
                            .padding(.vertical, 6)
                            .background(RoundedRectangle(cornerRadius: 6).fill(p.bgInput))
                            .overlay(RoundedRectangle(cornerRadius: 6).stroke(p.borderHairline, lineWidth: 1))
                    }

                    // 独立译文语种选择器
                    HStack(spacing: 8) {
                        Text(store.t("inspector.field.script_locale"))
                            .font(.system(size: 11.5, weight: .semibold))
                            .foregroundStyle(p.textSecondary)

                        Picker("", selection: $store.scriptEditLocale) {
                            ForEach(store.scriptLocaleOptions, id: \.self) { loc in
                                Text(loc).tag(loc)
                            }
                        }
                        .labelsHidden()
                        .frame(width: 110)

                        TextField("ko-KR", text: $store.scriptEditLocale)
                            .textFieldStyle(.plain)
                            .font(.system(size: 11.5))
                            .foregroundStyle(p.textPrimary)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 4)
                            .frame(width: 84)
                            .background(RoundedRectangle(cornerRadius: 5).fill(p.bgInput))
                            .overlay(RoundedRectangle(cornerRadius: 5).stroke(p.borderHairline, lineWidth: 1))
                    }

                    // 正文 / 资源路径多行编辑框
                    VStack(alignment: .leading, spacing: 4) {
                        Text(store.inspectorTextFieldLabel)
                            .font(.system(size: 11.5, weight: .semibold))
                            .foregroundStyle(p.textSecondary)

                        TextEditor(text: $store.editPrimaryText)
                            .font(.system(size: 12))
                            .scrollContentBackground(.hidden)
                            .foregroundStyle(p.textPrimary)
                            .padding(6)
                            .frame(minHeight: 78, maxHeight: 110)
                            .background(RoundedRectangle(cornerRadius: 6).fill(p.bgInput))
                            .overlay(RoundedRectangle(cornerRadius: 6).stroke(p.borderHairline, lineWidth: 1))
                    }

                    // 分支选项可视化编辑器（仅当选中 branch 积木时显示）
                    if store.isBranchSelected {
                        VStack(alignment: .leading, spacing: 6) {
                            HStack {
                                Text(store.t("inspector.branch.title"))
                                    .font(.system(size: 11.5, weight: .semibold))
                                    .foregroundStyle(p.textSecondary)
                                Spacer()
                                Button(store.t("inspector.branch.add_option")) {
                                    store.addBranchOptionRow()
                                }
                                .buttonStyle(StudioPillButtonStyle(palette: p))
                            }

                            ForEach($store.editableBranchOptions) { $opt in
                                HStack(spacing: 6) {
                                    TextField("Label", text: $opt.label)
                                        .textFieldStyle(.plain)
                                        .font(.system(size: 11.5))
                                        .foregroundStyle(p.textPrimary)
                                        .padding(.horizontal, 7)
                                        .padding(.vertical, 5)
                                        .background(RoundedRectangle(cornerRadius: 5).fill(p.bgInput))
                                        .overlay(RoundedRectangle(cornerRadius: 5).stroke(p.borderHairline, lineWidth: 1))

                                    Picker("", selection: $opt.targetFragmentId) {
                                        ForEach(store.fragments) { frag in
                                            Text(frag.name).tag(frag.id)
                                        }
                                    }
                                    .labelsHidden()
                                    .frame(width: 120)

                                    Button("✕") {
                                        store.removeBranchOptionRow(id: opt.id)
                                    }
                                    .buttonStyle(StudioPillButtonStyle(palette: p))
                                    .disabled(store.editableBranchOptions.count <= 1)
                                }
                            }
                        }
                        .padding(8)
                        .background(RoundedRectangle(cornerRadius: 7).fill(p.bgCard))
                        .overlay(RoundedRectangle(cornerRadius: 7).stroke(p.borderHairline, lineWidth: 1))
                    }

                    Button(store.t("inspector.action.apply")) {
                        store.applyInspectorChanges()
                    }
                    .buttonStyle(StudioPrimaryCoralButtonStyle())
                    .disabled(store.selectedBlockId == nil)
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                // 右栏：在场角色指示 + 3×5 距离×站位矩阵
                VStack(alignment: .leading, spacing: 10) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(store.t("panel.inspector.onstage_characters"))
                            .font(.system(size: 11.5, weight: .semibold))
                            .foregroundStyle(p.textSecondary)
                        Text(store.onstageCharactersSummary)
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(p.textPrimary)
                            .padding(.horizontal, 9)
                            .padding(.vertical, 6)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(RoundedRectangle(cornerRadius: 6).fill(p.bgInput))
                            .overlay(RoundedRectangle(cornerRadius: 6).stroke(p.borderHairline, lineWidth: 1))
                    }

                    VStack(alignment: .leading, spacing: 6) {
                        Text(store.t("inspector.matrix.title"))
                            .font(.system(size: 11.5, weight: .semibold))
                            .foregroundStyle(p.textSecondary)

                        ForEach(StudioPresets.matrixRows) { row in
                            VStack(alignment: .leading, spacing: 3) {
                                Text(store.t(row.titleKey))
                                    .font(.system(size: 10.5, weight: .medium))
                                    .foregroundStyle(p.textMuted)
                                HStack(spacing: 4) {
                                    ForEach(row.cells) { cell in
                                        Button(store.t(cell.labelKey)) {
                                            store.applyStageMatrix(
                                                xPercent: cell.xPercent,
                                                yPercent: cell.yPercent,
                                                scale: cell.scale
                                            )
                                        }
                                        .buttonStyle(StudioMatrixCellButtonStyle(palette: p))
                                        .disabled(store.selectedBlockId == nil)
                                    }
                                }
                            }
                        }
                    }
                    .padding(10)
                    .background(RoundedRectangle(cornerRadius: 8).fill(p.bgCard))
                    .overlay(RoundedRectangle(cornerRadius: 8).stroke(p.borderHairline, lineWidth: 1))
                }
                .frame(width: 280)
            }
            .padding(10)
        }
    }
}
