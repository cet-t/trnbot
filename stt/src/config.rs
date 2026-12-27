use std::path::{Path, PathBuf};

use anyhow::bail;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub transcription: TranscriptionConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct TranscriptionConfig {
    pub enabled: bool,
    pub model: String,
    pub language_codes: Vec<String>,
    pub custom_vocabulary: Vec<String>,
    pub mode: String,
    pub audio: AudioConfig,
    pub session: SessionConfig,
    pub output: OutputConfig,
}

impl Default for TranscriptionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            model: "models/gemini-transcribe-live-1".to_string(),
            language_codes: vec!["ja-JP".to_string()],
            custom_vocabulary: Vec::new(),
            mode: "VERBATIM".to_string(),
            audio: AudioConfig::default(),
            session: SessionConfig::default(),
            output: OutputConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    pub target_sample_rate: u32,
    pub frame_duration_ms: u32,
    pub rms_gate_threshold: f32,
    pub trailing_silence_frames: usize,
    pub debug_dump_pcm: bool,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            target_sample_rate: 16000,
            frame_duration_ms: 100,
            rms_gate_threshold: 150.0,
            trailing_silence_frames: 7,
            debug_dump_pcm: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct SessionConfig {
    pub idle_disconnect_secs: u64,
    pub rotate_after_secs: u64,
    pub hard_rotate_secs: u64,
    pub reconnect_backoff_ms: Vec<u64>,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            idle_disconnect_secs: 20,
            rotate_after_secs: 510,
            hard_rotate_secs: 570,
            reconnect_backoff_ms: vec![500, 1000, 2000, 5000],
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct OutputConfig {
    pub interim_edit_interval_ms: u64,
    pub show_interim: bool,
    pub notify_on_join: bool,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            interim_edit_interval_ms: 700,
            show_interim: true,
            notify_on_join: true,
        }
    }
}

impl AppConfig {
    pub fn load() -> anyhow::Result<Self> {
        let path = std::env::var("STT_CONFIG")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("config.toml"));
        Self::load_from_path(&path)
    }

    pub fn load_from_path(path: &Path) -> anyhow::Result<Self> {
        let config = if path.exists() {
            let content = std::fs::read_to_string(path)?;
            toml::from_str::<Self>(&content)?
        } else {
            Self::default()
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        let t = &self.transcription;
        if t.model.trim().is_empty() {
            bail!("");
        }
        if t.mode != "VERBATIM" && t.mode != "SMART" {
            bail!("");
        }
        if t.custom_vocabulary.len() > 1000 {
            bail!("");
        }
        if t.audio.target_sample_rate != 16000 && t.audio.target_sample_rate != 8000 {
            bail!("");
        }
        if t.audio.frame_duration_ms == 0 || !t.audio.frame_duration_ms.is_multiple_of(20) {
            bail!("");
        }
        if t.audio.rms_gate_threshold < 0.0 || !t.audio.rms_gate_threshold.is_finite() {
            bail!("");
        }
        if t.session.idle_disconnect_secs == 0 {
            bail!("");
        }
        if t.session.rotate_after_secs > t.session.hard_rotate_secs {
            bail!("");
        }
        if t.session.reconnect_backoff_ms.is_empty() {
            bail!("");
        }
        if t.output.interim_edit_interval_ms == 0 {
            bail!("");
        }
        Ok(())
    }
}

impl AudioConfig {
    pub fn frame_samples(&self) -> usize {
        (self.target_sample_rate as usize * self.frame_duration_ms as usize) / 1000
    }

    pub fn tick_samples(&self) -> usize {
        (self.target_sample_rate as usize * 20) / 1000
    }

    pub fn pcm_mime_type(&self) -> &'static str {
        match self.target_sample_rate {
            8000 => "audio/pcm;rate=8000",
            _ => "audio/pcm;rate=16000",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_plan_toml_schema() {
        let raw = r#"
[transcription]
enabled = true
model = "models/gemini-transcribe-live-1"
language_codes = ["ja-JP"]
custom_vocabulary = ["serenity", "songbird", "poise"]
mode = "VERBATIM"

[transcription.audio]
target_sample_rate = 16000
frame_duration_ms = 100
rms_gate_threshold = 350.0
trailing_silence_frames = 5
debug_dump_pcm = false

[transcription.session]
idle_disconnect_secs = 20
rotate_after_secs = 510
hard_rotate_secs = 570
reconnect_backoff_ms = [500, 1000, 2000, 5000]

[transcription.output]
interim_edit_interval_ms = 700
show_interim = true
notify_on_join = true
"#;
        let cfg: AppConfig = toml::from_str(raw).unwrap();
        cfg.validate().unwrap();
        assert!(cfg.transcription.enabled);
        assert_eq!(cfg.transcription.model, "models/gemini-transcribe-live-1");
        assert_eq!(cfg.transcription.language_codes, vec!["ja-JP"]);
        assert_eq!(
            cfg.transcription.custom_vocabulary,
            vec!["serenity", "songbird", "poise"]
        );
        assert_eq!(cfg.transcription.audio.frame_samples(), 1600);
        assert_eq!(cfg.transcription.audio.tick_samples(), 320);
        assert_eq!(
            cfg.transcription.audio.pcm_mime_type(),
            "audio/pcm;rate=16000"
        );
        assert_eq!(cfg.transcription.session.idle_disconnect_secs, 20);
        assert_eq!(cfg.transcription.session.rotate_after_secs, 510);
        assert_eq!(cfg.transcription.session.hard_rotate_secs, 570);
        assert_eq!(cfg.transcription.output.interim_edit_interval_ms, 700);
    }

    #[test]
    fn reject_invalid_sample_rate() {
        let mut cfg = AppConfig::default();
        cfg.transcription.audio.target_sample_rate = 48000;
        assert!(cfg.validate().is_err());
    }
}
