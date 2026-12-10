import SwiftUI

/// 可缩放、平移、全屏展开的贝塞尔叙事节点流程图画布。
struct FlowMapTabView: View {
    @Bindable var store: StudioMacStore
    @State private var dragStartOffset: CGSize?

    var body: some View {
        let p = store.palette
        ZStack {
            // 可交互画布层
            GeometryReader { _ in
                ZStack(alignment: .topLeading) {
                    // 贝塞尔连线层
                    Canvas { context, _ in
                        for edge in store.flowEdges {
                            var path = Path()
                            path.move(to: edge.start)
                            let sameColumn = abs(edge.start.x - edge.end.x) < 1.0
                            if sameColumn {
                                let dy = max(24.0, abs(edge.end.y - edge.start.y) * 0.45)
                                let dir = edge.end.y >= edge.start.y ? 1.0 : -1.0
                                path.addCurve(
                                    to: edge.end,
                                    control1: CGPoint(x: edge.start.x, y: edge.start.y + dy * dir),
                                    control2: CGPoint(x: edge.end.x, y: edge.end.y - dy * dir)
                                )
                            } else {
                                let dx = max(48.0, abs(edge.end.x - edge.start.x) * 0.48)
                                path.addCurve(
                                    to: edge.end,
                                    control1: CGPoint(x: edge.start.x + dx, y: edge.start.y),
                                    control2: CGPoint(x: edge.end.x - dx, y: edge.end.y)
                                )
                            }
                            context.stroke(
                                path,
                                with: .color(p.accentCoral.opacity(0.8)),
                                style: StrokeStyle(lineWidth: 2, lineCap: .round)
                            )
                        }
                    }

                    // 节点卡片层
                    ForEach(store.flowNodes) { node in
                        let isActive = node.fragmentId == store.currentFragmentId
                        Button {
                            store.selectFragment(node.fragmentId)
                            if store.isFlowFullscreen {
                                store.isFlowFullscreen = false
                            }
                        } label: {
                            VStack(alignment: .leading, spacing: 4) {
                                HStack {
                                    Text(node.name)
                                        .font(.system(size: 12, weight: .semibold))
                                        .foregroundStyle(p.textPrimary)
                                        .lineLimit(1)
                                    Spacer()
                                    Text("\(node.blockCount)")
                                        .font(.system(size: 10.5, weight: .bold))
                                        .foregroundStyle(p.accentCoral)
                                        .padding(.horizontal, 6)
                                        .padding(.vertical, 1)
                                        .background(Capsule().fill(p.accentCoralSubtle))
                                }
                                Text(node.fragmentId)
                                    .font(.system(size: 10.5, design: .monospaced))
                                    .foregroundStyle(p.textMuted)
                                    .lineLimit(1)
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 8)
                            .frame(width: 164, height: 58)
                            .background(RoundedRectangle(cornerRadius: 8).fill(p.bgHeader))
                            .overlay(
                                RoundedRectangle(cornerRadius: 8)
                                    .stroke(isActive ? p.accentCoral : p.borderHairline, lineWidth: isActive ? 1.5 : 1)
                            )
                        }
                        .buttonStyle(.plain)
                        .position(x: node.x + 82, y: node.y + 29)
                    }
                }
                .scaleEffect(store.flowZoom, anchor: .topLeading)
                .offset(store.flowOffset)
            }
            .clipped()
            .contentShape(Rectangle())
            .gesture(
                DragGesture()
                    .onChanged { value in
                        if dragStartOffset == nil {
                            dragStartOffset = store.flowOffset
                        }
                        let base = dragStartOffset ?? .zero
                        store.flowOffset = CGSize(
                            width: base.width + value.translation.width,
                            height: base.height + value.translation.height
                        )
                    }
                    .onEnded { _ in
                        dragStartOffset = nil
                    }
            )
            .gesture(
                MagnifyGesture()
                    .onChanged { value in
                        let next = store.flowZoom * value.magnification
                        store.flowZoom = min(2.5, max(0.35, next))
                    }
            )

            // 右上角缩放与全屏控制条
            VStack {
                HStack {
                    Spacer()
                    HStack(spacing: 6) {
                        Button("－") { store.zoomFlowMap(factor: 0.89) }
                        Text("\(Int(round(store.flowZoom * 100)))%")
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(p.textSecondary)
                            .frame(width: 40)
                        Button("＋") { store.zoomFlowMap(factor: 1.12) }
                        Button(store.t("flow.reset_view")) { store.resetFlowMapView() }
                        Button(store.t(store.isFlowFullscreen ? "flow.collapse" : "flow.expand")) {
                            store.isFlowFullscreen.toggle()
                        }
                    }
                    .buttonStyle(StudioPillButtonStyle(palette: p))
                    .padding(8)
                }
                Spacer()
                HStack {
                    Text(store.t("flow.pan_zoom_hint"))
                        .font(.system(size: 11))
                        .foregroundStyle(p.textMuted)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                    Spacer()
                }
            }
        }
        .background(RoundedRectangle(cornerRadius: 8).fill(p.bgCard))
        .overlay(RoundedRectangle(cornerRadius: 8).stroke(p.borderHairline, lineWidth: 1))
    }
}
