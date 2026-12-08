//! 跨平台音频后端：rodio + symphonia + cpal。
//!
//! 设计要点：
//! - `DeviceSinkBuilder::open_default_sink()` 打开默认输出设备并保持 `MixerDeviceSink` 存活
//!   （它拥有音频流，drop 即停止输出）。
//! - 每首曲目使用一个全新的 `rodio::Player`（`Player::connect_new(&sink.mixer())`）。
//!   旧 Player 被 drop 时其内部置 stopped 标志，音频线程会在 ~5ms 内停掉当前源，
//!   从而避免 `Player::append()` 在 stopped 状态下阻塞 UI 线程。
//! - 进度用手动计时（started / paused_total / paused_at），总时长取
//!   `Decoder::total_duration()`（symphonia 解析，替代 macOS 的 afinfo）。
//! - 通过轮询 `Player::empty()` 检测曲目结束（append 同步递增 sound_count，
//!   播完由 Done 包装器递减），实现自动切歌。
//!
//! 平台映射（由 cpal 处理）：macOS→CoreAudio，Windows→WASAPI，Linux→ALSA/PulseAudio。

use std::collections::HashMap;
use std::fs::File;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rodio::{Decoder, DeviceSinkBuilder, Source};

pub struct Player {
    pub playlist: Vec<PathBuf>,
    /// 当前选中/正在播放的曲目索引；-1 表示未在播放。
    pub index: isize,
    sink: rodio::MixerDeviceSink,
    current: Option<rodio::Player>,
    durations: HashMap<PathBuf, f64>,
    started: Instant,
    paused_total: f64,
    paused_at: Option<Instant>,
}

impl Player {
    /// 打开默认音频设备并创建播放器引擎。无可用设备时返回错误。
    pub fn new(playlist: Vec<PathBuf>) -> Result<Self, String> {
        let sink = DeviceSinkBuilder::open_default_sink()
            .map_err(|e| format!("无法打开默认音频设备: {}", e))?;
        Ok(Player {
            playlist,
            index: -1,
            sink,
            current: None,
            durations: HashMap::new(),
            started: Instant::now(),
            paused_total: 0.0,
            paused_at: None,
        })
    }

    pub fn paused(&self) -> bool {
        self.paused_at.is_some()
    }

    pub fn current_path(&self) -> Option<&PathBuf> {
        if self.index >= 0 && (self.index as usize) < self.playlist.len() {
            Some(&self.playlist[self.index as usize])
        } else {
            None
        }
    }

    /// 当前曲目已播放秒数（暂停时冻结）。
    pub fn elapsed(&self) -> f64 {
        if self.current.is_none() {
            return 0.0;
        }
        let end = self.paused_at.unwrap_or_else(Instant::now);
        let e = end.saturating_duration_since(self.started).as_secs_f64() - self.paused_total;
        e.max(0.0)
    }

    /// 当前曲目总时长（秒），未知时为 0。
    pub fn current_duration(&self) -> f64 {
        match self.current_path() {
            Some(p) => self.durations.get(p).copied().unwrap_or(0.0),
            None => 0.0,
        }
    }

    /// 当前曲目是否已播完（用于自动切歌检测）。
    pub fn finished(&self) -> bool {
        self.current.as_ref().map_or(false, |p| p.empty())
    }

    /// 停止当前曲目并清空播放状态。
    pub fn stop(&mut self) {
        // drop 旧 Player 即停止其音频源。
        self.current = None;
        self.paused_at = None;
    }

    /// 播放指定索引的曲目；越界或解码失败时保持静默（对齐原版"跳过坏文件"）。
    pub fn play(&mut self, index: isize) {
        self.stop();
        if index < 0 || (index as usize) >= self.playlist.len() {
            self.index = -1;
            return;
        }
        self.index = index;
        let path = self.playlist[index as usize].clone();

        let file = match File::open(&path) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("无法打开文件 {}: {}", path.display(), e);
                return;
            }
        };
        let decoder = match Decoder::try_from(file) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("无法解码 {}: {}", path.display(), e);
                return;
            }
        };
        // 先取时长（append 会移动 decoder）。
        let dur = decoder
            .total_duration()
            .map(|d: Duration| d.as_secs_f64())
            .unwrap_or(0.0);
        self.durations.entry(path.clone()).or_insert(dur);

        let player = rodio::Player::connect_new(self.sink.mixer());
        player.append(decoder);
        self.current = Some(player);

        self.started = Instant::now();
        self.paused_total = 0.0;
        self.paused_at = None;
    }

    /// 暂停/继续当前曲目。
    pub fn toggle_pause(&mut self) {
        if self.current.is_none() {
            return;
        }
        if self.paused_at.is_none() {
            if let Some(p) = &self.current {
                p.pause();
            }
            self.paused_at = Some(Instant::now());
        } else {
            if let Some(p) = &self.current {
                p.play();
            }
            if let Some(t) = self.paused_at {
                self.paused_total += t.elapsed().as_secs_f64();
            }
            self.paused_at = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造 1 秒 44.1kHz 单声道 16 位静音 WAV，验证 symphonia 解码 + 时长解析
    /// （无需音频设备）。
    #[test]
    fn decode_wav_and_duration() {
        let sample_rate: u32 = 44100;
        let data_len: u32 = sample_rate * 2; // 1s × 16bit × mono
        let mut wav: Vec<u8> = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byteRate
        wav.extend_from_slice(&2u16.to_le_bytes()); // blockAlign
        wav.extend_from_slice(&16u16.to_le_bytes()); // bitsPerSample
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        wav.extend(vec![0u8; data_len as usize]);

        let dir = std::env::temp_dir().join("player_test_wav");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone.wav");
        std::fs::write(&path, &wav).unwrap();

        let file = File::open(&path).unwrap();
        let decoder = Decoder::try_from(file).unwrap();
        let dur = decoder.total_duration();
        assert!(dur.is_some(), "WAV 应能解析出时长");
        let d = dur.unwrap().as_secs_f64();
        assert!(
            (d - 1.0).abs() < 0.05,
            "时长应约为 1 秒，实际 {}",
            d
        );
    }
}