//! 音频波形可视化峰值提取、BGM `Intro + Loop` 采样级循环点管理与离线自动口型帧（`.lipsync`）生成器。
//!
//! 设计要点：
//! 1. 纯 Rust 解析无压缩 PCM WAV 样本并降采样输出可视化波形包络，供编辑器 BGM 循环点波形裁剪器直接绘制。
//! 2. 在素材导入/构建期按 20 ms（50 FPS）帧率离线提取 RMS 能量与过零率（ZCR）特征并映射为 5 种口型状态，
//!    导出为紧凑 `.lipsync` JSON，运行时零 AI 算力消耗即可驱动 Live2D 嘴部参数或静态立绘三帧差分。

pub mod playback;

pub use playback::{AudioMixer, DesktopAudioPlayer, OUTPUT_SAMPLE_RATE_HZ};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// 默认口型时间轴帧间隔（20 毫秒 = 50 FPS）。
pub const DEFAULT_LIPSYNC_FRAME_MS: u32 = 20;

/// 音频解析与循环点校验错误。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum AudioAnalysisError {
    #[error("invalid wav header or unsupported non-PCM format")]
    InvalidWavFormat,

    #[error("invalid ogg vorbis bitstream: {0}")]
    InvalidOggVorbis(String),

    #[error("unsupported audio container (expected RIFF/WAVE or OggS)")]
    UnsupportedAudioFormat,

    #[error("invalid loop range: start_ms ({start_ms}) >= end_ms ({end_ms})")]
    InvalidLoopRange { start_ms: u32, end_ms: u32 },
}

/// BGM 无缝循环点元数据（区分前奏 Intro 与主循环区 Loop）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BgmLoopMarker {
    pub audio_uri: String,
    pub sample_rate_hz: u32,
    pub loop_start_ms: u32,
    pub loop_end_ms: u32,
}

impl BgmLoopMarker {
    /// 校验并构造合法的 BGM 循环点配置。
    pub fn new(
        audio_uri: impl Into<String>,
        sample_rate_hz: u32,
        loop_start_ms: u32,
        loop_end_ms: u32,
    ) -> Result<Self, AudioAnalysisError> {
        if loop_start_ms >= loop_end_ms {
            return Err(AudioAnalysisError::InvalidLoopRange {
                start_ms: loop_start_ms,
                end_ms: loop_end_ms,
            });
        }
        Ok(Self {
            audio_uri: audio_uri.into(),
            sample_rate_hz: sample_rate_hz.max(8_000),
            loop_start_ms,
            loop_end_ms,
        })
    }

    /// 换算采样级精确循环起止位置，消除毫秒截断造成的爆音咔嗒声。
    pub fn loop_sample_bounds(&self) -> (u64, u64) {
        let sr = u64::from(self.sample_rate_hz);
        (
            u64::from(self.loop_start_ms) * sr / 1000,
            u64::from(self.loop_end_ms) * sr / 1000,
        )
    }
}

/// 离线口型帧枚举（对应 Live2D `ParamMouthOpenY` / `ParamMouthForm` 或立绘三态嘴型差分）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouthShape {
    Closed,
    HalfOpen,
    WideOpen,
    RoundedO,
    SpreadI,
}

/// 单帧口型采样数据。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LipSyncFrame {
    pub time_ms: u32,
    pub shape: MouthShape,
    /// 归一化张嘴开合度 `0.0..=1.0`。
    pub openness: f32,
}

/// 离线生成的完整语音口型包络时间轴（可序列化为 `.lipsync` 文件）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LipSyncTimeline {
    pub frame_interval_ms: u32,
    pub duration_ms: u32,
    pub frames: Vec<LipSyncFrame>,
}

/// 已解码的单声道归一化 PCM 音频缓冲（采样值范围 `-1.0..=1.0`）。
pub struct DecodedMonoPcm {
    pub sample_rate_hz: u32,
    pub samples: Vec<f32>,
}

/// 在系统边界解析标准 16-bit PCM WAV 字节流并混缩为单声道浮点样本。
pub fn decode_pcm16_wav(raw_bytes: &[u8]) -> Result<DecodedMonoPcm, AudioAnalysisError> {
    if raw_bytes.len() < 44 || &raw_bytes[0..4] != b"RIFF" || &raw_bytes[8..12] != b"WAVE" {
        return Err(AudioAnalysisError::InvalidWavFormat);
    }

    let mut pos = 12;
    let mut channels: u16 = 0;
    let mut sample_rate_hz: u32 = 0;
    let mut bits_per_sample: u16 = 0;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= raw_bytes.len() {
        let chunk_id = &raw_bytes[pos..pos + 4];
        let chunk_len = u32::from_le_bytes([
            raw_bytes[pos + 4],
            raw_bytes[pos + 5],
            raw_bytes[pos + 6],
            raw_bytes[pos + 7],
        ]) as usize;
        let payload_start = pos + 8;
        let payload_end = payload_start.saturating_add(chunk_len).min(raw_bytes.len());

        if chunk_id == b"fmt " && payload_end - payload_start >= 16 {
            let fmt = &raw_bytes[payload_start..payload_end];
            let audio_format = u16::from_le_bytes([fmt[0], fmt[1]]);
            if audio_format != 1 {
                return Err(AudioAnalysisError::InvalidWavFormat);
            }
            channels = u16::from_le_bytes([fmt[2], fmt[3]]);
            sample_rate_hz = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
            bits_per_sample = u16::from_le_bytes([fmt[14], fmt[15]]);
        } else if chunk_id == b"data" {
            data_slice = Some(&raw_bytes[payload_start..payload_end]);
            break;
        }

        pos = payload_end + (chunk_len % 2);
    }

    let Some(pcm_bytes) = data_slice else {
        return Err(AudioAnalysisError::InvalidWavFormat);
    };
    if channels == 0 || sample_rate_hz == 0 || bits_per_sample != 16 {
        return Err(AudioAnalysisError::InvalidWavFormat);
    }

    let ch = usize::from(channels);
    let frame_stride = ch * 2;
    let frame_count = pcm_bytes.len() / frame_stride;
    let mut samples = Vec::with_capacity(frame_count);

    for frame in pcm_bytes.chunks_exact(frame_stride) {
        let mut sum = 0.0_f32;
        for c in 0..ch {
            let s = i16::from_le_bytes([frame[c * 2], frame[c * 2 + 1]]);
            sum += f32::from(s) / 32768.0;
        }
        samples.push(sum / (ch as f32));
    }

    Ok(DecodedMonoPcm {
        sample_rate_hz,
        samples,
    })
}

/// 纯 Rust 解码 OGG Vorbis 压缩音频流并混缩为单声道归一化浮点样本。
pub fn decode_ogg_vorbis(raw_bytes: &[u8]) -> Result<DecodedMonoPcm, AudioAnalysisError> {
    let cursor = std::io::Cursor::new(raw_bytes);
    let mut reader = lewton::inside_ogg::OggStreamReader::new(cursor)
        .map_err(|err| AudioAnalysisError::InvalidOggVorbis(err.to_string()))?;

    let sample_rate_hz = reader.ident_hdr.audio_sample_rate;
    let channels = usize::from(reader.ident_hdr.audio_channels).max(1);
    let mut samples = Vec::new();

    while let Some(packet) = reader
        .read_dec_packet_itl()
        .map_err(|err| AudioAnalysisError::InvalidOggVorbis(err.to_string()))?
    {
        for frame in packet.chunks_exact(channels) {
            let mut sum = 0.0_f32;
            for &s in frame {
                sum += f32::from(s) / 32768.0;
            }
            samples.push(sum / (channels as f32));
        }
    }

    Ok(DecodedMonoPcm {
        sample_rate_hz,
        samples,
    })
}

/// 自动识别音频容器魔数（`RIFF`/`WAVE` 或 `OggS`）并解码为统一单声道浮点 PCM。
pub fn decode_audio_auto(raw_bytes: &[u8]) -> Result<DecodedMonoPcm, AudioAnalysisError> {
    if raw_bytes.len() >= 12 && &raw_bytes[0..4] == b"RIFF" && &raw_bytes[8..12] == b"WAVE" {
        return decode_pcm16_wav(raw_bytes);
    }
    if raw_bytes.len() >= 4 && &raw_bytes[0..4] == b"OggS" {
        return decode_ogg_vorbis(raw_bytes);
    }
    Err(AudioAnalysisError::UnsupportedAudioFormat)
}

/// 将长音频降采样为固定条数的归一化波形峰值，供 Studio BGM 循环点波形编辑器绘制。
pub fn compute_waveform_peaks(pcm: &DecodedMonoPcm, bucket_count: usize) -> Vec<f32> {
    if bucket_count == 0 || pcm.samples.is_empty() {
        return Vec::new();
    }
    let samples_per_bucket = (pcm.samples.len() / bucket_count).max(1);
    let mut peaks = Vec::with_capacity(bucket_count);

    for chunk in pcm.samples.chunks(samples_per_bucket).take(bucket_count) {
        let peak = chunk
            .iter()
            .fold(0.0_f32, |acc, &s| acc.max(s.abs()))
            .min(1.0);
        peaks.push(peak);
    }
    peaks
}

/// 基于短时 RMS 能量与过零率（ZCR）离线生成 `.lipsync` 口型包络时间轴。
pub fn generate_lipsync_timeline(pcm: &DecodedMonoPcm, frame_interval_ms: u32) -> LipSyncTimeline {
    let interval = frame_interval_ms.max(10);
    let samples_per_frame =
        ((u64::from(pcm.sample_rate_hz) * u64::from(interval)) / 1000).max(1) as usize;
    let mut frames = Vec::with_capacity(pcm.samples.len().div_ceil(samples_per_frame));

    for (idx, window) in pcm.samples.chunks(samples_per_frame).enumerate() {
        let sum_sq: f32 = window.iter().map(|&s| s * s).sum();
        let rms = (sum_sq / (window.len() as f32)).sqrt();

        let crossings = window
            .windows(2)
            .filter(|w| (w[0] >= 0.0) != (w[1] >= 0.0))
            .count();
        let zcr = (crossings as f32) / (window.len().max(1) as f32);

        let openness = (rms * 3.2).clamp(0.0, 1.0);
        let shape = if openness < 0.08 {
            MouthShape::Closed
        } else if openness > 0.58 {
            MouthShape::WideOpen
        } else if zcr > 0.22 {
            MouthShape::SpreadI
        } else if zcr < 0.09 {
            MouthShape::RoundedO
        } else {
            MouthShape::HalfOpen
        };

        frames.push(LipSyncFrame {
            time_ms: (idx as u32) * interval,
            shape,
            openness,
        });
    }

    let duration_ms = ((pcm.samples.len() as u64) * 1000 / u64::from(pcm.sample_rate_hz)) as u32;
    LipSyncTimeline {
        frame_interval_ms: interval,
        duration_ms,
        frames,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_waveform_peaks_and_lipsync_envelope_from_pcm_signal() {
        let sample_rate = 16_000_u32;
        let mut samples = Vec::with_capacity(3200);
        // 前 100ms 静音，后 100ms 440Hz 正弦波模拟元音发声。
        samples.resize(1600, 0.0_f32);
        for i in 0..1600 {
            let t = (i as f32) / (sample_rate as f32);
            samples.push((2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.45);
        }
        let pcm = DecodedMonoPcm {
            sample_rate_hz: sample_rate,
            samples,
        };

        let peaks = compute_waveform_peaks(&pcm, 10);
        assert_eq!(peaks.len(), 10);
        assert!(peaks[0] < 0.01);
        assert!(peaks[8] > 0.4);

        let timeline = generate_lipsync_timeline(&pcm, DEFAULT_LIPSYNC_FRAME_MS);
        assert_eq!(timeline.frames[0].shape, MouthShape::Closed);
        assert_ne!(timeline.frames.last().unwrap().shape, MouthShape::Closed);

        let marker = BgmLoopMarker::new("bgm/main.ogg", 48_000, 4_000, 64_000).unwrap();
        assert_eq!(marker.loop_sample_bounds(), (192_000, 3_072_000));
    }

    #[test]
    fn audio_mixer_respects_intro_loop_marker_and_overlays_voice_without_clipping() {
        let mut mixer = AudioMixer::new();
        // 构造 100ms 的 44.1kHz BGM：前 50ms 静音（Intro），后 50ms 恒定 0.5（Loop 区）
        let mut bgm_samples = vec![0.0_f32; 2205];
        bgm_samples.extend(vec![0.5_f32; 2205]);
        let marker = BgmLoopMarker::new("audio/bgm.wav", 44_100, 50, 100).expect("valid marker");
        mixer.set_bgm(
            "audio/bgm.wav",
            DecodedMonoPcm {
                sample_rate_hz: 44_100,
                samples: bgm_samples,
            },
            Some(&marker),
        );

        // 混音 150ms（超过原曲长度，验证不会退回前奏静音区而是一直保持在 Loop 区）
        let mut out = vec![0.0_f32; 6615 * 2];
        mixer.mix_interleaved_stereo(&mut out);

        // 前奏早期帧应为静音，循环回绕后的尾部帧应保持非零且不爆音
        assert_eq!(out[0], 0.0);
        let tail_sample = out[out.len() - 1];
        assert!(tail_sample > 0.25 && tail_sample <= 1.0);
    }

    #[test]
    fn bgm_crossfade_ramps_smoothly_without_hard_cut_clicks() {
        let mut mixer = AudioMixer::new();
        mixer.set_bgm(
            "audio/track_a.wav",
            DecodedMonoPcm {
                sample_rate_hz: 44_100,
                samples: vec![0.8_f32; 44_100],
            },
            None,
        );
        // 先跑 150ms 让 track_a 完全淡入至满增益
        let mut warmup = vec![0.0_f32; 6615 * 2];
        mixer.mix_interleaved_stereo(&mut warmup);
        let steady_a = warmup[warmup.len() - 1];
        assert!(steady_a > 0.4);

        // 停止 BGM 时应平滑淡出，而非第一帧直接跳变到 0
        mixer.stop_bgm();
        let mut fade = vec![0.0_f32; 16_000 * 2];
        mixer.mix_interleaved_stereo(&mut fade);
        assert!(fade[0] > steady_a * 0.9);
        assert_eq!(fade[fade.len() - 1], 0.0);
    }
}
