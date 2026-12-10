using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;

namespace AvgStudio.Win.Interop;

/// <summary>
/// Windows 11 原生 DWM 深色标题栏与毛玻璃（Acrylic / Mica）系统背景材质挂载器。
/// 在旧版 Windows 10 上自动静默跳过，绝不抛出异常。
/// </summary>
internal static class Win11Backdrop
{
    private const int DwmwaUseImmersiveDarkMode = 20;
    private const int DwmwaSystemBackdropType = 38;
    private const int DwmsbtMainWindowMica = 2;
    private const int DwmsbtTransientAcrylic = 3;

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(nint hwnd, int attr, ref int attrValue, int attrSize);

    /// <summary>
    /// 为目标 WPF 窗口动态切换深色/浅色原生标题栏与系统级毛玻璃半透明材质。
    /// </summary>
    public static void ApplyGlassBackdrop(Window window, bool isDark)
    {
        nint hwnd = new WindowInteropHelper(window).Handle;
        if (hwnd == nint.Zero)
        {
            return;
        }

        int useDark = isDark ? 1 : 0;
        _ = DwmSetWindowAttribute(hwnd, DwmwaUseImmersiveDarkMode, ref useDark, sizeof(int));

        // 优先尝试 Acrylic 毛玻璃材质，不支持时平滑回退到 Mica。
        int acrylic = DwmsbtTransientAcrylic;
        if (DwmSetWindowAttribute(hwnd, DwmwaSystemBackdropType, ref acrylic, sizeof(int)) != 0)
        {
            int mica = DwmsbtMainWindowMica;
            _ = DwmSetWindowAttribute(hwnd, DwmwaSystemBackdropType, ref mica, sizeof(int));
        }
    }
}
