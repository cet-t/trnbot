use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use serde::{Deserialize, Serialize};

use crate::config::TranscriptionConfig;

pub fn live_ws_url(api_key: &str) -> String {
    format!(
        "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent?key={api_key}"
    )
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ClientMessage {
    Setup(SetupConfig),
    RealtimeInput(RealtimeInput),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupConfig {
    pub model: String,
    pub generation_config: GenerationConfig,
    pub input_audio_transcription: InputAudioTranscriptionConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realtime_input_config: Option<RealtimeInputConfig>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationConfig {
    pub response_modalities: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputAudioTranscriptionConfig {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub language_codes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_vocabulary: Vec<String>,
    pub mode: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeInputConfig {
    pub automatic_activity_detection: AutomaticActivityDetection,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomaticActivityDetection {
    pub disabled: bool,
    pub start_of_speech_sensitivity: &'static str,
    pub end_of_speech_sensitivity: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioBlob>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_stream_end: Option<bool>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioBlob {
    pub mime_type: &'static str,
    pub data: String,
}

impl ClientMessage {
    pub fn setup_from_config(config: &TranscriptionConfig) -> Self {
        let realtime_input_config = if config.mode == "VERBATIM" {
            Some(RealtimeInputConfig {
                automatic_activity_detection: AutomaticActivityDetection {
                    disabled: false,
                    start_of_speech_sensitivity: "START_SENSITIVITY_HIGH",
                    end_of_speech_sensitivity: "END_SENSITIVITY_HIGH",
                },
            })
        } else {
            Some(RealtimeInputConfig {
                automatic_activity_detection: AutomaticActivityDetection {
                    disabled: true,
                    start_of_speech_sensitivity: "START_SENSITIVITY_HIGH",
                    end_of_speech_sensitivity: "END_SENSITIVITY_HIGH",
                },
            })
        };

        ClientMessage::Setup(SetupConfig {
            model: config.model.clone(),
            generation_config: GenerationConfig {
                response_modalities: vec!["TEXT"],
            },
            input_audio_transcription: InputAudioTranscriptionConfig {
                language_codes: config.language_codes.clone(),
                custom_vocabulary: config.custom_vocabulary.clone(),
                mode: config.mode.clone(),
            },
            realtime_input_config,
        })
    }

    pub fn audio_chunk(mime_type: &'static str, pcm_le: &[u8]) -> Self {
        ClientMessage::RealtimeInput(RealtimeInput {
            audio: Some(AudioBlob {
                mime_type,
                data: BASE64_STANDARD.encode(pcm_le),
            }),
            audio_stream_end: None,
        })
    }

    pub fn audio_stream_end() -> Self {
        ClientMessage::RealtimeInput(RealtimeInput {
            audio: None,
            audio_stream_end: Some(true),
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerMessage {
    pub setup_complete: Option<serde_json::Value>,
    pub server_content: Option<ServerContent>,
    pub usage_metadata: Option<UsageMetadata>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerContent {
    pub interim_input_transcription: Option<TranscriptionText>,
    pub input_transcription: Option<TranscriptionText>,
    pub generation_complete: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionText {
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageMetadata {
    pub prompt_token_count: Option<u64>,
    pub candidates_token_count: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_empty_transcription_object_without_error() {
        let json = r#"{"serverContent":{"inputTranscription":{},"interimInputTranscription":{}}}"#;
        let msg: ServerMessage = serde_json::from_str(json).unwrap();
        let content = msg.server_content.unwrap();
        assert_eq!(content.input_transcription.unwrap().text, "");
        assert_eq!(content.interim_input_transcription.unwrap().text, "");
    }
}
