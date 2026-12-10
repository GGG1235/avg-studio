//! 零每帧堆分配的 3 轨立体声软件混音器（BGM / 语音 / 音效）与跨平台原生声卡输出封装。
//!
//! 设计要点：
//! 1. `AudioMixer` 在音频回调线程内采用纯栈上线性插值重采样与 `Intro + Loop` 采样级无缝循环，绝不触发堆分配。
//! 2. `DesktopAudioPlayer` 通过 `tinyaudio` 直连 Windows WASAPI / macOS CoreAudio；在无声卡 CI 环境中静默降级，永不阻断播放器运行。

use crate::{AudioAnalysisError, BgmLoopMarker, DecodedMonoPcm, decode_audio_auto};
use std::sync::{Arc, Mutex};
use tinyaudio::prelude::{OutputDevice, OutputDeviceParameters, run_output_device};

/// 跨平台原生音频输出标准采样率（44.1 kHz 立体声）。
pub const OUTPUT_SAMPLE_RATE_HZ: usize = 44_100;
const OUTPUT_CHANNELS: usize = 2;
const CALLBACK_CHANNEL_SAMPLE_COUNT: usize = 1024;
/// BGM 淡入步进（约 120 ms 完成从 0 到 1 的平滑淡入，消除切歌爆音）。
const BGM_FADE_IN_STEP: f32 = 1.0 / ((OUTPUT_SAMPLE_RATE_HZ as f32) * 0.12);
/// BGM 淡出步进（约 300 ms 完成从当前增益到 0 的平滑淡出）。
const BGM_FADE_OUT_STEP: f32 = 1.0 / ((OUTPUT_SAMPLE_RATE_HZ as f32) * 0.30);

struct TrackCursor {
    samples: Vec<f32>,
    phase_step: f64,
    position: f64,
    loop_enabled: bool,
    loop_start: f64,
    loop_end: f64,
}

impl TrackCursor {
    fn from_pcm(pcm: DecodedMonoPcm, loop_enabled: bool, marker: Option<&BgmLoopMarker>) -> Self {
        let len = pcm.samples.len() as f64;
        let phase_step = f64::from(pcm.sample_rate_hz) / (OUTPUT_SAMPLE_RATE_HZ as f64);
        let (loop_start, loop_end) = match marker {
            Some(m) if loop_enabled => {
                let (s, e) = m.loop_sample_bounds();
                let s_f = (s as f64).min(len);
                let e_f = (e as f64).clamp(s_f + 1.0, len.max(1.0));
                (s_f, e_f)
            }
            _ => (0.0, len),
        };

        Self {
            samples: pcm.samples,
            phase_step,
            position: 0.0,
            loop_enabled,
            loop_start,
            loop_end,
        }
    }

    /// 采样单帧浮点振幅并推进游标；一次性音轨播完时返回 `None`。
    fn next_sample(&mut self) -> Option<f32> {
        if self.samples.is_empty() {
            return None;
        }
        let len = self.samples.len();
        let idx = self.position as usize;
        if idx >= len {
            return None;
        }

        let frac = (self.position - (idx as f64)) as f32;
        let s0 = self.samples[idx];
        let s1 = self.samples[(idx + 1).min(len - 1)];
        let value = s0 + (s1 - s0) * frac;

        self.position += self.phase_step;
        if self.loop_enabled && self.position >= self.loop_end {
            let span = (self.loop_end - self.loop_start).max(1.0);
            self.position = self.loop_start + ((self.position - self.loop_start) % span);
        } else if !self.loop_enabled && (self.position as usize) >= len {
            self.position = len as f64;
        }

        Some(value)
    }

    fn is_finished(&self) -> bool {
        !self.loop_enabled && (self.position as usize) >= self.samples.len()
    }
}

/// 独立可测的三轨软件混音器（BGM 淡入淡出循环轨 + 角色语音轨 + 界面音效轨）。
pub struct AudioMixer {
    active_bgm_uri: Option<String>,
    bgm: Option<TrackCursor>,
    bgm_fade_in: f32,
    fading_out_bgm: Option<(TrackCursor, f32)>,
    voice: Option<TrackCursor>,
    sfx: Option<TrackCursor>,
    master_volume: f32,
    bgm_volume: f32,
    voice_volume: f32,
    sfx_volume: f32,
}

impl Default for AudioMixer {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioMixer {
    /// 创建默认满音量、无活跃音轨的混音器。
    pub fn new() -> Self {
        Self {
            active_bgm_uri: None,
            bgm: None,
            bgm_fade_in: 1.0,
            fading_out_bgm: None,
            voice: None,
            sfx: None,
            master_volume: 0.85,
            bgm_volume: 0.70,
            voice_volume: 1.0,
            sfx_volume: 0.85,
        }
    }

    /// 返回当前正在播放的 BGM 资产 URI。
    pub fn active_bgm_uri(&self) -> Option<&str> {
        self.active_bgm_uri.as_deref()
    }

    /// 切换 BGM 音轨并触发平滑淡入淡出交叉渐变（支持可选的 `Intro + Loop` 采样级无缝循环点）。
    pub fn set_bgm(
        &mut self,
        uri: impl Into<String>,
        pcm: DecodedMonoPcm,
        marker: Option<&BgmLoopMarker>,
    ) {
        if let Some(prev) = self.bgm.take() {
            self.fading_out_bgm = Some((prev, self.bgm_fade_in));
        }
        self.active_bgm_uri = Some(uri.into());
        self.bgm = Some(TrackCursor::from_pcm(pcm, true, marker));
        self.bgm_fade_in = 0.0;
    }

    /// 平滑淡出并停止当前 BGM。
    pub fn stop_bgm(&mut self) {
        self.active_bgm_uri = None;
        if let Some(prev) = self.bgm.take() {
            self.fading_out_bgm = Some((prev, self.bgm_fade_in));
        }
        self.bgm_fade_in = 0.0;
    }

    /// 播放单次角色语音（新语音自动顶替旧语音，避免台词重影）。
    pub fn set_voice(&mut self, pcm: DecodedMonoPcm) {
        self.voice = Some(TrackCursor::from_pcm(pcm, false, None));
    }

    /// 播放单次音效。
    pub fn set_sfx(&mut self, pcm: DecodedMonoPcm) {
        self.sfx = Some(TrackCursor::from_pcm(pcm, false, None));
    }

    /// 调整主音量及各子总线音量（自动钳制在 `0.0..=1.0`）。
    pub fn set_volumes(&mut self, master: f32, bgm: f32, voice: f32, sfx: f32) {
        self.master_volume = master.clamp(0.0, 1.0);
        self.bgm_volume = bgm.clamp(0.0, 1.0);
        self.voice_volume = voice.clamp(0.0, 1.0);
        self.sfx_volume = sfx.clamp(0.0, 1.0);
    }

    /// 向交错立体声缓冲写入混音结果（零堆分配，适合声卡实时回调线程）。
    pub fn mix_interleaved_stereo(&mut self, out: &mut [f32]) {
        for frame in out.chunks_exact_mut(OUTPUT_CHANNELS) {
            let mut mono = 0.0_f32;
            if let Some(bgm) = &mut self.bgm
                && let Some(sample) = bgm.next_sample()
            {
                self.bgm_fade_in = (self.bgm_fade_in + BGM_FADE_IN_STEP).min(1.0);
                mono += sample * self.bgm_volume * self.bgm_fade_in;
            }
            if let Some((old_bgm, gain)) = &mut self.fading_out_bgm {
                *gain = (*gain - BGM_FADE_OUT_STEP).max(0.0);
                if let Some(sample) = old_bgm.next_sample() {
                    mono += sample * self.bgm_volume * (*gain);
                }
                if *gain <= 0.0 {
                    self.fading_out_bgm = None;
                }
            }
            if let Some(voice) = &mut self.voice {
                if let Some(sample) = voice.next_sample() {
                    mono += sample * self.voice_volume;
                }
                if voice.is_finished() {
                    self.voice = None;
                }
            }
            if let Some(sfx) = &mut self.sfx {
                if let Some(sample) = sfx.next_sample() {
                    mono += sample * self.sfx_volume;
                }
                if sfx.is_finished() {
                    self.sfx = None;
                }
            }
            let clamped = (mono * self.master_volume).clamp(-1.0, 1.0);
            frame[0] = clamped;
            frame[1] = clamped;
        }
    }
}

/// 绑定 OS 原生音频设备的桌面播放器音频引擎（无声卡环境自动静默降级）。
pub struct DesktopAudioPlayer {
    mixer: Arc<Mutex<AudioMixer>>,
    _device: Option<OutputDevice>,
}

impl DesktopAudioPlayer {
    /// 尝试打开系统默认音频输出设备（WASAPI / CoreAudio / ALSA）；失败时返回无声降级实例。
    pub fn open_or_silent() -> Self {
        let mixer = Arc::new(Mutex::new(AudioMixer::new()));
        let callback_mixer = Arc::clone(&mixer);
        let params = OutputDeviceParameters {
            channels_count: OUTPUT_CHANNELS,
            sample_rate: OUTPUT_SAMPLE_RATE_HZ,
            channel_sample_count: CALLBACK_CHANNEL_SAMPLE_COUNT,
        };

        let device = run_output_device(params, move |data| {
            if let Ok(mut guard) = callback_mixer.try_lock() {
                guard.mix_interleaved_stereo(data);
            } else {
                data.fill(0.0);
            }
        })
        .ok();

        Self {
            mixer,
            _device: device,
        }
    }

    /// 检查底层系统声卡设备是否已成功挂载。
    pub fn has_hardware_device(&self) -> bool {
        self._device.is_some()
    }

    /// 读取当前正在播放的 BGM URI。
    pub fn active_bgm_uri(&self) -> Option<String> {
        self.mixer
            .lock()
            .ok()
            .and_then(|m| m.active_bgm_uri().map(str::to_owned))
    }

    /// 自动识别并解码 WAV / OGG Vorbis 字节作为 BGM 循环播放（同一 URI 正在播放时自动跳过避免重头卡顿）。
    pub fn play_bgm_bytes(
        &self,
        uri: &str,
        audio_bytes: &[u8],
        loop_marker: Option<&BgmLoopMarker>,
    ) -> Result<(), AudioAnalysisError> {
        if let Ok(guard) = self.mixer.lock()
            && guard.active_bgm_uri() == Some(uri)
        {
            return Ok(());
        }
        let pcm = decode_audio_auto(audio_bytes)?;
        if let Ok(mut guard) = self.mixer.lock() {
            guard.set_bgm(uri, pcm, loop_marker);
        }
        Ok(())
    }

    /// 停止当前 BGM。
    pub fn stop_bgm(&self) {
        if let Ok(mut guard) = self.mixer.lock() {
            guard.stop_bgm();
        }
    }

    /// 实时调节主音量、BGM、语音与音效各总线音量（`0.0..=1.0`）。
    pub fn set_volumes(&self, master: f32, bgm: f32, voice: f32, sfx: f32) {
        if let Ok(mut guard) = self.mixer.lock() {
            guard.set_volumes(master, bgm, voice, sfx);
        }
    }

    /// 自动识别并播放单次角色语音（支持 WAV / OGG Vorbis）。
    pub fn play_voice_bytes(&self, audio_bytes: &[u8]) -> Result<(), AudioAnalysisError> {
        let pcm = decode_audio_auto(audio_bytes)?;
        if let Ok(mut guard) = self.mixer.lock() {
            guard.set_voice(pcm);
        }
        Ok(())
    }

    /// 自动识别并播放单次界面或演出音效（支持 WAV / OGG Vorbis）。
    pub fn play_sfx_bytes(&self, audio_bytes: &[u8]) -> Result<(), AudioAnalysisError> {
        let pcm = decode_audio_auto(audio_bytes)?;
        if let Ok(mut guard) = self.mixer.lock() {
            guard.set_sfx(pcm);
        }
        Ok(())
    }
}
