//! 面向 Windows (C# P/Invoke) 与 macOS (Swift C Interop) 的无状态跨语言 FFI 边界。
//!
//! 设计要点：
//! 1. 仓库内唯一向外部 C-ABI 暴露裸指针与窗口句柄直通的边界模块，所有不安全块均附带中文 `SAFETY` 前提说明。
//! 2. 支持将宿主原生子窗口（Win32 `HWND` / AppKit `NSView*`）直接挂载至 `StageGpuRenderer` 实现零拷贝 60fps 舞台渲染。

use avg_stage::StageGpuRenderer;
use avg_studio_core::{EditorCommand, StudioCore, StudioDelta};
use serde::Serialize;
use std::collections::HashSet;
use std::ffi::{CStr, CString, c_char, c_void};
use std::fs;
use std::path::Path;
use std::ptr;

/// 暴露给 C# 与 Swift 持有的不透明 Studio 内核句柄。
pub struct AvgStudioHandle {
    core: StudioCore,
    renderer: Option<StageGpuRenderer>,
    failed_media_uris: HashSet<String>,
}

#[derive(Serialize)]
struct FfiResultEnvelope<T: Serialize> {
    ok: bool,
    data: Option<T>,
    error: Option<String>,
}

/// 创建并初始化一个默认激活 `zh-CN` 语言的 Studio 核心实例句柄。
#[unsafe(no_mangle)]
pub extern "C" fn avg_studio_create() -> *mut AvgStudioHandle {
    Box::into_raw(Box::new(AvgStudioHandle {
        core: StudioCore::new(),
        renderer: None,
        failed_media_uris: HashSet::new(),
    }))
}

/// 销毁 Studio 核心句柄并回收其底层内存与 GPU 表面。
///
/// # Safety
/// `handle` 必须是由 `avg_studio_create` 返回的有效独占指针，或为空指针；销毁后调用方不得再次解引用。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn avg_studio_destroy(handle: *mut AvgStudioHandle) {
    if handle.is_null() {
        return;
    }
    // SAFETY: 调用方遵守独占所有权契约，且前面已排除空指针，先释放 GPU 表面再释放内核。
    unsafe {
        drop(Box::from_raw(handle));
    }
}

/// 挂载 Windows 原生子窗口 `HWND` 至内置 `wgpu` 舞台渲染器。
///
/// # Safety
/// `handle` 必须为有效独占句柄；`hwnd` 必须为当前进程内有效的 Win32 窗口句柄且在解绑前保持存活。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn avg_studio_attach_win32_viewport(
    handle: *mut AvgStudioHandle,
    hwnd: isize,
    width: u32,
    height: u32,
) -> bool {
    if handle.is_null() || hwnd == 0 {
        return false;
    }
    // SAFETY: 已校验 `handle` 与 `hwnd` 非空，UI 主线程独占访问句柄且宿主保证窗口存活。
    let studio = unsafe { &mut *handle };
    // SAFETY: `hwnd` 由宿主 `HwndHost` 创建并在销毁前调用 `avg_studio_detach_viewport`。
    match unsafe { StageGpuRenderer::attach_win32_hwnd(hwnd, width, height) } {
        Ok(gpu_renderer) => {
            studio.renderer = Some(gpu_renderer);
            true
        }
        Err(_) => false,
    }
}

/// 挂载 macOS 原生 `NSView*`（承载 `CAMetalLayer`）至内置 `wgpu` 舞台渲染器。
///
/// # Safety
/// `handle` 必须为有效独占句柄；`ns_view_ptr` 必须指向存活的 `NSView` 实例。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn avg_studio_attach_macos_viewport(
    handle: *mut AvgStudioHandle,
    ns_view_ptr: *mut c_void,
    width: u32,
    height: u32,
) -> bool {
    if handle.is_null() || ns_view_ptr.is_null() {
        return false;
    }
    // SAFETY: 已排除空指针，UI 主线程串行访问且宿主视图保证存活。
    let studio = unsafe { &mut *handle };
    // SAFETY: `ns_view_ptr` 由 Swift `NSViewRepresentable` 提供并在销毁前显式解绑。
    match unsafe { StageGpuRenderer::attach_macos_ns_view(ns_view_ptr, width, height) } {
        Ok(gpu_renderer) => {
            studio.renderer = Some(gpu_renderer);
            true
        }
        Err(_) => false,
    }
}

/// 通知内置 `wgpu` 渲染器调整视口物理像素分辨率。
///
/// # Safety
/// `handle` 必须为有效独占句柄或空指针。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn avg_studio_resize_viewport(
    handle: *mut AvgStudioHandle,
    width: u32,
    height: u32,
) {
    if handle.is_null() {
        return;
    }
    // SAFETY: 已排除空指针，UI 主线程独占访问。
    let studio = unsafe { &mut *handle };
    if let Some(renderer) = &mut studio.renderer {
        renderer.resize(width, height);
    }
}

/// 驱动内置 `wgpu` 渲染器将当前 `StudioCore::active_stage` 绘制到已挂载的原生窗口表面。
///
/// # Safety
/// `handle` 必须为有效独占句柄或空指针。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn avg_studio_render_viewport(handle: *mut AvgStudioHandle) -> bool {
    if handle.is_null() {
        return false;
    }
    // SAFETY: 已排除空指针，UI 主线程串行渲染调用。
    let studio = unsafe { &mut *handle };
    let Some(renderer) = &mut studio.renderer else {
        return false;
    };
    let stage = studio.core.active_stage();
    if let Some(root) = studio.core.project_root_dir() {
        sync_stage_textures_from_dir(renderer, root, stage, &mut studio.failed_media_uris);
    }
    renderer.render_surface_frame(stage).is_ok()
}

fn sync_stage_textures_from_dir(
    renderer: &mut StageGpuRenderer,
    root: &Path,
    stage: &avg_stage::StageState,
    failed: &mut HashSet<String>,
) {
    let mut try_load = |uri: &str| {
        if uri.is_empty() || renderer.has_cached_texture(uri) || failed.contains(uri) {
            return;
        }
        let normalized = uri.trim_start_matches('/').replace('\\', "/");
        if let Ok(bytes) = fs::read(root.join(&normalized)) {
            if renderer.upload_image_bytes(uri, &bytes).is_err() {
                failed.insert(uri.to_owned());
            }
        } else {
            failed.insert(uri.to_owned());
        }
    };

    if let Some(bg_uri) = stage.background_uri.as_deref() {
        try_load(bg_uri);
    }
    for layer in &stage.parallax_layers {
        try_load(&layer.image_uri);
    }
    for portrait in &stage.portraits {
        try_load(&portrait.portrait_uri);
    }
}

/// 在宿主子窗口销毁前显式解绑并释放 `wgpu::Surface`。
///
/// # Safety
/// `handle` 必须为有效独占句柄或空指针。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn avg_studio_detach_viewport(handle: *mut AvgStudioHandle) {
    if handle.is_null() {
        return;
    }
    // SAFETY: 已排除空指针，UI 主线程串行解绑。
    let studio = unsafe { &mut *handle };
    studio.renderer = None;
}

/// 获取当前激活的界面语言代码（如 `"zh-CN"` 或 `"en-US"`）。
///
/// # Safety
/// `handle` 必须为指向有效 `AvgStudioHandle` 的非空指针；返回值须由 `avg_string_free` 释放。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn avg_studio_current_locale(handle: *const AvgStudioHandle) -> *mut c_char {
    if handle.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: 已检查 `handle` 非空，在单线程 UI 控制器调用期内只读借用安全。
    let studio = unsafe { &*handle };
    into_c_string_ptr(studio.core.i18n().current_locale())
}

/// 按语义键查询当前激活语言下的译文字符串。
///
/// # Safety
/// `handle` 必须为有效句柄指针，`key_utf8` 必须是以 `\0` 结尾的合法 UTF-8 C 字符串指针。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn avg_studio_translate(
    handle: *const AvgStudioHandle,
    key_utf8: *const c_char,
) -> *mut c_char {
    if handle.is_null() || key_utf8.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: 调用方保证 `handle` 与以 NUL 结尾的 `key_utf8` 在本次同步调用期间均有效。
    let (studio, key_cstr) = unsafe { (&*handle, CStr::from_ptr(key_utf8)) };
    let Ok(key) = key_cstr.to_str() else {
        return ptr::null_mut();
    };
    let translated = studio.core.i18n().t(key);
    into_c_string_ptr(&translated)
}

/// 向内核分发一条 JSON 编码的 `EditorCommand`，并返回包含增量 `StudioDelta` 的 JSON 结果信封。
///
/// # Safety
/// `handle` 必须为有效独占可变指针，`command_json_utf8` 必须是以 `\0` 结尾的合法 UTF-8 C 字符串。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn avg_studio_dispatch_command_json(
    handle: *mut AvgStudioHandle,
    command_json_utf8: *const c_char,
) -> *mut c_char {
    if handle.is_null() || command_json_utf8.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: 已排除空指针；原生 UI 主线程串行调用保证 `handle` 可变借用独占且字符串指针有效。
    let (studio, cmd_cstr) = unsafe { (&mut *handle, CStr::from_ptr(command_json_utf8)) };

    let envelope: FfiResultEnvelope<StudioDelta> = match cmd_cstr.to_str() {
        Err(err) => FfiResultEnvelope {
            ok: false,
            data: None,
            error: Some(err.to_string()),
        },
        Ok(raw_cmd) => match serde_json::from_str::<EditorCommand>(raw_cmd) {
            Err(err) => FfiResultEnvelope {
                ok: false,
                data: None,
                error: Some(err.to_string()),
            },
            Ok(cmd) => match studio.core.dispatch(cmd) {
                Ok(delta) => FfiResultEnvelope {
                    ok: true,
                    data: Some(delta),
                    error: None,
                },
                Err(err) => FfiResultEnvelope {
                    ok: false,
                    data: None,
                    error: Some(err.to_string()),
                },
            },
        },
    };

    let json = serde_json::to_string(&envelope).expect("serializing FfiResultEnvelope cannot fail");
    into_c_string_ptr(&json)
}

/// 导出初始工作区完整快照 JSON（仅在窗口初次挂载或切换工程时调用一次）。
///
/// # Safety
/// `handle` 必须为有效句柄指针；返回值须由 `avg_string_free` 释放。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn avg_studio_snapshot_json(handle: *const AvgStudioHandle) -> *mut c_char {
    if handle.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: 已检查 `handle` 非空，同步调用期内只读借用安全。
    let studio = unsafe { &*handle };
    let snapshot = studio.core.snapshot();
    let json = serde_json::to_string(&snapshot).expect("serializing StudioSnapshot cannot fail");
    into_c_string_ptr(&json)
}

/// 释放由 `avg_studio_*` 系列函数分配的 C 字符串。
///
/// # Safety
/// `ptr` 必须是由本模块 `CString::into_raw` 分配的指针，或为空指针；严禁重复释放。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn avg_string_free(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    // SAFETY: 指针来源于 `CString::into_raw` 且已排除空指针，安全回收内存。
    unsafe {
        drop(CString::from_raw(ptr));
    }
}

fn into_c_string_ptr(text: &str) -> *mut c_char {
    let sanitized = text.replace('\0', "");
    CString::new(sanitized)
        .expect("NUL-sanitized string must convert to CString")
        .into_raw()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_lifecycle_translation_and_locale_switch_roundtrip() {
        let handle = avg_studio_create();
        assert!(!handle.is_null());

        let key = CString::new("menu.file").unwrap();
        // SAFETY: 测试内单线程持有刚创建的合法句柄与 CString。
        unsafe {
            let zh_ptr = avg_studio_translate(handle, key.as_ptr());
            let zh_str = CStr::from_ptr(zh_ptr).to_str().unwrap().to_owned();
            avg_string_free(zh_ptr);
            assert_eq!(zh_str, "文件");

            let switch_cmd = CString::new(r#"{"cmd":"set_locale","locale":"en-US"}"#).unwrap();
            let resp_ptr = avg_studio_dispatch_command_json(handle, switch_cmd.as_ptr());
            let resp_str = CStr::from_ptr(resp_ptr).to_str().unwrap().to_owned();
            avg_string_free(resp_ptr);
            assert!(resp_str.contains(r#""ok":true"#));

            let en_ptr = avg_studio_translate(handle, key.as_ptr());
            let en_str = CStr::from_ptr(en_ptr).to_str().unwrap().to_owned();
            avg_string_free(en_ptr);
            assert_eq!(en_str, "File");

            avg_studio_destroy(handle);
        }
    }
}
