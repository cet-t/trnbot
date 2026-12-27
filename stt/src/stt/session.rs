use std::time::Duration;

use anyhow::{Context as _, bail};
use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{Bytes, Message},
};

use crate::{
    config::TranscriptionConfig,
    stt::protocol::{ClientMessage, ServerMessage, live_ws_url},
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub struct SessionSender {
    sink: SplitSink<WsStream, Message>,
    mime_type: &'static str,
}

pub struct SessionReceiver {
    stream: SplitStream<WsStream>,
}

#[derive(Debug)]
pub enum WsIncoming {
    ServerMessage(ServerMessage),
    Ping(Bytes),
    Closed(Option<String>),
}

pub struct GeminiLiveSession {
    pub session_id: u64,
    pub sender: SessionSender,
    pub receiver: SessionReceiver,
}

impl GeminiLiveSession {
    #[allow(dead_code)]
    pub async fn connect(
        api_key: &str,
        config: &TranscriptionConfig,
        session_id: u64,
    ) -> anyhow::Result<Self> {
        let url = live_ws_url(api_key);
        Self::connect_url(&url, config, session_id).await
    }

    pub async fn connect_url(
        url: &str,
        config: &TranscriptionConfig,
        session_id: u64,
    ) -> anyhow::Result<Self> {
        let (ws_stream, _) = tokio::time::timeout(CONNECT_TIMEOUT, connect_async(url))
            .await
            .context("websocket connect timed out")?
            .context("websocket connect failed")?;

        let (mut sink, mut stream) = ws_stream.split();

        let setup_msg = ClientMessage::setup_from_config(config);
        let setup_json = serde_json::to_string(&setup_msg)?;

        sink.send(Message::Text(setup_json.into()))
            .await
            .context("failed to send setup message")?;

        tokio::time::timeout(HANDSHAKE_TIMEOUT, async {
            while let Some(frame_res) = stream.next().await {
                let frame = frame_res.context("websocket error during handshake")?;
                match frame {
                    Message::Text(text) => {
                        let parsed = parse_server_message(text.as_str())?;
                        if parsed.setup_complete.is_some() {
                            return Ok(());
                        }
                    }
                    Message::Binary(bin) => {
                        let text = std::str::from_utf8(&bin)?;
                        let parsed = parse_server_message(text)?;
                        if parsed.setup_complete.is_some() {
                            return Ok(());
                        }
                    }
                    Message::Ping(payload) => {
                        sink.send(Message::Pong(payload)).await?;
                    }
                    Message::Pong(_) | Message::Frame(_) => {}
                    Message::Close(close) => {
                        bail!("server closed websocket during handshake: {close:?}");
                    }
                }
            }
            bail!("websocket stream ended before setupComplete");
        })
        .await
        .context("handshake timed out waiting for setupComplete")??;

        let mime_type = config.audio.pcm_mime_type();
        Ok(Self {
            session_id,
            sender: SessionSender { sink, mime_type },
            receiver: SessionReceiver { stream },
        })
    }

    pub fn split(self) -> (u64, SessionSender, SessionReceiver) {
        (self.session_id, self.sender, self.receiver)
    }
}

impl SessionSender {
    pub async fn send_pcm(&mut self, pcm_le: &[u8]) -> anyhow::Result<()> {
        let msg = ClientMessage::audio_chunk(self.mime_type, pcm_le);
        let json = serde_json::to_string(&msg)?;
        self.sink.send(Message::Text(json.into())).await?;
        Ok(())
    }

    pub async fn send_audio_stream_end(&mut self) -> anyhow::Result<()> {
        let msg = ClientMessage::audio_stream_end();
        let json = serde_json::to_string(&msg)?;
        self.sink.send(Message::Text(json.into())).await?;
        Ok(())
    }

    pub async fn send_pong(&mut self, payload: Bytes) -> anyhow::Result<()> {
        self.sink.send(Message::Pong(payload)).await?;
        Ok(())
    }

    pub async fn close(&mut self) -> anyhow::Result<()> {
        let _ = self.sink.send(Message::Close(None)).await;
        let _ = self.sink.close().await;
        Ok(())
    }
}

impl SessionReceiver {
    pub async fn next_event(&mut self) -> anyhow::Result<Option<WsIncoming>> {
        loop {
            let Some(frame) = self.stream.next().await else {
                return Ok(None);
            };
            match frame? {
                Message::Text(text) => {
                    let parsed = parse_server_message(text.as_str())?;
                    return Ok(Some(WsIncoming::ServerMessage(parsed)));
                }
                Message::Binary(bin) => {
                    let text = std::str::from_utf8(&bin)?;
                    let parsed = parse_server_message(text)?;
                    return Ok(Some(WsIncoming::ServerMessage(parsed)));
                }
                Message::Ping(payload) => {
                    return Ok(Some(WsIncoming::Ping(payload)));
                }
                Message::Pong(_) | Message::Frame(_) => continue,
                Message::Close(close) => {
                    return Ok(Some(WsIncoming::Closed(
                        close.map(|c| format!("code={} reason={}", c.code, c.reason)),
                    )));
                }
            }
        }
    }
}

fn parse_server_message(text: &str) -> anyhow::Result<ServerMessage> {
    serde_json::from_str::<ServerMessage>(text).with_context(|| {
        let preview: String = text.chars().take(240).collect();
        format!("failed to parse server message: {preview}")
    })
}
