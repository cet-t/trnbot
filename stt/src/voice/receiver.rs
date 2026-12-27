use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use async_trait::async_trait;
use dashmap::DashMap;
use discortp::Packet as _;
use serenity::all::UserId;
use songbird::{Event, EventContext, EventHandler};
use tokio::sync::mpsc::{self, error::TrySendError};
use tokio_util::sync::CancellationToken;

use crate::logger::SessionLogger;

#[derive(Debug)]
pub enum RawTickEvent {
    SpeakingStateUpdate {
        ssrc: u32,
        user_id: UserId,
    },
    RtpPacket {
        ssrc: u32,
        seq: u16,
        opus_data: Vec<u8>,
    },
    ClientDisconnect {
        user_id: UserId,
    },
}

#[derive(Clone)]
pub struct VoiceReceiver {
    tx: mpsc::Sender<RawTickEvent>,
    ssrc_map: Arc<DashMap<u32, UserId>>,
    dropped_frames: Arc<AtomicU64>,
    logger: Arc<SessionLogger>,
}

impl VoiceReceiver {
    pub fn new(
        tx: mpsc::Sender<RawTickEvent>,
        ssrc_map: Arc<DashMap<u32, UserId>>,
        dropped_frames: Arc<AtomicU64>,
        logger: Arc<SessionLogger>,
    ) -> Self {
        Self {
            tx,
            ssrc_map,
            dropped_frames,
            logger,
        }
    }

    fn send_non_blocking(&self, event: RawTickEvent) -> Option<Event> {
        match self.tx.try_send(event) {
            Ok(()) => None,
            Err(TrySendError::Full(_)) => {
                let count = self.dropped_frames.fetch_add(1, Ordering::Relaxed) + 1;
                if count == 1 || count.is_multiple_of(50) {
                    self.logger.error(
                        "voice_receiver",
                        format!("raw tick channel full; dropped_frames={count}"),
                    );
                }
                None
            }
            Err(TrySendError::Closed(_)) => Some(Event::Cancel),
        }
    }
}

#[async_trait]
impl EventHandler for VoiceReceiver {
    async fn act(&self, ctx: &EventContext<'_>) -> Option<Event> {
        match ctx {
            EventContext::SpeakingStateUpdate(speaking) => {
                if let Some(uid) = speaking.user_id {
                    let user_id = UserId::new(uid.0);
                    self.ssrc_map.insert(speaking.ssrc, user_id);
                    self.send_non_blocking(RawTickEvent::SpeakingStateUpdate {
                        ssrc: speaking.ssrc,
                        user_id,
                    })
                } else {
                    None
                }
            }
            EventContext::RtpPacket(rtp_data) => {
                let rtp = rtp_data.rtp();
                let ssrc = rtp.get_ssrc();
                let seq: u16 = rtp.get_sequence().into();
                let payload = rtp.payload();
                let start = rtp_data.payload_offset;
                let end = payload.len().saturating_sub(rtp_data.payload_end_pad);
                if start >= end {
                    return None;
                }
                self.send_non_blocking(RawTickEvent::RtpPacket {
                    ssrc,
                    seq,
                    opus_data: payload[start..end].to_vec(),
                })
            }
            EventContext::ClientDisconnect(disconnect) => {
                let user_id = UserId::new(disconnect.user_id.0);
                self.send_non_blocking(RawTickEvent::ClientDisconnect { user_id })
            }
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct DriverDisconnectHandler {
    cancel_token: CancellationToken,
    logger: Arc<SessionLogger>,
}

impl DriverDisconnectHandler {
    pub fn new(cancel_token: CancellationToken, logger: Arc<SessionLogger>) -> Self {
        Self {
            cancel_token,
            logger,
        }
    }
}

#[async_trait]
impl EventHandler for DriverDisconnectHandler {
    async fn act(&self, ctx: &EventContext<'_>) -> Option<Event> {
        if let EventContext::DriverDisconnect(data) = ctx {
            self.logger.error(
                "voice",
                format!(
                    "driver disconnected: reason={:?}, channel={:?}",
                    data.reason, data.channel_id
                ),
            );
            self.cancel_token.cancel();
            return Some(Event::Cancel);
        }
        None
    }
}
