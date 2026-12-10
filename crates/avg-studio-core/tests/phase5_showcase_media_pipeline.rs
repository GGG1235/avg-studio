//! Phase 5 端到端集成测试：真实示例工程（PNG 贴图 + WAV 音频）校验、加密 `.avgpak` 流式解包、GPU 纹理渲染与软件混音闭环。

use avg_audio::{
    AudioMixer, DEFAULT_LIPSYNC_FRAME_MS, decode_pcm16_wav, generate_lipsync_timeline,
};
use avg_schema::parse_project_json;
use avg_stage::StageGpuRenderer;
use avg_studio_core::diagnostics::audit_project_performance;
use avg_vfs::{AvgpakArchive, AvgpakBuilder, standalone_release_master_key};
use avg_vm::StoryVm;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

#[test]
fn showcase_galgame_packs_into_avgpak_and_streams_real_png_and_wav_end_to_end() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("locate workspace root")
        .to_path_buf();
    let showcase_dir = workspace_root.join("examples").join("showcase-galgame");

    // 1. 解析真实示例工程并执行静态性能与资产审计（零缺失资源且满足 256 MB 显存上限）。
    let raw_json =
        fs::read_to_string(showcase_dir.join("project.json")).expect("read showcase project.json");
    let project = parse_project_json(&raw_json).expect("parse showcase project.json");
    let audit = audit_project_performance(&project, Some(&showcase_dir));
    assert!(audit.within_vram_sla);
    assert!(audit.missing_assets.is_empty());

    // 2. 将整个示例工程加密打包为 `.avgpak` 并直接流式重挂载（零明文落地）。
    let pak_path = std::env::temp_dir().join("avg_studio_phase5_showcase.avgpak");
    let _ = fs::remove_file(&pak_path);
    let key = standalone_release_master_key();
    let mut builder = AvgpakBuilder::new();
    builder.add_file("project.json", raw_json.as_bytes().to_vec());
    for rel in [
        "assets/bg/dusk_campus.png",
        "assets/bg/starlight_rooftop.png",
        "assets/characters/makoto_smile.png",
        "assets/audio/starlight_bgm.wav",
    ] {
        let bytes = fs::read(showcase_dir.join(rel)).expect("read showcase asset");
        builder.add_file(rel, bytes);
    }
    builder
        .write_to_file(&pak_path, &key)
        .expect("write showcase avgpak");

    let archive = AvgpakArchive::open(&pak_path, &key).expect("open packed showcase avgpak");

    // 3. 驱动 StoryVm 推进至立绘与首句台词出现。
    let mut vm = StoryVm::new(Arc::new(project));
    for _ in 0..4 {
        let _ = vm.step();
    }
    let stage = vm.stage();
    let bg_uri = stage
        .background_uri
        .as_deref()
        .expect("background uri active");
    let portrait_uri = stage
        .portraits
        .first()
        .map(|p| p.portrait_uri.as_str())
        .expect("portrait active");
    let bgm_uri = stage.active_bgm_uri.as_deref().expect("bgm active");

    // 4. 直接从加密 `.avgpak` 读取真实 PNG 贴图并送入 GPU 256 MB 显存池离屏渲染。
    if let Ok(mut renderer) = StageGpuRenderer::new_headless(320, 180) {
        let bg_bytes = archive.read_file(bg_uri).expect("read bg png from pak");
        let portrait_bytes = archive
            .read_file(portrait_uri)
            .expect("read portrait png from pak");
        renderer
            .upload_image_bytes(bg_uri, &bg_bytes)
            .expect("upload bg texture");
        renderer
            .upload_image_bytes(portrait_uri, &portrait_bytes)
            .expect("upload portrait texture");
        assert_eq!(renderer.cached_texture_count(), 2);
        assert!(renderer.vram_used_bytes() > 0);

        let rgba = renderer.render_headless_rgba(stage);
        assert_eq!(rgba.len(), 320 * 180 * 4);
        assert!(rgba.chunks_exact(4).any(|px| px[0] > 80 && px[1] > 50));
    }

    // 5. 直接从加密 `.avgpak` 读取真实 WAV 音频，验证离线口型生成与实时立体声混音。
    let wav_bytes = archive.read_file(bgm_uri).expect("read bgm wav from pak");
    let pcm = decode_pcm16_wav(&wav_bytes).expect("decode showcase bgm wav");
    let lipsync = generate_lipsync_timeline(&pcm, DEFAULT_LIPSYNC_FRAME_MS);
    assert!(!lipsync.frames.is_empty());

    let mut mixer = AudioMixer::new();
    mixer.set_bgm(bgm_uri, pcm, None);
    let mut stereo_out = vec![0.0_f32; 2048];
    mixer.mix_interleaved_stereo(&mut stereo_out);
    assert!(stereo_out.iter().any(|&s| s.abs() > 0.01));

    let _ = fs::remove_file(&pak_path);
}

#[test]
fn starlight_atelier_covers_full_editor_features_and_both_conditional_endings() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("locate workspace root")
        .to_path_buf();
    let atelier_dir = workspace_root.join("examples").join("starlight-atelier");

    let raw_json =
        fs::read_to_string(atelier_dir.join("project.json")).expect("read starlight atelier json");
    let project = parse_project_json(&raw_json).expect("parse starlight atelier json");
    let audit = audit_project_performance(&project, Some(&atelier_dir));
    assert!(audit.within_vram_sla);
    assert!(
        audit.missing_assets.is_empty(),
        "missing assets: {:?}",
        audit.missing_assets
    );

    // 路径 A：带上素描本 -> SetVar(true) -> CallFragment -> If 走真结局
    let shared = Arc::new(project);
    let mut vm_true = StoryVm::new(Arc::clone(&shared));
    let _ = vm_true.step(); // blk_dlg_01
    assert!(vm_true.stage().pending_sfx_uri.is_some());
    assert!(vm_true.stage().pending_voice_uri.is_some());
    assert!(!vm_true.stage().floating_texts.is_empty());
    let _ = vm_true.step(); // blk_dlg_02
    assert!((vm_true.stage().camera_zoom - 1.08).abs() < 0.01);
    let _ = vm_true.step(); // blk_branch_prep
    assert_eq!(vm_true.stage().active_choices.len(), 2);

    let _ = vm_true.choose_branch(0).expect("choose branch 0");
    let _ = vm_true.step(); // 进入 frag_observatory -> If 真结局
    let line_true = vm_true
        .stage()
        .dialogue
        .as_ref()
        .map(|d| d.text.as_str())
        .unwrap_or("");
    assert!(line_true.contains("真结局"), "got: {line_true}");

    // 验证柚子社风格进度树：路径 A 走完后 3 个节点均已解锁，且可直接时空跳转回 frag_main
    let tree_nodes = vm_true.build_progress_tree_nodes("LOCKED");
    assert_eq!(tree_nodes.len(), 3);
    assert!(tree_nodes.iter().all(|n| n.visited));
    let _ = vm_true
        .jump_to_visited_fragment(&avg_schema::FragmentId("frag_main".to_owned()))
        .expect("jump to visited main fragment");
    assert!(vm_true.is_next_block_read());

    // 路径 B：两手空空 -> If 走日常结局
    let mut vm_norm = StoryVm::new(Arc::clone(&shared));
    // 未到达过的节点禁止进度树跳转
    assert!(
        vm_norm
            .jump_to_visited_fragment(&avg_schema::FragmentId("frag_pack_sketchbook".to_owned()))
            .is_err()
    );
    for _ in 0..3 {
        let _ = vm_norm.step();
    }
    let _ = vm_norm.choose_branch(1).expect("choose branch 1");
    let line_norm = vm_norm
        .stage()
        .dialogue
        .as_ref()
        .map(|d| d.text.as_str())
        .unwrap_or("");
    assert!(line_norm.contains("日常结局"), "got: {line_norm}");

    // 验证全特性画面（含浮字标题、宽银幕黑边、萤火虫粒子、真实背景与透明立绘）无头 GPU 渲染正常
    if let Ok(mut renderer) = StageGpuRenderer::new_headless(320, 180) {
        for rel in [
            "assets/bg/observatory_night.png",
            "assets/characters/sora_happy.png",
        ] {
            let bytes = fs::read(atelier_dir.join(rel)).expect("read atelier asset");
            renderer.upload_image_bytes(rel, &bytes).expect("upload");
        }
        let rgba = renderer.render_headless_rgba(vm_true.stage());
        assert_eq!(rgba.len(), 320 * 180 * 4);
    }
}

#[test]
fn white_night_lighthouse_covers_2d_gif_25d_3d_and_multilingual_script() {
    let demo_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("locate workspace root")
        .join("examples")
        .join("white-night-lighthouse");
    let raw_json = fs::read_to_string(demo_dir.join("project.json"))
        .expect("read white-night-lighthouse project.json");
    let project = parse_project_json(&raw_json).expect("valid demo project");
    let audit = audit_project_performance(&project, Some(&demo_dir));
    assert!(audit.within_vram_sla);
    assert!(
        audit.missing_assets.is_empty(),
        "missing demo assets: {:?}",
        audit.missing_assets
    );

    let shared = Arc::new(project);
    let mut vm = StoryVm::new(Arc::clone(&shared));
    vm.set_active_locale("ja-JP");

    let _ = vm.step(); // blk_dlg_mio_1
    assert!(vm.stage().stage_3d_perspective > 0.0);
    assert_eq!(vm.stage().portraits.len(), 2);
    let dlg1 = vm
        .stage()
        .dialogue
        .as_ref()
        .map(|d| d.text.as_str())
        .unwrap_or("");
    assert!(
        dlg1.contains("アトリエ"),
        "expected ja-JP line, got: {dlg1}"
    );

    let _ = vm.step(); // blk_dlg_ren_1
    let _ = vm.step(); // calls frag_sub_prism_inspect -> pauses at blk_nar_prism3d (3D GLB!)
    let scene3d = vm
        .stage()
        .active_3d_scene
        .as_ref()
        .expect("3D GLB scene should be active inside sub_prism_3d");
    assert_eq!(scene3d.model_uri, "assets/3d/chrono_prism.glb");

    // 切回德语并推进至分支选择，验证 3D 子片段返回后进入电影黑边旁白再进入分支
    vm.set_active_locale("de-DE");
    let _ = vm.step(); // blk_nar_choice
    let _ = vm.step(); // blk_branch_main
    assert_eq!(vm.stage().active_choices.len(), 2);
    assert!(
        vm.stage().active_choices[0]
            .label
            .contains("3D-Chrono-Prisma")
    );

    // 选分支 0 进入动态 GIF 灯塔光束 + If 真结局（NVL）
    let _ = vm.choose_branch(0).expect("choose branch 0");
    assert_eq!(
        vm.stage().background_uri.as_deref(),
        Some("assets/bg/lighthouse_beacon.gif")
    );
    let _ = vm.step(); // frag_ending_true -> blk_perf_finale (PlayingPerformance)
    let _ = vm.tick_performance(350);
    let _ = vm.step(); // blk_nar_end_true
    let end_text = vm
        .stage()
        .dialogue
        .as_ref()
        .map(|d| d.text.as_str())
        .unwrap_or("");
    assert!(end_text.contains("Chrono-Prisma"), "got: {end_text}");

    // 验证无头 GPU 可真实加载本 Demo 的 PNG、GIF 与 .glb 3D 模型
    if let Ok(mut renderer) = StageGpuRenderer::new_headless(320, 180) {
        for rel in [
            "assets/bg/workshop_sunset.png",
            "assets/bg/lighthouse_beacon.gif",
            "assets/characters/mio_smile.png",
        ] {
            let bytes = fs::read(demo_dir.join(rel)).expect("read demo 2d/gif asset");
            renderer
                .upload_image_bytes(rel, &bytes)
                .expect("upload 2d/gif");
        }
        let glb = fs::read(demo_dir.join("assets/3d/chrono_prism.glb")).expect("read glb");
        renderer
            .upload_gltf_bytes("assets/3d/chrono_prism.glb", &glb)
            .expect("upload glb");
        let rgba = renderer.render_headless_rgba(vm.stage());
        assert_eq!(rgba.len(), 320 * 180 * 4);
    }
}

#[test]
fn echoes_of_clocktower_5min_full_feature_demo_works() {
    let demo_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("locate workspace root")
        .join("examples")
        .join("echoes-of-clocktower");
    let raw_json = fs::read_to_string(demo_dir.join("project.json"))
        .expect("read echoes-of-clocktower project.json");
    let project = parse_project_json(&raw_json).expect("valid 5min demo project");
    let audit = audit_project_performance(&project, Some(&demo_dir));
    assert!(audit.within_vram_sla);
    assert!(
        audit.missing_assets.is_empty(),
        "missing clocktower assets: {:?}",
        audit.missing_assets
    );

    let shared = Arc::new(project);
    let mut vm = StoryVm::new(Arc::clone(&shared));
    // 1. 走完序章直至第一个入口分支
    loop {
        match vm.step() {
            avg_vm::VmStepOutcome::WaitingForChoice { .. } => break,
            avg_vm::VmStepOutcome::WaitingForAdvance { .. } => {}
            other => panic!("unexpected outcome in prologue: {other:?}"),
        }
    }
    assert_eq!(vm.stage().active_choices.len(), 2);

    // 2. 选螺旋石梯路线（HandwrittenNote + 蓝图全局标志），推进至核心分支
    let _ = vm.choose_branch(1).expect("choose spiral stairs");
    loop {
        match vm.step() {
            avg_vm::VmStepOutcome::WaitingForChoice { .. } => break,
            avg_vm::VmStepOutcome::PlayingPerformance { .. } => {
                let _ = vm.tick_performance(400);
            }
            avg_vm::VmStepOutcome::WaitingForAdvance { .. } => {}
            other => panic!("unexpected outcome in midgame: {other:?}"),
        }
    }
    // 因拿到了蓝图且集齐线索，3 个核心选项应全部可见且可用
    assert_eq!(vm.stage().active_choices.len(), 3);
    assert!(vm.stage().active_choices.iter().all(|c| c.enabled));

    // 3. 选择真结局路线（3D 共振核心 + 极光三主角同框 + NVL 结语 + ReturnToEntry）
    let _ = vm.choose_branch(2).expect("choose true route");
    assert_eq!(
        vm.stage()
            .active_3d_scene
            .as_ref()
            .map(|s| s.model_uri.as_str()),
        Some("assets/3d/resonance_core.glb")
    );
    loop {
        match vm.step() {
            avg_vm::VmStepOutcome::ReturnedToTitle => break,
            avg_vm::VmStepOutcome::WaitingForAdvance { .. } => {}
            other => panic!("unexpected outcome in true ending: {other:?}"),
        }
    }
}
