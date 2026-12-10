import AppKit
import QuartzCore
import SwiftUI

/// 承载 `CAMetalLayer` 并自动同步窗口缩放与 Retina 物理像素的原生 AppKit 视图宿主。
final class MetalHostNSView: NSView {
    weak var store: StudioMacStore?
    private var attached = false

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
        if window != nil && !attached {
            attached = true
            store?.attachMacOSViewport(self)
        }
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        guard window != nil else { return }
        let scale = window?.backingScaleFactor ?? 2.0
        store?.resizeMacOSViewport(
            width: UInt32(max(1.0, newSize.width * scale)),
            height: UInt32(max(1.0, newSize.height * scale))
        )
    }
}

/// 将 AppKit `CAMetalLayer` 视图桥接到 SwiftUI 布局树。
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
