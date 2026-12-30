use std::{
    io::Read,
    path::{Path, PathBuf},
};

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
    pub custom_vocabulary_path: PathBuf,
    #[serde(skip)]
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
            custom_vocabulary_path: PathBuf::from("vocabulary.csv"),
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
        let mut config = if path.exists() {
            let content = std::fs::read_to_string(path)?;
            toml::from_str::<Self>(&content)?
        } else {
            Self::default()
        };

        let vocab_path = resolve_vocab_path(path, &config.transcription.custom_vocabulary_path);
        if vocab_path.exists() {
            let mut f = std::fs::File::open(&vocab_path)?;
            let mut buf = String::new();
            f.read_to_string(&mut buf)?;
            config.transcription.custom_vocabulary = parse_vocabulary(buf)?;
        }

        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        let t = &self.transcription;
        let conds = [
            t.model.trim().is_empty(),
            !["VERBATIM", "SMART"].contains(&t.mode.as_str()),
            t.custom_vocabulary.len() > 1000,
            ![16000, 8000].contains(&t.audio.target_sample_rate),
            t.audio.frame_duration_ms == 0 || !t.audio.frame_duration_ms.is_multiple_of(20),
            t.audio.rms_gate_threshold < 0.0 || !t.audio.rms_gate_threshold.is_finite(),
            t.session.idle_disconnect_secs == 0,
            t.session.rotate_after_secs > t.session.hard_rotate_secs,
            t.session.reconnect_backoff_ms.is_empty(),
            t.output.interim_edit_interval_ms == 0,
        ];

        for c in conds {
            if c {
                anyhow::bail!("");
            }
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

fn resolve_vocab_path(config_path: &Path, vocab_path: &Path) -> PathBuf {
    if vocab_path.is_absolute() {
        return vocab_path.to_path_buf();
    }
    match config_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(vocab_path),
        _ => vocab_path.to_path_buf(),
    }
}

pub fn parse_vocabulary(contents: String) -> anyhow::Result<Vec<String>> {
    let lines: Vec<_> = contents.split('\n').map(ToOwned::to_owned).collect();
    Ok(lines)
}
