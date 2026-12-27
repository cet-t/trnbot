use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use serenity::all::UserId;
use tokio::{
    sync::{Notify, mpsc},
    task::{JoinHandle, JoinSet},
};
use tokio_util::sync::CancellationToken;

use crate::{
    config::TranscriptionConfig,
    logger::SessionLogger,
    stt::{
        GuildMetrics, TranscriptEvent, UsageSnapshot,
        protocol::{ServerMessage, live_ws_url},
        session::{GeminiLiveSession, SessionReceiver, SessionSender, WsIncoming},
    },
    voice::audio::AudioEvent,
};

const SPEAKER_QUEUE_CAPACITY: usize = 64;
const DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
const HOUSEKEEPING_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug, Clone)]
struct QueuedFrame {
    pcm_le: Vec<u8>,
    is_speech: bool,
}

#[derive(Default)]
struct SpeakerInboxState {
    frames: VecDeque<QueuedFrame>,
    speech_stopped: bool,
    client_disconnected: bool,
    shutdown: bool,
}

struct SpeakerInbox {
    metrics: Arc<GuildMetrics>,
    state: Mutex<SpeakerInboxState>,
    notify: Notify,
}

impl SpeakerInbox {
    fn new(metrics: Arc<GuildMetrics>) -> Self {
        Self {
            metrics,
            state: Mutex::new(SpeakerInboxState::default()),
            notify: Notify::new(),
        }
    }

    fn push_frame(&self, pcm_le: Vec<u8>, is_speech: bool) {
        {
            let mut guard = self.state.lock().unwrap();
            if guard.frames.len() >= SPEAKER_QUEUE_CAPACITY {
                guard.frames.pop_front();
                self.metrics.dropped_frames.fetch_add(1, Ordering::Relaxed);
            }
            guard.frames.push_back(QueuedFrame { pcm_le, is_speech });
            if is_speech {
                guard.speech_stopped = false;
                guard.client_disconnected = false;
            }
        }
        self.notify.notify_one();
    }

    fn mark_speech_stopped(&self) {
        {
            let mut guard = self.state.lock().unwrap();
            guard.speech_stopped = true;
        }
        self.notify.notify_one();
    }

    fn mark_client_disconnected(&self) {
        {
            let mut guard = self.state.lock().unwrap();
            guard.client_disconnected = true;
        }
        self.notify.notify_one();
    }

    fn mark_shutdown(&self) {
        {
            let mut guard = self.state.lock().unwrap();
            guard.shutdown = true;
        }
        self.notify.notify_one();
    }

    fn drain_batch(&self) -> (Vec<QueuedFrame>, bool, bool, bool) {
        let mut guard = self.state.lock().unwrap();
        let frames: Vec<QueuedFrame> = guard.frames.drain(..).collect();
        let speech_stopped = std::mem::take(&mut guard.speech_stopped);
        let client_disconnected = std::mem::take(&mut guard.client_disconnected);
        let shutdown = guard.shutdown;
        (frames, speech_stopped, client_disconnected, shutdown)
    }

    fn has_pending(&self) -> bool {
        let guard = self.state.lock().unwrap();
        !guard.frames.is_empty()
            || guard.speech_stopped
            || guard.client_disconnected
            || guard.shutdown
    }

    async fn wait_for_event(&self) {
        if !self.has_pending() {
            self.notify.notified().await;
        }
    }
}

pub struct LiveSessionManager {
    ws_url: Arc<String>,
    config: Arc<TranscriptionConfig>,
    metrics: Arc<GuildMetrics>,
    logger: Arc<SessionLogger>,
    next_session_id: Arc<AtomicU64>,
}

impl LiveSessionManager {
    pub fn new(
        api_key: &str,
        config: Arc<TranscriptionConfig>,
        metrics: Arc<GuildMetrics>,
        logger: Arc<SessionLogger>,
    ) -> Self {
        Self::with_ws_url(live_ws_url(api_key), config, metrics, logger)
    }

    pub fn with_ws_url(
        ws_url: String,
        config: Arc<TranscriptionConfig>,
        metrics: Arc<GuildMetrics>,
        logger: Arc<SessionLogger>,
    ) -> Self {
        Self {
            ws_url: Arc::new(ws_url),
            config,
            metrics,
            logger,
            next_session_id: Arc::new(AtomicU64::new(1)),
        }
    }

    pub async fn run(
        self,
        mut audio_rx: mpsc::Receiver<AudioEvent>,
        transcript_tx: mpsc::Sender<TranscriptEvent>,
        cancel_token: CancellationToken,
    ) {
        let mut speakers: HashMap<UserId, Arc<SpeakerInbox>> = HashMap::new();
        let mut tasks = JoinSet::new();

        loop {
            tokio::select! {
                biased;
                _ = cancel_token.cancelled() => {
                    break;
                }
                maybe_event = audio_rx.recv() => {
                    let Some(event) = maybe_event else {
                        break;
                    };

                    match event {
                        AudioEvent::Frame { user_id, pcm_le, is_speech } => {
                            let inbox = speakers.entry(user_id).or_insert_with(|| {
                                let inbox = Arc::new(SpeakerInbox::new(Arc::clone(&self.metrics)));
                                let speaker = SpeakerTask {
                                    user_id,
                                    ws_url: Arc::clone(&self.ws_url),
                                    config: Arc::clone(&self.config),
                                    metrics: Arc::clone(&self.metrics),
                                    logger: Arc::clone(&self.logger),
                                    next_session_id: Arc::clone(&self.next_session_id),
                                    inbox: Arc::clone(&inbox),
                                    transcript_tx: transcript_tx.clone(),
                                };
                                tasks.spawn(speaker.run());
                                inbox
                            });
                            inbox.push_frame(pcm_le, is_speech);
                        }
                        AudioEvent::SpeechStopped { user_id } => {
                            if let Some(inbox) = speakers.get(&user_id) {
                                inbox.mark_speech_stopped();
                            }
                        }
                        AudioEvent::ClientDisconnect { user_id } => {
                            if let Some(inbox) = speakers.get(&user_id) {
                                inbox.mark_client_disconnected();
                            }
                        }
                    }
                }
            }
        }

        for inbox in speakers.values() {
            inbox.mark_shutdown();
        }

        let drain_all = async {
            while let Some(res) = tasks.join_next().await {
                let _ = res;
            }
        };

        if tokio::time::timeout(DRAIN_TIMEOUT + Duration::from_secs(2), drain_all)
            .await
            .is_err()
        {
            tasks.abort_all();
        }
    }
}

struct ActiveSessionGuard {
    metrics: Arc<GuildMetrics>,
}

impl ActiveSessionGuard {
    fn acquire(metrics: Arc<GuildMetrics>) -> Self {
        metrics.active_sessions.fetch_add(1, Ordering::Relaxed);
        Self { metrics }
    }
}

impl Drop for ActiveSessionGuard {
    fn drop(&mut self) {
        self.metrics.active_sessions.fetch_sub(1, Ordering::Relaxed);
    }
}

enum NextState {
    Idle,
    Connecting,
    Backoff,
    Exit,
}

struct SpeakerTask {
    user_id: UserId,
    ws_url: Arc<String>,
    config: Arc<TranscriptionConfig>,
    metrics: Arc<GuildMetrics>,
    logger: Arc<SessionLogger>,
    next_session_id: Arc<AtomicU64>,
    inbox: Arc<SpeakerInbox>,
    transcript_tx: mpsc::Sender<TranscriptEvent>,
}

impl SpeakerTask {
    async fn run(self) {
        let mut pending_frames: VecDeque<QueuedFrame> =
            VecDeque::with_capacity(SPEAKER_QUEUE_CAPACITY);
        let mut backoff_idx: usize = 0;
        let mut last_speech_at = Instant::now();
        let mut in_silence = true;
        let mut state = NextState::Idle;

        loop {
            state = match state {
                NextState::Idle => {
                    backoff_idx = 0;
                    pending_frames.clear();
                    self.run_idle(&mut pending_frames, &mut last_speech_at, &mut in_silence)
                        .await
                }
                NextState::Connecting => {
                    self.run_connecting_and_active(
                        &mut pending_frames,
                        &mut backoff_idx,
                        &mut last_speech_at,
                        &mut in_silence,
                    )
                    .await
                }
                NextState::Backoff => {
                    self.run_backoff(
                        &mut pending_frames,
                        &mut backoff_idx,
                        &mut last_speech_at,
                        &mut in_silence,
                    )
                    .await
                }
                NextState::Exit => break,
            };
        }
    }

    async fn run_idle(
        &self,
        pending_frames: &mut VecDeque<QueuedFrame>,
        last_speech_at: &mut Instant,
        in_silence: &mut bool,
    ) -> NextState {
        loop {
            self.inbox.wait_for_event().await;
            let (frames, _, _, shutdown) = self.inbox.drain_batch();
            if shutdown {
                return NextState::Exit;
            }
            for frame in frames {
                if frame.is_speech {
                    push_bounded(pending_frames, frame);
                    *last_speech_at = Instant::now();
                    *in_silence = false;
                }
            }
            if !pending_frames.is_empty() {
                return NextState::Connecting;
            }
        }
    }

    async fn run_connecting_and_active(
        &self,
        pending_frames: &mut VecDeque<QueuedFrame>,
        backoff_idx: &mut usize,
        last_speech_at: &mut Instant,
        in_silence: &mut bool,
    ) -> NextState {
        let _active_guard = ActiveSessionGuard::acquire(Arc::clone(&self.metrics));
        let session_id = self.next_session_id.fetch_add(1, Ordering::Relaxed);

        let connect_fut = GeminiLiveSession::connect_url(&self.ws_url, &self.config, session_id);
        tokio::pin!(connect_fut);

        let mut pending_speech_stopped = false;
        let session = loop {
            tokio::select! {
                res = &mut connect_fut => {
                    match res {
                        Ok(s) => break s,
                        Err(err) => {
                            self.logger.error(
                                "gemini_live",
                                format!(
                                    "user={} session={session_id} connect failed: {err:#}",
                                    self.user_id
                                ),
                            );
                            self.metrics.reconnect_count.fetch_add(1, Ordering::Relaxed);
                            return NextState::Backoff;
                        }
                    }
                }
                _ = self.inbox.wait_for_event() => {
                    let (frames, speech_stopped, disconnected, shutdown) = self.inbox.drain_batch();
                    if shutdown {
                        return NextState::Exit;
                    }
                    for f in frames {
                        if f.is_speech {
                            *last_speech_at = Instant::now();
                            *in_silence = false;
                            pending_speech_stopped = false;
                        }
                        push_bounded(pending_frames, f);
                    }
                    if speech_stopped {
                        *in_silence = true;
                        pending_speech_stopped = true;
                    }
                    if disconnected {
                        return NextState::Idle;
                    }
                }
            }
        };

        *backoff_idx = 0;
        let (mut active_session_id, mut sender, mut receiver) = session.split();
        let mut session_started_at = Instant::now();
        let mut generation_complete_seen = false;
        let mut stream_ended = false;
        let send_audio_stream_end_on_stop = self.config.mode == "VERBATIM";

        while let Some(frame) = pending_frames.pop_front() {
            if frame.is_speech {
                *last_speech_at = Instant::now();
                *in_silence = false;
                generation_complete_seen = false;
            }
            if let Err(err) = sender.send_pcm(&frame.pcm_le).await {
                self.logger.error(
                    "gemini_live",
                    format!(
                        "user={} session={active_session_id} failed to flush buffered pcm: {err:#}",
                        self.user_id
                    ),
                );
                self.metrics.archive_session_usage(active_session_id);
                self.metrics.reconnect_count.fetch_add(1, Ordering::Relaxed);
                let _ = sender.close().await;
                return NextState::Backoff;
            }
            stream_ended = false;
        }

        if pending_speech_stopped {
            *in_silence = true;
            if send_audio_stream_end_on_stop && !stream_ended {
                if let Err(err) = sender.send_audio_stream_end().await {
                    self.logger.error(
                        "gemini_live",
                        format!(
                            "user={} session={active_session_id} failed to send audioStreamEnd after connect: {err:#}",
                            self.user_id
                        ),
                    );
                    self.metrics.archive_session_usage(active_session_id);
                    self.metrics.reconnect_count.fetch_add(1, Ordering::Relaxed);
                    let _ = sender.close().await;
                    return NextState::Backoff;
                }
                stream_ended = true;
            }
        }

        let idle_timeout = Duration::from_secs(self.config.session.idle_disconnect_secs);
        let soft_rotate = Duration::from_secs(self.config.session.rotate_after_secs);
        let hard_rotate = Duration::from_secs(self.config.session.hard_rotate_secs);

        let mut pending_rotation = None;
        let mut rotation_retry_after = None;
        let mut housekeeping = tokio::time::interval(HOUSEKEEPING_INTERVAL);
        housekeeping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let exit_after_drain = loop {
            tokio::select! {
                _ = self.inbox.wait_for_event() => {
                    let (frames, speech_stopped, disconnected, shutdown) = self.inbox.drain_batch();
                    for frame in frames {
                        if frame.is_speech {
                            *last_speech_at = Instant::now();
                            *in_silence = false;
                            generation_complete_seen = false;
                        }
                        if let Err(err) = sender.send_pcm(&frame.pcm_le).await {
                            self.logger.error(
                                "gemini_live",
                                format!(
                                    "user={} session={active_session_id} send_pcm failed: {err:#}",
                                    self.user_id
                                ),
                            );
                            abort_rotation(&mut pending_rotation);
                            self.metrics.archive_session_usage(active_session_id);
                            self.metrics.reconnect_count.fetch_add(1, Ordering::Relaxed);
                            let _ = sender.close().await;
                            return if shutdown { NextState::Exit } else { NextState::Backoff };
                        }
                        stream_ended = false;
                    }
                    if speech_stopped {
                        *in_silence = true;
                        if send_audio_stream_end_on_stop && !stream_ended {
                            if let Err(err) = sender.send_audio_stream_end().await {
                                self.logger.error(
                                    "gemini_live",
                                    format!(
                                        "user={} session={active_session_id} send_audio_stream_end failed: {err:#}",
                                        self.user_id
                                    ),
                                );
                                abort_rotation(&mut pending_rotation);
                                self.metrics.archive_session_usage(active_session_id);
                                self.metrics.reconnect_count.fetch_add(1, Ordering::Relaxed);
                                let _ = sender.close().await;
                                return if shutdown { NextState::Exit } else { NextState::Backoff };
                            }
                            stream_ended = true;
                        }
                    }
                    if shutdown {
                        abort_rotation(&mut pending_rotation);
                        break true;
                    }
                    if disconnected {
                        abort_rotation(&mut pending_rotation);
                        break false;
                    }
                }
                incoming = receiver.next_event() => {
                    match incoming {
                        Ok(Some(WsIncoming::Ping(payload))) => {
                            let _ = sender.send_pong(payload).await;
                        }
                        Ok(Some(WsIncoming::ServerMessage(msg))) => {
                            let gen_complete = self
                                .handle_server_message(active_session_id, msg)
                                .await;
                            if gen_complete {
                                generation_complete_seen = true;
                            }
                        }
                        Ok(Some(WsIncoming::Closed(detail))) => {
                            self.logger.error(
                                "gemini_live",
                                format!(
                                    "user={} session={active_session_id} server closed websocket: {}",
                                    self.user_id,
                                    detail.as_deref().unwrap_or("no close frame")
                                ),
                            );
                            abort_rotation(&mut pending_rotation);
                            self.metrics.archive_session_usage(active_session_id);
                            self.metrics.reconnect_count.fetch_add(1, Ordering::Relaxed);
                            return NextState::Backoff;
                        }
                        Ok(None) => {
                            self.logger.error(
                                "gemini_live",
                                format!(
                                    "user={} session={active_session_id} websocket stream ended unexpectedly",
                                    self.user_id
                                ),
                            );
                            abort_rotation(&mut pending_rotation);
                            self.metrics.archive_session_usage(active_session_id);
                            self.metrics.reconnect_count.fetch_add(1, Ordering::Relaxed);
                            return NextState::Backoff;
                        }
                        Err(err) => {
                            self.logger.error(
                                "gemini_live",
                                format!(
                                    "user={} session={active_session_id} websocket receive error: {err:#}",
                                    self.user_id
                                ),
                            );
                            abort_rotation(&mut pending_rotation);
                            self.metrics.archive_session_usage(active_session_id);
                            self.metrics.reconnect_count.fetch_add(1, Ordering::Relaxed);
                            let _ = sender.close().await;
                            return NextState::Backoff;
                        }
                    }
                }
                res = async { pending_rotation.as_mut().unwrap().await }, if pending_rotation.is_some() => {
                    pending_rotation = None;
                    match res {
                        Ok(Ok(new_session)) => {
                            let (new_id, new_sender, new_receiver) = new_session.split();
                            let old_id = active_session_id;
                            let old_sender = std::mem::replace(&mut sender, new_sender);
                            let old_receiver = std::mem::replace(&mut receiver, new_receiver);
                            let old_stream_ended = stream_ended;
                            active_session_id = new_id;
                            session_started_at = Instant::now();
                            generation_complete_seen = false;
                            stream_ended = false;
                            rotation_retry_after = None;
                            self.metrics.rotation_count.fetch_add(1, Ordering::Relaxed);

                            let user_id = self.user_id;
                            let transcript_tx = self.transcript_tx.clone();
                            let metrics = Arc::clone(&self.metrics);
                            tokio::spawn(async move {
                                drain_and_close_session(
                                    user_id,
                                    old_id,
                                    old_sender,
                                    old_receiver,
                                    old_stream_ended,
                                    transcript_tx,
                                    metrics,
                                )
                                .await;
                            });
                        }
                        Ok(Err(err)) => {
                            self.logger.error(
                                "gemini_live",
                                format!(
                                    "user={} session={active_session_id} rotation connect failed: {err:#}",
                                    self.user_id
                                ),
                            );
                            rotation_retry_after = Some(Instant::now() + Duration::from_secs(2));
                        }
                        Err(err) => {
                            self.logger.error(
                                "gemini_live",
                                format!(
                                    "user={} session={active_session_id} rotation task failed: {err}",
                                    self.user_id
                                ),
                            );
                            rotation_retry_after = Some(Instant::now() + Duration::from_secs(2));
                        }
                    }
                }
                _ = housekeeping.tick() => {
                    if last_speech_at.elapsed() >= idle_timeout {
                        abort_rotation(&mut pending_rotation);
                        break false;
                    }

                    let elapsed = session_started_at.elapsed();
                    let cooldown_ok = rotation_retry_after
                        .map(|t| Instant::now() >= t)
                        .unwrap_or(true);
                    let should_soft_rotate =
                        elapsed >= soft_rotate && (*in_silence || generation_complete_seen);
                    let should_hard_rotate = elapsed >= hard_rotate;

                    if pending_rotation.is_none()
                        && cooldown_ok
                        && (should_soft_rotate || should_hard_rotate)
                    {
                        let next_id = self.next_session_id.fetch_add(1, Ordering::Relaxed);
                        let url = Arc::clone(&self.ws_url);
                        let cfg = Arc::clone(&self.config);
                        pending_rotation = Some(tokio::spawn(async move {
                            GeminiLiveSession::connect_url(&url, &cfg, next_id).await
                        }));
                    }
                }
            }
        };

        drain_and_close_session(
            self.user_id,
            active_session_id,
            sender,
            receiver,
            stream_ended,
            self.transcript_tx.clone(),
            Arc::clone(&self.metrics),
        )
        .await;

        if exit_after_drain {
            NextState::Exit
        } else {
            NextState::Idle
        }
    }

    async fn run_backoff(
        &self,
        pending_frames: &mut VecDeque<QueuedFrame>,
        backoff_idx: &mut usize,
        last_speech_at: &mut Instant,
        in_silence: &mut bool,
    ) -> NextState {
        let table = &self.config.session.reconnect_backoff_ms;
        let delay_ms = table
            .get(*backoff_idx)
            .copied()
            .or_else(|| table.last().copied())
            .unwrap_or(1000);
        *backoff_idx = (*backoff_idx + 1).min(table.len().saturating_sub(1));

        let idle_timeout = Duration::from_secs(self.config.session.idle_disconnect_secs);
        let sleep = tokio::time::sleep(Duration::from_millis(delay_ms));
        tokio::pin!(sleep);

        loop {
            tokio::select! {
                _ = &mut sleep => {
                    if *in_silence || last_speech_at.elapsed() >= idle_timeout {
                        return NextState::Idle;
                    }
                    return NextState::Connecting;
                }
                _ = self.inbox.wait_for_event() => {
                    let (frames, speech_stopped, disconnected, shutdown) = self.inbox.drain_batch();
                    if shutdown {
                        return NextState::Exit;
                    }
                    for f in frames {
                        if f.is_speech {
                            *last_speech_at = Instant::now();
                            *in_silence = false;
                        }
                        push_bounded(pending_frames, f);
                    }
                    if speech_stopped {
                        *in_silence = true;
                        return NextState::Idle;
                    }
                    if disconnected {
                        return NextState::Idle;
                    }
                }
            }
        }
    }

    async fn handle_server_message(&self, session_id: u64, msg: ServerMessage) -> bool {
        if let Some(usage) = msg.usage_metadata {
            let snap = UsageSnapshot {
                prompt_tokens: usage.prompt_token_count.unwrap_or(0),
                candidates_tokens: usage.candidates_token_count.unwrap_or(0),
            };
            self.metrics.update_live_usage(session_id, snap);
        }

        let mut gen_complete = false;
        if let Some(content) = msg.server_content {
            if let Some(interim) = content.interim_input_transcription
                && !interim.text.is_empty()
            {
                let _ = self
                    .transcript_tx
                    .send(TranscriptEvent::Interim {
                        user_id: self.user_id,
                        text: interim.text,
                    })
                    .await;
            }
            if let Some(final_tx) = content.input_transcription
                && !final_tx.text.is_empty()
            {
                let _ = self
                    .transcript_tx
                    .send(TranscriptEvent::Final {
                        user_id: self.user_id,
                        text: final_tx.text,
                    })
                    .await;
            }
            if content.generation_complete == Some(true) {
                gen_complete = true;
            }
        }
        gen_complete
    }
}

fn push_bounded(queue: &mut VecDeque<QueuedFrame>, frame: QueuedFrame) {
    if queue.len() >= SPEAKER_QUEUE_CAPACITY {
        queue.pop_front();
    }
    queue.push_back(frame);
}

fn abort_rotation(pending: &mut Option<JoinHandle<anyhow::Result<GeminiLiveSession>>>) {
    if let Some(handle) = pending.take() {
        handle.abort();
    }
}

async fn drain_and_close_session(
    user_id: UserId,
    session_id: u64,
    mut sender: SessionSender,
    mut receiver: SessionReceiver,
    stream_ended: bool,
    transcript_tx: mpsc::Sender<TranscriptEvent>,
    metrics: Arc<GuildMetrics>,
) {
    if !stream_ended {
        let _ = sender.send_audio_stream_end().await;
    }

    let drain_loop = async {
        while let Ok(Some(incoming)) = receiver.next_event().await {
            match incoming {
                WsIncoming::Ping(payload) => {
                    let _ = sender.send_pong(payload).await;
                }
                WsIncoming::Closed(_) => break,
                WsIncoming::ServerMessage(msg) => {
                    if let Some(usage) = msg.usage_metadata {
                        metrics.update_live_usage(
                            session_id,
                            UsageSnapshot {
                                prompt_tokens: usage.prompt_token_count.unwrap_or(0),
                                candidates_tokens: usage.candidates_token_count.unwrap_or(0),
                            },
                        );
                    }
                    if let Some(content) = msg.server_content {
                        if let Some(final_tx) = content.input_transcription
                            && !final_tx.text.is_empty()
                        {
                            let _ = transcript_tx
                                .send(TranscriptEvent::Final {
                                    user_id,
                                    text: final_tx.text,
                                })
                                .await;
                        }
                        if content.generation_complete == Some(true) {
                            break;
                        }
                    }
                }
            }
        }
    };

    let _ = tokio::time::timeout(DRAIN_TIMEOUT, drain_loop).await;
    let _ = sender.close().await;
    metrics.archive_session_usage(session_id);
}
