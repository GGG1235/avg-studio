//! 全局单一事实源的多语言（i18n）管理模块。
//!
//! 设计要点：
//! 1. 编译期直接内嵌 `zh-CN`（默认激活语言）与 `en-US` 基线词典，保证冷启动零磁盘 I/O 开销。
//! 2. 支持在外部边界按需挂载扩展语言包（如 `ja-JP.json`），切换语言时毫秒级热生效。
//! 3. 所有界面菜单、积木名称、检查器标签及诊断提示均通过语义键查询，严禁业务层硬编码文案。

use std::collections::HashMap;
use thiserror::Error;

/// 默认激活语言代码（开箱即用的简体中文）。
pub const DEFAULT_LOCALE: &str = "zh-CN";

/// 英文回退基线语言代码。
pub const FALLBACK_EN_LOCALE: &str = "en-US";

/// 日语内置语言代码。
pub const JA_JP_LOCALE: &str = "ja-JP";

/// 德语内置语言代码。
pub const DE_DE_LOCALE: &str = "de-DE";

/// 全部内置语言代码（按默认轮换顺序排列）。
pub const BUILTIN_LOCALES: [&str; 4] = [
    DEFAULT_LOCALE,
    FALLBACK_EN_LOCALE,
    JA_JP_LOCALE,
    DE_DE_LOCALE,
];

/// 按 `zh-CN -> en-US -> ja-JP -> de-DE` 顺序返回下一个内置语言代码。
pub fn next_builtin_locale(current: &str) -> &'static str {
    let idx = BUILTIN_LOCALES
        .iter()
        .position(|&code| code == current)
        .unwrap_or(0);
    BUILTIN_LOCALES[(idx + 1) % BUILTIN_LOCALES.len()]
}

const EMBEDDED_ZH_CN: &str = include_str!("../../../i18n/locales/zh-CN.json");
const EMBEDDED_EN_US: &str = include_str!("../../../i18n/locales/en-US.json");
const EMBEDDED_JA_JP: &str = include_str!("../../../i18n/locales/ja-JP.json");
const EMBEDDED_DE_DE: &str = include_str!("../../../i18n/locales/de-DE.json");

/// 语言包加载或切换时的边界错误类型。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum I18nError {
    /// 外部传入的 JSON 语言包语法或键值结构不合法。
    #[error("failed to parse locale json for '{locale}': {reason}")]
    InvalidLocaleJson { locale: String, reason: String },

    /// 请求切换的目标语言尚未注册。
    #[error("unsupported locale code: '{locale}'")]
    UnsupportedLocale { locale: String },
}

/// 跨 Rust 核心与双端原生壳共享的多语言词典仓库。
#[derive(Debug)]
pub struct I18nCatalog {
    active_locale: String,
    bundles: HashMap<String, HashMap<String, String>>,
}

impl Default for I18nCatalog {
    fn default() -> Self {
        Self::new()
    }
}

impl I18nCatalog {
    /// 初始化内置语言仓库并默认激活 `zh-CN`。
    pub fn new() -> Self {
        // 内置词典由仓库源码树编译期嵌入，格式不合法属于构建期缺陷，必须立即暴露。
        let zh_map: HashMap<String, String> =
            serde_json::from_str(EMBEDDED_ZH_CN).expect("embedded zh-CN.json must be valid JSON");
        let en_map: HashMap<String, String> =
            serde_json::from_str(EMBEDDED_EN_US).expect("embedded en-US.json must be valid JSON");
        let ja_map: HashMap<String, String> =
            serde_json::from_str(EMBEDDED_JA_JP).expect("embedded ja-JP.json must be valid JSON");
        let de_map: HashMap<String, String> =
            serde_json::from_str(EMBEDDED_DE_DE).expect("embedded de-DE.json must be valid JSON");

        let mut bundles = HashMap::with_capacity(4);
        bundles.insert(DEFAULT_LOCALE.to_owned(), zh_map);
        bundles.insert(FALLBACK_EN_LOCALE.to_owned(), en_map);
        bundles.insert(JA_JP_LOCALE.to_owned(), ja_map);
        bundles.insert(DE_DE_LOCALE.to_owned(), de_map);

        Self {
            active_locale: DEFAULT_LOCALE.to_owned(),
            bundles,
        }
    }

    /// 在系统 I/O 边界注册或覆盖外部扩展语言包（例如 `ja-JP` 或 `zh-TW`）。
    pub fn register_locale_json(&mut self, locale: &str, raw_json: &str) -> Result<(), I18nError> {
        let parsed: HashMap<String, String> =
            serde_json::from_str(raw_json).map_err(|err| I18nError::InvalidLocaleJson {
                locale: locale.to_owned(),
                reason: err.to_string(),
            })?;
        self.bundles.insert(locale.to_owned(), parsed);
        Ok(())
    }

    /// 获取当前激活的语言代码。
    pub fn current_locale(&self) -> &str {
        &self.active_locale
    }

    /// 获取当前已注册的全部语言代码列表（按字典序稳定输出，便于菜单渲染）。
    pub fn available_locales(&self) -> Vec<String> {
        let mut codes: Vec<String> = self.bundles.keys().cloned().collect();
        codes.sort();
        codes
    }

    /// 运行时热切换激活语言；目标语言未注册时返回显式边界错误。
    pub fn set_locale(&mut self, locale: &str) -> Result<(), I18nError> {
        if !self.bundles.contains_key(locale) {
            return Err(I18nError::UnsupportedLocale {
                locale: locale.to_owned(),
            });
        }
        self.active_locale.clear();
        self.active_locale.push_str(locale);
        Ok(())
    }

    /// 查询无参数静态译文；缺失时依次回退 `zh-CN` -> `en-US` -> `[missing:<key>]` 显式标记。
    pub fn t(&self, key: &str) -> String {
        self.lookup_template(key)
            .map_or_else(|| format!("[missing:{key}]"), str::to_owned)
    }

    /// 查询带命名占位符（如 `{locale}`、`{revision}`）的动态译文并单遍完成替换。
    pub fn t_args(&self, key: &str, args: &[(&str, &str)]) -> String {
        let Some(template) = self.lookup_template(key) else {
            return format!("[missing:{key}]");
        };
        interpolate_template(template, args)
    }

    fn lookup_template(&self, key: &str) -> Option<&str> {
        if let Some(val) = self
            .bundles
            .get(&self.active_locale)
            .and_then(|m| m.get(key))
        {
            return Some(val.as_str());
        }
        if let Some(val) = self.bundles.get(DEFAULT_LOCALE).and_then(|m| m.get(key)) {
            return Some(val.as_str());
        }
        self.bundles
            .get(FALLBACK_EN_LOCALE)
            .and_then(|m| m.get(key))
            .map(String::as_str)
    }
}

/// 单遍扫描完成 `{placeholder}` 占位符注入，避免多次分配中间字符串。
fn interpolate_template(template: &str, args: &[(&str, &str)]) -> String {
    if args.is_empty() || !template.contains('{') {
        return template.to_owned();
    }

    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;

    while let Some(open_idx) = rest.find('{') {
        out.push_str(&rest[..open_idx]);
        let after_open = &rest[open_idx + 1..];
        let Some(close_idx) = after_open.find('}') else {
            out.push_str(&rest[open_idx..]);
            return out;
        };

        let token = &after_open[..close_idx];
        if let Some((_, replacement)) = args.iter().find(|(k, _)| *k == token) {
            out.push_str(replacement);
        } else {
            out.push('{');
            out.push_str(token);
            out.push('}');
        }
        rest = &after_open[close_idx + 1..];
    }

    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_zh_cn_and_switches_at_runtime() {
        let mut catalog = I18nCatalog::new();
        assert_eq!(catalog.current_locale(), "zh-CN");
        assert_eq!(catalog.t("menu.file"), "文件");

        catalog.set_locale("en-US").expect("切换到内置英文必须成功");
        assert_eq!(catalog.t("menu.file"), "File");

        catalog.set_locale("ja-JP").expect("切换到内置日语必须成功");
        assert_eq!(catalog.t("menu.file"), "ファイル");

        catalog.set_locale("de-DE").expect("切换到内置德语必须成功");
        assert_eq!(catalog.t("menu.file"), "Datei");

        assert_eq!(next_builtin_locale("zh-CN"), "en-US");
        assert_eq!(next_builtin_locale("en-US"), "ja-JP");
        assert_eq!(next_builtin_locale("ja-JP"), "de-DE");
        assert_eq!(next_builtin_locale("de-DE"), "zh-CN");
    }

    #[test]
    fn interpolates_named_placeholders_cleanly() {
        let catalog = I18nCatalog::new();
        let rendered = catalog.t_args("status.ready", &[("locale", "zh-CN"), ("revision", "3")]);
        assert_eq!(rendered, "就绪 | 当前语言：zh-CN | 修订版本：v3");
    }

    #[test]
    fn builtin_locales_maintain_exact_key_parity() {
        let catalog = I18nCatalog::new();
        let zh = catalog.bundles.get("zh-CN").expect("zh-CN 必须存在");
        for code in [FALLBACK_EN_LOCALE, JA_JP_LOCALE, DE_DE_LOCALE] {
            let bundle = catalog.bundles.get(code).expect("内置语言包必须存在");
            for key in zh.keys() {
                assert!(bundle.contains_key(key), "{code} 缺少词条键: {key}");
            }
            for key in bundle.keys() {
                assert!(zh.contains_key(key), "zh-CN 缺少 {code} 的词条键: {key}");
            }
        }
    }
}
