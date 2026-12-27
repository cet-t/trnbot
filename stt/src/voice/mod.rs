pub mod audio;
pub mod receiver;

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use dashmap::DashMap;
use serenity::{
    all::{ChannelId, GuildId, Http, UserId},
    prelude::TypeMapKey,
};
use songbird::{CoreEvent, Event};
use tokio::{
    sync::{Mutex, mpsc},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

use crate::{
    config::AppConfig,
    logger::SessionLogger,
    output::discord::DiscordOutputWorker,
    stt::{GuildMetrics, TranscriptEvent, UsageSnapshot, manager::LiveSessionManager},
    voice::{
        audio::{AudioEvent, FrameAggregator},
        receiver::{DriverDisconnectHandler, RawTickEvent, VoiceReceiver},
    },
};

const RAW_TICK_CHANNEL_CAPACITY: usize = 512;
const AUDIO_EVENT_CHANNEL_CAPACITY: usize = 128;
const TRANSCRIPT_EVENT_CHANNEL_CAPACITY: usize = 256;
const STOP_WAIT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartError {
    Disabled,
    MissingApiKey,
    AlreadyRunning,
    SongbirdNotInitialized,
    VoiceJoinFailed,
}

pub struct TranscriptionManagerKey;

impl TypeMapKey for TranscriptionManagerKey {
    type Value = Arc<GuildTranscriptionManager>;
}

#[derive(Debug, Clone)]
pub struct GuildStatusSnapshot {
    pub voice_channel_id: ChannelId,
    pub output_channel_id: ChannelId,
    pub elapsed: Duration,
    pub active_speaker_sessions: usize,
    pub usage: UsageSnapshot,
    pub dropped_frames: u64,
    pub reconnects: u64,
    pub rotations: u64,
}

struct GuildSession {
    id: u64,
    voice_channel_id: ChannelId,
    output_channel_id: ChannelId,
    started_at: Instant,
    metrics: Arc<GuildMetrics>,
    cancel_token: CancellationToken,
    supervisor: Arc<Mutex<Option<JoinHandle<()>>>>,
}

pub struct GuildTranscriptionManager {
    config: Arc<AppConfig>,
    api_key: Option<String>,
    sessions: Arc<DashMap<GuildId, GuildSession>>,
    next_guild_session_id: AtomicU64,
}

impl GuildTranscriptionManager {
    pub fn new(config: Arc<AppConfig>, api_key: Option<String>) -> Self {
        Self {
            config,
            api_key,
            sessions: Arc::new(DashMap::new()),
            next_guild_session_id: AtomicU64::new(1),
        }
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    pub async fn start(
        &self,
        serenity_ctx: &serenity::all::Context,
        guild_id: GuildId,
        voice_channel_id: ChannelId,
        output_channel_id: ChannelId,
        interim_footer: String,
    ) -> Result<(), StartError> {
        if !self.config.transcription.enabled {
            return Err(StartError::Disabled);
        }

        let Some(api_key) = self.api_key.as_deref().filter(|k| !k.trim().is_empty()) else {
            return Err(StartError::MissingApiKey);
        };

        if self.sessions.contains_key(&guild_id) {
            return Err(StartError::AlreadyRunning);
        }

        let songbird = songbird::get(serenity_ctx)
            .await
            .ok_or(StartError::SongbirdNotInitialized)?;

        let logger = SessionLogger::for_channel(voice_channel_id);

        let (raw_tx, raw_rx) = mpsc::channel::<RawTickEvent>(RAW_TICK_CHANNEL_CAPACITY);
        let (audio_tx, audio_rx) = mpsc::channel::<AudioEvent>(AUDIO_EVENT_CHANNEL_CAPACITY);
        let (transcript_tx, transcript_rx) =
            mpsc::channel::<TranscriptEvent>(TRANSCRIPT_EVENT_CHANNEL_CAPACITY);

        let ssrc_map: Arc<DashMap<u32, UserId>> = Arc::new(DashMap::new());
        let dropped_frames = Arc::new(AtomicU64::new(0));
        let metrics = Arc::new(GuildMetrics::new(Arc::clone(&dropped_frames)));
        let cancel_token = CancellationToken::new();

        let call_lock = songbird.get_or_insert(guild_id);
        let join_stage = {
            let mut call = call_lock.lock().await;
            call.remove_all_global_events();

            let receiver = VoiceReceiver::new(
                raw_tx,
                Arc::clone(&ssrc_map),
                Arc::clone(&dropped_frames),
                Arc::clone(&logger),
            );
            call.add_global_event(
                Event::Core(CoreEvent::SpeakingStateUpdate),
                receiver.clone(),
            );
            call.add_global_event(Event::Core(CoreEvent::RtpPacket), receiver.clone());
            call.add_global_event(Event::Core(CoreEvent::ClientDisconnect), receiver);
            call.add_global_event(
                Event::Core(CoreEvent::DriverDisconnect),
                DriverDisconnectHandler::new(cancel_token.clone(), Arc::clone(&logger)),
            );

            call.join(voice_channel_id).await
        };

        let join_result = match join_stage {
            Ok(join_fut) => join_fut.await,
            Err(err) => Err(err),
        };
        if let Err(err) = join_result {
            logger.error(
                "voice",
                format!(
                    "failed to join voice channel {voice_channel_id} in guild {guild_id}: {err:?}"
                ),
            );
            let mut call = call_lock.lock().await;
            call.remove_all_global_events();
            return Err(StartError::VoiceJoinFailed);
        }

        let guild_session_id = self.next_guild_session_id.fetch_add(1, Ordering::Relaxed);
        let sessions_map = Arc::clone(&self.sessions);
        let transcription_cfg = Arc::new(self.config.transcription.clone());
        let http: Arc<Http> = Arc::clone(&serenity_ctx.http);
        let api_key_owned = api_key.to_string();
        let metrics_bg = Arc::clone(&metrics);
        let cancel_bg = cancel_token.clone();

        let supervisor_handle = tokio::spawn(async move {
            let aggregator = FrameAggregator::new(
                guild_id,
                transcription_cfg.audio.clone(),
                ssrc_map,
                Arc::clone(&logger),
            );
            let live_manager = LiveSessionManager::new(
                &api_key_owned,
                Arc::clone(&transcription_cfg),
                metrics_bg,
                Arc::clone(&logger),
            );
            let output_worker = DiscordOutputWorker::new(
                guild_id,
                output_channel_id,
                http,
                transcription_cfg.output.clone(),
                interim_footer,
                logger,
            );

            let agg_task = tokio::spawn(aggregator.run(raw_rx, audio_tx, cancel_bg.clone()));
            let mgr_task = tokio::spawn(live_manager.run(audio_rx, transcript_tx, cancel_bg));
            let out_task = tokio::spawn(output_worker.run(transcript_rx));

            let _ = agg_task.await;
            let _ = mgr_task.await;
            let _ = out_task.await;

            sessions_map.remove_if(&guild_id, |_, s| s.id == guild_session_id);
        });

        self.sessions.insert(
            guild_id,
            GuildSession {
                id: guild_session_id,
                voice_channel_id,
                output_channel_id,
                started_at: Instant::now(),
                metrics,
                cancel_token,
                supervisor: Arc::new(Mutex::new(Some(supervisor_handle))),
            },
        );

        Ok(())
    }

    pub async fn stop(
        &self,
        serenity_ctx: &serenity::all::Context,
        guild_id: GuildId,
    ) -> anyhow::Result<bool> {
        let Some((_, session)) = self.sessions.remove(&guild_id) else {
            if let Some(songbird) = songbird::get(serenity_ctx).await
                && songbird.get(guild_id).is_some()
            {
                let _ = songbird.remove(guild_id).await;
            }
            return Ok(false);
        };

        if let Some(songbird) = songbird::get(serenity_ctx).await
            && let Some(call_lock) = songbird.get(guild_id)
        {
            let mut call = call_lock.lock().await;
            call.remove_all_global_events();
        }

        session.cancel_token.cancel();

        let handle = session.supervisor.lock().await.take();
        if let Some(handle) = handle {
            let _ = tokio::time::timeout(STOP_WAIT_TIMEOUT, handle).await;
        }

        if let Some(songbird) = songbird::get(serenity_ctx).await {
            let _ = songbird.remove(guild_id).await;
        }

        Ok(true)
    }

    pub async fn stop_all(&self) {
        let guild_ids: Vec<GuildId> = self.sessions.iter().map(|e| *e.key()).collect();
        for guild_id in guild_ids {
            if let Some((_, session)) = self.sessions.remove(&guild_id) {
                session.cancel_token.cancel();
                let handle = session.supervisor.lock().await.take();
                if let Some(handle) = handle {
                    let _ = tokio::time::timeout(STOP_WAIT_TIMEOUT, handle).await;
                }
            }
        }
    }

    pub fn status(&self, guild_id: GuildId) -> Option<GuildStatusSnapshot> {
        let entry = self.sessions.get(&guild_id)?;
        Some(GuildStatusSnapshot {
            voice_channel_id: entry.voice_channel_id,
            output_channel_id: entry.output_channel_id,
            elapsed: entry.started_at.elapsed(),
            active_speaker_sessions: entry.metrics.active_session_count(),
            usage: entry.metrics.total_usage(),
            dropped_frames: entry.metrics.dropped_frame_count(),
            reconnects: entry.metrics.reconnects(),
            rotations: entry.metrics.rotations(),
        })
    }
}
