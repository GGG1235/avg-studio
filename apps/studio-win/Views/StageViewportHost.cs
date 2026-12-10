using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using AvgStudio.Win.State;

namespace AvgStudio.Win.Views;

/// <summary>
/// 承载独立 Win32 子窗口 `HWND` 的轻量宿主控件，将物理像素表面零拷贝移交给 Rust `wgpu`（DirectX 12 / Vulkan）直接绘制。
/// </summary>
public sealed partial class StageViewportHost : HwndHost
{
    private const int WsChild = 0x40000000;
    private const int WsVisible = 0x10000000;
    private const int WsClipSiblings = 0x04000000;

    private readonly StudioViewStore _store;
    private nint _childHwnd;

    public StageViewportHost(StudioViewStore store)
    {
        _store = store;
    }

    protected override HandleRef BuildWindowCore(HandleRef hwndParent)
    {
        uint width = (uint)Math.Max(1.0, ActualWidth);
        uint height = (uint)Math.Max(1.0, ActualHeight);

        _childHwnd = CreateWindowExW(
            0,
            "STATIC",
            string.Empty,
            WsChild | WsVisible | WsClipSiblings,
            0,
            0,
            (int)width,
            (int)height,
            hwndParent.Handle,
            nint.Zero,
            nint.Zero,
            nint.Zero);

        _store.AttachViewport(_childHwnd, width, height);
        _store.RenderViewport();
        return new HandleRef(this, _childHwnd);
    }

    protected override void OnRenderSizeChanged(SizeChangedInfo sizeInfo)
    {
        base.OnRenderSizeChanged(sizeInfo);
        if (_childHwnd == nint.Zero)
        {
            return;
        }

        DpiScale dpi = System.Windows.Media.VisualTreeHelper.GetDpi(this);
        uint physWidth = (uint)Math.Max(1.0, sizeInfo.NewSize.Width * dpi.DpiScaleX);
        uint physHeight = (uint)Math.Max(1.0, sizeInfo.NewSize.Height * dpi.DpiScaleY);
        _store.ResizeViewport(physWidth, physHeight);
        _store.RenderViewport();
    }

    protected override void DestroyWindowCore(HandleRef hwnd)
    {
        // 必须先通知 Rust 释放 `wgpu::Surface`，随后再销毁底层 Win32 子窗口，确保指针生命周期绝对安全。
        _store.DetachViewport();
        if (hwnd.Handle != nint.Zero)
        {
            _ = DestroyWindow(hwnd.Handle);
        }
        _childHwnd = nint.Zero;
    }

    [LibraryImport("user32.dll", EntryPoint = "CreateWindowExW", StringMarshalling = StringMarshalling.Utf16)]
    private static partial nint CreateWindowExW(
        int dwExStyle,
        string lpClassName,
        string lpWindowName,
        int dwStyle,
        int x,
        int y,
        int nWidth,
        int nHeight,
        nint hWndParent,
        nint hMenu,
        nint hInstance,
        nint lpParam);

    [LibraryImport("user32.dll", EntryPoint = "DestroyWindow")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool DestroyWindow(nint hWnd);
}
