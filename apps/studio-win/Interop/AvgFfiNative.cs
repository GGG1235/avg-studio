using System.Runtime.InteropServices;

namespace AvgStudio.Win.Interop;

/// <summary>
/// 与 Rust `avg-ffi` 动态库通信的原生 C-ABI 绑定层（含 Win32 子窗口句柄直通 `wgpu` 接口）。
/// </summary>
internal static partial class AvgFfiNative
{
    private const string DllName = "avg_ffi";

    [LibraryImport(DllName, EntryPoint = "avg_studio_create")]
    internal static partial nint Create();

    [LibraryImport(DllName, EntryPoint = "avg_studio_destroy")]
    internal static partial void Destroy(nint handle);

    [LibraryImport(DllName, EntryPoint = "avg_studio_current_locale")]
    private static partial nint CurrentLocaleRaw(nint handle);

    [LibraryImport(DllName, EntryPoint = "avg_studio_translate", StringMarshalling = StringMarshalling.Utf8)]
    private static partial nint TranslateRaw(nint handle, string keyUtf8);

    [LibraryImport(DllName, EntryPoint = "avg_studio_dispatch_command_json", StringMarshalling = StringMarshalling.Utf8)]
    private static partial nint DispatchCommandRaw(nint handle, string commandJsonUtf8);

    [LibraryImport(DllName, EntryPoint = "avg_studio_snapshot_json")]
    private static partial nint SnapshotJsonRaw(nint handle);

    [LibraryImport(DllName, EntryPoint = "avg_studio_attach_win32_viewport")]
    [return: MarshalAs(UnmanagedType.I1)]
    internal static partial bool AttachWin32Viewport(nint handle, nint hwnd, uint width, uint height);

    [LibraryImport(DllName, EntryPoint = "avg_studio_resize_viewport")]
    internal static partial void ResizeViewport(nint handle, uint width, uint height);

    [LibraryImport(DllName, EntryPoint = "avg_studio_render_viewport")]
    [return: MarshalAs(UnmanagedType.I1)]
    internal static partial bool RenderViewport(nint handle);

    [LibraryImport(DllName, EntryPoint = "avg_studio_detach_viewport")]
    internal static partial void DetachViewport(nint handle);

    [LibraryImport(DllName, EntryPoint = "avg_string_free")]
    private static partial void FreeString(nint ptr);

    internal static string CurrentLocale(nint handle) => ConsumeRustString(CurrentLocaleRaw(handle));

    internal static string Translate(nint handle, string key) => ConsumeRustString(TranslateRaw(handle, key));

    internal static string DispatchCommandJson(nint handle, string commandJson) =>
        ConsumeRustString(DispatchCommandRaw(handle, commandJson));

    internal static string SnapshotJson(nint handle) => ConsumeRustString(SnapshotJsonRaw(handle));

    private static string ConsumeRustString(nint ptr)
    {
        if (ptr == nint.Zero)
        {
            return string.Empty;
        }

        try
        {
            return Marshal.PtrToStringUTF8(ptr) ?? string.Empty;
        }
        finally
        {
            FreeString(ptr);
        }
    }
}
