pub mod manager;
pub mod protocol;
pub mod session;

use std::sync::{
    Arc,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};

use dashmap::DashMap;
use serenity::all::UserId;

#[derive(Debug, Clone)]
pub enum TranscriptEvent {
    Interim { user_id: UserId, text: String },
    Final { user_id: UserId, text: String },
}

#[derive(Debug, Clone, Copy, Default)]
pub struct UsageSnapshot {
    pub prompt_tokens: u64,
    pub candidates_tokens: u64,
}

#[derive(Debug)]
pub struct GuildMetrics {
    pub active_sessions: AtomicUsize,
    pub dropped_frames: Arc<AtomicU64>,
    pub reconnect_count: AtomicU64,
    pub rotation_count: AtomicU64,
    completed_prompt_tokens: AtomicU64,
    completed_candidates_tokens: AtomicU64,
    live_session_usage: DashMap<u64, UsageSnapshot>,
}

impl GuildMetrics {
    pub fn new(dropped_frames: Arc<AtomicU64>) -> Self {
        Self {
            active_sessions: AtomicUsize::new(0),
            dropped_frames,
            reconnect_count: AtomicU64::new(0),
            rotation_count: AtomicU64::new(0),
            completed_prompt_tokens: AtomicU64::new(0),
            completed_candidates_tokens: AtomicU64::new(0),
            live_session_usage: DashMap::new(),
        }
    }

    pub fn update_live_usage(&self, session_id: u64, usage: UsageSnapshot) {
        self.live_session_usage.insert(session_id, usage);
    }

    pub fn archive_session_usage(&self, session_id: u64) {
        if let Some((_, snap)) = self.live_session_usage.remove(&session_id) {
            self.completed_prompt_tokens
                .fetch_add(snap.prompt_tokens, Ordering::Relaxed);
            self.completed_candidates_tokens
                .fetch_add(snap.candidates_tokens, Ordering::Relaxed);
        }
    }

    pub fn total_usage(&self) -> UsageSnapshot {
        let mut prompt = self.completed_prompt_tokens.load(Ordering::Relaxed);
        let mut candidates = self.completed_candidates_tokens.load(Ordering::Relaxed);
        for entry in self.live_session_usage.iter() {
            prompt = prompt.saturating_add(entry.value().prompt_tokens);
            candidates = candidates.saturating_add(entry.value().candidates_tokens);
        }
        UsageSnapshot {
            prompt_tokens: prompt,
            candidates_tokens: candidates,
        }
    }

    pub fn active_session_count(&self) -> usize {
        self.active_sessions.load(Ordering::Relaxed)
    }

    pub fn dropped_frame_count(&self) -> u64 {
        self.dropped_frames.load(Ordering::Relaxed)
    }

    pub fn reconnects(&self) -> u64 {
        self.reconnect_count.load(Ordering::Relaxed)
    }

    pub fn rotations(&self) -> u64 {
        self.rotation_count.load(Ordering::Relaxed)
    }
}
