pub mod config;
pub mod logger;
pub mod output;
pub mod stt;
pub mod voice;

use std::sync::Arc;

use serenity::all::ClientBuilder;
use songbird::{Config as SongbirdConfig, SerenityInit, driver::DecodeMode};

pub use crate::{
    config::{AppConfig, AudioConfig, OutputConfig, SessionConfig, TranscriptionConfig},
    voice::{GuildStatusSnapshot, GuildTranscriptionManager, StartError, TranscriptionManagerKey},
};

pub fn init_crypto_provider() {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub fn register_transcription(
    builder: ClientBuilder,
    app_config: Arc<AppConfig>,
    gemini_api_key: Option<String>,
) -> (ClientBuilder, Arc<GuildTranscriptionManager>) {
    let songbird_config = SongbirdConfig::default().decode_mode(DecodeMode::Decrypt);

    let manager = Arc::new(GuildTranscriptionManager::new(app_config, gemini_api_key));

    let builder = builder
        .register_songbird_from_config(songbird_config)
        .type_map_insert::<TranscriptionManagerKey>(Arc::clone(&manager));

    (builder, manager)
}
