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
