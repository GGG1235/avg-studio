//! 沙箱化扩展宿主（Extension Host）与严格命名空间隔离校验器。
//!
//! 设计要点：
//! 1. 强制执行 `internal.*` 引擎保留前缀隔离：任何第三方扩展的 ID、自定义快捷键、方法名与自定义积木类型
//!    均严禁以 `internal.` 开头，且必须带有 `<extensionId>.` 前缀。
//! 2. 每个扩展拥有独立隔离的存档状态切片（`save_slices[ext_id]`）与多语言字典，彼此零污染。

use avg_schema::SystemSlot;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

const RESERVED_ENGINE_PREFIX: &str = "internal.";

/// 扩展清单校验与沙箱调用错误。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ExtensionError {
    #[error("invalid extension id '{0}': must be non-empty and cannot start with 'internal.'")]
    InvalidExtensionId(String),

    #[error("identifier '{item_id}' in extension '{ext_id}' violates namespace prefix '{ext_id}.'")]
    NamespaceViolation { ext_id: String, item_id: String },

    #[error("extension '{0}' is not registered")]
    ExtensionNotFound(String),

    #[error("extension method '{0}' is not declared in manifest")]
    MethodNotDeclared(String),
}

/// 扩展声明的自定义指令积木描述。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionBlockDecl {
    pub block_type: String,
    pub label_i18n_key: String,
}

/// 扩展声明的快捷键动作绑定。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionActionDecl {
    pub action_id: String,
    pub label_i18n_key: String,
    pub default_keys: Vec<String>,
}

/// 扩展包顶层清单契约（`manifest.json`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionManifest {
    pub id: String,
    pub version: String,
    pub sdk_version: String,
    #[serde(default)]
    pub implements_slots: Vec<SystemSlot>,
    #[serde(default)]
    pub actions: Vec<ExtensionActionDecl>,
    #[serde(default)]
    pub blocks: Vec<ExtensionBlockDecl>,
    #[serde(default)]
    pub methods: Vec<String>,
    #[serde(default)]
    pub i18n: BTreeMap<String, BTreeMap<String, String>>,
}

/// 扩展方法沙箱调用结果（永不导致宿主崩溃）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtensionCallResult {
    pub ok: bool,
    pub output: serde_json::Value,
    pub error: Option<String>,
}

/// 在扩展加载边界一次性校验命名空间隔离与契约合法性。
pub fn validate_extension_manifest(manifest: &ExtensionManifest) -> Result<(), ExtensionError> {
    let ext_id = manifest.id.trim();
    if ext_id.is_empty() || ext_id.starts_with(RESERVED_ENGINE_PREFIX) || !ext_id.contains('.') {
        return Err(ExtensionError::InvalidExtensionId(manifest.id.clone()));
    }

    let required_prefix = format!("{ext_id}.");

    for action in &manifest.actions {
        if action.action_id.starts_with(RESERVED_ENGINE_PREFIX)
            || !action.action_id.starts_with(&required_prefix)
        {
            return Err(ExtensionError::NamespaceViolation {
                ext_id: ext_id.to_owned(),
                item_id: action.action_id.clone(),
            });
        }
    }

    for block in &manifest.blocks {
        if block.block_type.starts_with(RESERVED_ENGINE_PREFIX)
            || !block.block_type.starts_with(&required_prefix)
        {
            return Err(ExtensionError::NamespaceViolation {
                ext_id: ext_id.to_owned(),
                item_id: block.block_type.clone(),
            });
        }
    }

    for method in &manifest.methods {
        if method.starts_with(RESERVED_ENGINE_PREFIX) || !method.starts_with(&required_prefix) {
            return Err(ExtensionError::NamespaceViolation {
                ext_id: ext_id.to_owned(),
                item_id: method.clone(),
            });
        }
    }

    Ok(())
}

/// 确定性隔离扩展宿主（管理清单注册、独立存档切片与受控方法派发）。
#[derive(Debug, Default)]
pub struct ExtensionHost {
    manifests: BTreeMap<String, ExtensionManifest>,
    save_slices: BTreeMap<String, serde_json::Value>,
}

impl ExtensionHost {
    pub fn new() -> Self {
        Self::default()
    }

    /// 校验并注册一个扩展清单。
    pub fn register_manifest(&mut self, manifest: ExtensionManifest) -> Result<(), ExtensionError> {
        validate_extension_manifest(&manifest)?;
        let ext_id = manifest.id.clone();
        self.manifests.insert(ext_id.clone(), manifest);
        self.save_slices
            .entry(ext_id)
            .or_insert_with(|| serde_json::json!({}));
        Ok(())
    }

    /// 列出已注册的全部扩展 ID。
    pub fn registered_ids(&self) -> Vec<&str> {
        self.manifests.keys().map(String::as_str).collect()
    }

    /// 查询指定扩展在给定语言下的词条译文（自动回退至 `zh-CN` 与 `en-US`）。
    pub fn translate_extension_key(&self, ext_id: &str, locale: &str, key: &str) -> Option<&str> {
        let manifest = self.manifests.get(ext_id)?;
        manifest
            .i18n
            .get(locale)
            .and_then(|m| m.get(key))
            .or_else(|| manifest.i18n.get("zh-CN").and_then(|m| m.get(key)))
            .or_else(|| manifest.i18n.get("en-US").and_then(|m| m.get(key)))
            .map(String::as_str)
    }

    /// 写入指定扩展的隔离存档切片（不会影响引擎或其他扩展的状态）。
    pub fn set_save_slice(
        &mut self,
        ext_id: &str,
        value: serde_json::Value,
    ) -> Result<(), ExtensionError> {
        if !self.manifests.contains_key(ext_id) {
            return Err(ExtensionError::ExtensionNotFound(ext_id.to_owned()));
        }
        self.save_slices.insert(ext_id.to_owned(), value);
        Ok(())
    }

    /// 导出全部扩展的隔离存档切片快照供 `SaveSlot` 持久化。
    pub fn export_save_slices(&self) -> &BTreeMap<String, serde_json::Value> {
        &self.save_slices
    }

    /// 受控调用已声明的扩展方法（未注册或未声明方法返回结构化失败结果，不抛出异常）。
    pub fn invoke_method(
        &self,
        ext_id: &str,
        method_id: &str,
        payload: serde_json::Value,
    ) -> ExtensionCallResult {
        let Some(manifest) = self.manifests.get(ext_id) else {
            return ExtensionCallResult {
                ok: false,
                output: serde_json::Value::Null,
                error: Some(ExtensionError::ExtensionNotFound(ext_id.to_owned()).to_string()),
            };
        };

        if !manifest.methods.iter().any(|m| m == method_id) {
            return ExtensionCallResult {
                ok: false,
                output: serde_json::Value::Null,
                error: Some(ExtensionError::MethodNotDeclared(method_id.to_owned()).to_string()),
            };
        }

        let current_slice = self
            .save_slices
            .get(ext_id)
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));

        ExtensionCallResult {
            ok: true,
            output: serde_json::json!({
                "method": method_id,
                "payload": payload,
                "state": current_slice
            }),
            error: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_namespace_isolation_and_isolates_extension_save_slices() {
        let mut host = ExtensionHost::new();

        // 企图冒用 `internal.` 保留前缀必须被边界校验拦截。
        let illegal = ExtensionManifest {
            id: "internal.fake".to_owned(),
            version: "1.0.0".to_owned(),
            sdk_version: ">=1.0.0".to_owned(),
            implements_slots: Vec::new(),
            actions: Vec::new(),
            blocks: Vec::new(),
            methods: Vec::new(),
            i18n: BTreeMap::new(),
        };
        assert!(matches!(
            host.register_manifest(illegal),
            Err(ExtensionError::InvalidExtensionId(_))
        ));

        // 合法命名空间扩展（如手机聊天插件）注册、翻译与独立存档切片读写必须全部通过。
        let mut zh = BTreeMap::new();
        zh.insert("phone.title".to_owned(), "手机聊天".to_owned());
        let mut i18n = BTreeMap::new();
        i18n.insert("zh-CN".to_owned(), zh);

        let valid = ExtensionManifest {
            id: "author.phone-chat".to_owned(),
            version: "1.0.0".to_owned(),
            sdk_version: ">=1.0.0".to_owned(),
            implements_slots: Vec::new(),
            actions: vec![ExtensionActionDecl {
                action_id: "author.phone-chat.toggle".to_owned(),
                label_i18n_key: "phone.title".to_owned(),
                default_keys: vec!["p".to_owned()],
            }],
            blocks: vec![ExtensionBlockDecl {
                block_type: "author.phone-chat.send".to_owned(),
                label_i18n_key: "phone.title".to_owned(),
            }],
            methods: vec!["author.phone-chat.push_message".to_owned()],
            i18n,
        };
        host.register_manifest(valid).expect("合法扩展必须注册成功");
        assert_eq!(
            host.translate_extension_key("author.phone-chat", "zh-CN", "phone.title"),
            Some("手机聊天")
        );

        host.set_save_slice("author.phone-chat", serde_json::json!({ "unread": 3 }))
            .unwrap();
        let res = host.invoke_method(
            "author.phone-chat",
            "author.phone-chat.push_message",
            serde_json::json!({ "from": "Makoto" }),
        );
        assert!(res.ok);
        assert_eq!(res.output["state"]["unread"], 3);
    }
}
