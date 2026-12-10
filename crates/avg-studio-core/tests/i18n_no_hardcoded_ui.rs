//! 注释感知的零硬编码 UI 字符串自动化门禁测试。
//!
//! 设计目的：
//! 本项目强制要求全部代码注释使用简体中文（`//`、`///`、`//!`、`/* */`），
//! 同时严禁在 Rust 业务源码、C# 原生壳与 Swift 原生壳的字符串字面量中硬编码中文界面文案（所有文案必须走 `i18n/locales/`）。
//! 因此本测试先在词法层剥离注释（仅扫描非测试生产代码区域的字符串字面量），确保零硬编码中文 UI 泄露。

use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn production_sources_contain_zero_hardcoded_cjk_string_literals() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("必须能定位到仓库根目录")
        .to_path_buf();

    let scan_roots = [
        workspace_root.join("crates"),
        workspace_root.join("apps").join("studio-win"),
        workspace_root.join("apps").join("studio-mac"),
    ];

    let mut violations = Vec::new();
    for root in &scan_roots {
        if root.exists() {
            collect_violations(root, &mut violations);
        }
    }

    assert!(
        violations.is_empty(),
        "检测到未通过 avg-i18n 词典管理的硬编码中文字符串字面量:\n{}",
        violations.join("\n")
    );
}

fn collect_violations(dir: &Path, violations: &mut Vec<String>) {
    let entries = fs::read_dir(dir).expect("读取源码目录必须成功");
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            // 跳过构建输出目录与独立集成测试目录。
            if matches!(name, "target" | "bin" | "obj" | ".build" | "tests") {
                continue;
            }
            collect_violations(&path, violations);
            continue;
        }

        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !matches!(ext, "rs" | "cs" | "swift") {
            continue;
        }

        let content = fs::read_to_string(&path).expect("源码文件必须为合法 UTF-8");
        // Rust 单文件内的 `#[cfg(test)]` 之后属于单元测试断言区，不纳入生产 UI 扫描。
        let production_slice = if ext == "rs" {
            content.split("#[cfg(test)]").next().unwrap_or(&content)
        } else {
            content.as_str()
        };

        for literal in extract_string_literals_ignoring_comments(production_slice) {
            if literal.chars().any(is_cjk_ideograph) {
                violations.push(format!("{} -> \"{}\"", path.display(), literal));
            }
        }
    }
}

/// 轻量状态机：跳过行注释 `//` 与块注释 `/* */`，仅提取双引号字符串字面量内容。
fn extract_string_literals_ignoring_comments(src: &str) -> Vec<String> {
    let mut literals = Vec::new();
    let mut chars = src.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '/' {
            match chars.peek().copied() {
                Some('/') => {
                    for c in chars.by_ref() {
                        if c == '\n' {
                            break;
                        }
                    }
                }
                Some('*') => {
                    let _ = chars.next();
                    while let Some(c) = chars.next() {
                        if c == '*' && chars.peek() == Some(&'/') {
                            let _ = chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
            continue;
        }

        if ch == 'r' && matches!(chars.peek(), Some('#')) {
            let mut hashes = 0usize;
            while chars.peek() == Some(&'#') {
                let _ = chars.next();
                hashes += 1;
            }
            if chars.peek() == Some(&'"') {
                let _ = chars.next();
                let mut buf = String::new();
                while let Some(c) = chars.next() {
                    if c == '"' {
                        let mut matched = 0usize;
                        while matched < hashes && chars.peek() == Some(&'#') {
                            let _ = chars.next();
                            matched += 1;
                        }
                        if matched == hashes {
                            break;
                        }
                        buf.push('"');
                        for _ in 0..matched {
                            buf.push('#');
                        }
                        continue;
                    }
                    buf.push(c);
                }
                literals.push(buf);
            }
            continue;
        }

        if ch == '"' {
            let mut buf = String::new();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    if let Some(escaped) = chars.next() {
                        buf.push(escaped);
                    }
                    continue;
                }
                if c == '"' {
                    break;
                }
                buf.push(c);
            }
            literals.push(buf);
        }
    }

    literals
}

fn is_cjk_ideograph(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
}
