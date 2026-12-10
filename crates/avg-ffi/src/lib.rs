//! 面向 Windows (C# P/Invoke) 与 macOS (Swift C Interop) 的无状态跨语言 FFI 边界。
//!
//! 设计要点：
//! 1. 仓库内唯一允许存在 `unsafe` 指针转换的边界模块，所有不安全块均附带中文 `SAFETY` 前提说明。
//! 2. 所有由 Rust 分配并返回给宿主外壳的 UTF-8 C 字符串，必须且只能调用 `avg_string_free` 释放。

use avg_studio_core::{EditorCommand, StudioCore, StudioDelta};
use serde::Serialize;
use std::ffi::{CStr, CString, c_char};
use std::ptr;

/// 暴露给 C# 与 Swift 持有的不透明 Studio 内核句柄。
pub struct AvgStudioHandle {
    core: StudioCore,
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
    }))
}

/// 销毁 Studio 核心句柄并回收其底层内存。
///
/// # Safety
/// `handle` 必须是由 `avg_studio_create` 返回的有效独占指针，或为空指针；销毁后调用方不得再次解引用。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn avg_studio_destroy(handle: *mut AvgStudioHandle) {
    if handle.is_null() {
        return;
    }
    // SAFETY: 调用方遵守独占所有权契约，且前面已排除空指针，因此可安全还原为 Box 释放。
    unsafe {
        drop(Box::from_raw(handle));
    }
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
    // 剔除内部意外的 `\0` 字节以确保跨 FFI 传递的 C 字符串永不发生截断恐慌。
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
