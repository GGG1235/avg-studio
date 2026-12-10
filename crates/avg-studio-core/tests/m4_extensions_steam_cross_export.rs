//! 里程碑 M4 端到端集成测试：扩展沙箱命名空间隔离、Steam 永不抛错降级、离线 macOS `.app` / Web 试玩版交叉导出与显存诊断。

use avg_ext_host::ExtensionManifest;
use avg_schema::SteamConfig;
use avg_studio_core::{
    EditorCommand, StudioCore, StudioDeltaKind,
    export::ExportTarget,
    steam::{SteamFailureReason, SteamRuntimeClient},
};
use std::collections::BTreeMap;
use std::fs;

#[test]
fn m4_extensions_steam_degradation_and_cross_os_exports_work() {
    let mut core = StudioCore::new();

    // 1. 验证 Steam 配置边界校验与非 Steam 预览态永不抛错降级。
    let bad_steam = SteamConfig {
        enabled: true,
        app_id: None,
        cloud_saves: true,
        overlay_auto_pause: true,
        screenshots: true,
    };
    assert!(
        core.dispatch(EditorCommand::UpdateSteamConfig { config: bad_steam })
            .is_err()
    );

    let good_steam = SteamConfig {
        enabled: true,
        app_id: Some(480),
        cloud_saves: true,
        overlay_auto_pause: true,
        screenshots: true,
    };
    let _ = core
        .dispatch(EditorCommand::UpdateSteamConfig {
            config: good_steam.clone(),
        })
        .expect("合法 Steam App ID 必须通过");

    let preview_steam = SteamRuntimeClient::new_preview(good_steam);
    let ach = preview_steam.unlock_achievement("ACH_FIRST_ENDING");
    assert!(!ach.ok);
    assert_eq!(ach.reason, Some(SteamFailureReason::Unavailable));

    // 2. 验证合法扩展清单注册。
    let ext = ExtensionManifest {
        id: "studio.sample-hud".to_owned(),
        version: "1.0.0".to_owned(),
        sdk_version: ">=1.0.0".to_owned(),
        implements_slots: Vec::new(),
        actions: Vec::new(),
        blocks: Vec::new(),
        methods: vec!["studio.sample-hud.refresh".to_owned()],
        i18n: BTreeMap::new(),
    };
    let ext_delta = core
        .dispatch(EditorCommand::RegisterExtensionManifest { manifest: ext })
        .unwrap();
    assert!(matches!(
        ext_delta.payload,
        StudioDeltaKind::ExtensionRegistered { .. }
    ));

    // 3. 验证显存与资源静态审计满足 256 MB 1080p SLA。
    let audit_delta = core.dispatch(EditorCommand::RunPerformanceAudit).unwrap();
    let StudioDeltaKind::PerformanceAuditCompleted { report } = audit_delta.payload else {
        panic!("预期返回 PerformanceAuditCompleted");
    };
    assert!(report.within_vram_sla);
    assert!(report.estimated_peak_vram_mb <= 256);

    // 4. 验证在 Windows 上离线交叉导出 macOS `.app` Bundle 与 Web 试玩包。
    let mac_out = std::env::temp_dir().join("avg_studio_m4_macos_cross");
    let _ = core
        .dispatch(EditorCommand::ExportStandalonePackage {
            output_dir: mac_out.to_string_lossy().into_owned(),
            target: ExportTarget::MacOsAppBundle,
        })
        .unwrap();
    assert!(
        mac_out
            .join("StarterProject.app/Contents/Info.plist")
            .is_file()
    );
    assert!(
        mac_out
            .join("StarterProject.app/Contents/Resources/game.avgpak")
            .is_file()
    );
    assert!(
        mac_out
            .join("StarterProject.app/Contents/MacOS/steam_appid.txt")
            .is_file()
    );

    let web_out = std::env::temp_dir().join("avg_studio_m4_web_demo");
    let _ = core
        .dispatch(EditorCommand::ExportStandalonePackage {
            output_dir: web_out.to_string_lossy().into_owned(),
            target: ExportTarget::WebPlayableDemo,
        })
        .unwrap();
    assert!(web_out.join("index.html").is_file());
    assert!(web_out.join("manifest.json").is_file());
    assert!(web_out.join("game.avgpak").is_file());

    let _ = fs::remove_dir_all(&mac_out);
    let _ = fs::remove_dir_all(&web_out);
}
