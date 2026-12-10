//! Steamworks 商业发行集成契约与永不抛错降级客户端（Never-Throw Degradation Contract）。
//!
//! 设计要点：
//! 1. 在编辑器预览态、Web 试玩版、未开启 Steam 集成或玩家未运行 Steam 客户端时，
//!    所有成就、统计、云存档与截图调用均稳定返回 `{ ok: false, reason: "unavailable" }`，绝不崩溃。
//! 2. 导出桌面版且配置合法 `App ID` 时自动生成 `steam_appid.txt` 并支持 Overlay 弹出自动暂停演出段。

use avg_schema::SteamConfig;
use serde::{Deserialize, Serialize};

/// Steam API 调用失败的标准分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SteamFailureReason {
    Unavailable,
    Invalid,
    Failed,
}

/// 永不抛错的 Steam 接口统一返回值。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamCallResult {
    pub ok: bool,
    pub reason: Option<SteamFailureReason>,
    pub message: Option<String>,
}

impl SteamCallResult {
    fn ok() -> Self {
        Self {
            ok: true,
            reason: None,
            message: None,
        }
    }

    fn err(reason: SteamFailureReason, msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            reason: Some(reason),
            message: Some(msg.into()),
        }
    }
}

/// Steam 运行时宿主客户端（预览模式自动降级为 `Unavailable`）。
#[derive(Debug, Clone)]
pub struct SteamRuntimeClient {
    config: SteamConfig,
    runtime_connected: bool,
    overlay_active: bool,
}

impl SteamRuntimeClient {
    /// 构造编辑器预览或离线环境使用的降级客户端。
    pub fn new_preview(config: SteamConfig) -> Self {
        Self {
            config,
            runtime_connected: false,
            overlay_active: false,
        }
    }

    /// 校验项目级 Steam 配置是否满足商业发行要求（开启时 App ID 必须为非零正整数）。
    pub fn validate_config(config: &SteamConfig) -> Result<(), String> {
        if !config.enabled {
            return Ok(());
        }
        match config.app_id {
            Some(id) if id >= 1 => Ok(()),
            _ => Err("steam app_id must be a positive 32-bit integer when enabled".to_owned()),
        }
    }

    pub fn unlock_achievement(&self, achievement_id: &str) -> SteamCallResult {
        if achievement_id.trim().is_empty() {
            return SteamCallResult::err(SteamFailureReason::Invalid, "empty achievement id");
        }
        if !self.config.enabled || !self.runtime_connected {
            return SteamCallResult::err(
                SteamFailureReason::Unavailable,
                "steam client not connected",
            );
        }
        SteamCallResult::ok()
    }

    pub fn set_stat_int(&self, stat_key: &str, _value: i32) -> SteamCallResult {
        if stat_key.trim().is_empty() {
            return SteamCallResult::err(SteamFailureReason::Invalid, "empty stat key");
        }
        if !self.config.enabled || !self.runtime_connected {
            return SteamCallResult::err(
                SteamFailureReason::Unavailable,
                "steam client not connected",
            );
        }
        SteamCallResult::ok()
    }

    pub fn sync_cloud_save(&self, _slot_index: u32) -> SteamCallResult {
        if !self.config.enabled || !self.config.cloud_saves || !self.runtime_connected {
            return SteamCallResult::err(
                SteamFailureReason::Unavailable,
                "steam cloud unavailable",
            );
        }
        SteamCallResult::ok()
    }

    pub fn trigger_screenshot(&self) -> SteamCallResult {
        if !self.config.enabled || !self.config.screenshots || !self.runtime_connected {
            return SteamCallResult::err(
                SteamFailureReason::Unavailable,
                "steam screenshots unavailable",
            );
        }
        SteamCallResult::ok()
    }

    /// 供主循环轮询 Steam Overlay 是否弹出，以便在开启 `overlay_auto_pause` 时自动暂停时间轴演出段。
    pub fn should_pause_performance(&self) -> bool {
        self.config.enabled && self.config.overlay_auto_pause && self.overlay_active
    }
}
