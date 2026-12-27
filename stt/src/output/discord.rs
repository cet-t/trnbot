use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use serenity::all::{
    ChannelId, Colour, CreateEmbed, CreateEmbedAuthor, CreateEmbedFooter, CreateMessage,
    EditMessage, GuildId, Http, MessageId, Timestamp, UserId,
};
use tokio::sync::mpsc;

use crate::{config::OutputConfig, logger::SessionLogger, stt::TranscriptEvent};

const EMBED_DESCRIPTION_MAX_CHARS: usize = 4096;
const CONSECUTIVE_MERGE_WINDOW: Duration = Duration::from_secs(5);

const INTERIM_EMBED_COLOUR: Colour = Colour::from_rgb(0x95, 0xA5, 0xA6);
const FINAL_EMBED_COLOUR: Colour = Colour::from_rgb(0x58, 0x65, 0xF2);

#[derive(Debug, Clone)]
pub struct SpeakerProfile {
    pub display_name: String,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone)]
struct LastFinalMessage {
    message_id: MessageId,
    body: String,
    updated_at: Instant,
}

#[derive(Debug, Default)]
struct SpeakerOutputState {
    interim_message_id: Option<MessageId>,
    interim_extends_last_final: bool,
    interim_text: String,
    interim_dirty: bool,
    last_final: Option<LastFinalMessage>,
}

pub struct DiscordOutputWorker {
    guild_id: GuildId,
    channel_id: ChannelId,
    http: Arc<Http>,
    config: OutputConfig,
    interim_footer: String,
    logger: Arc<SessionLogger>,
    profiles: HashMap<UserId, SpeakerProfile>,
    speakers: HashMap<UserId, SpeakerOutputState>,
    last_channel_poster: Option<UserId>,
}

impl DiscordOutputWorker {
    pub fn new(
        guild_id: GuildId,
        channel_id: ChannelId,
        http: Arc<Http>,
        config: OutputConfig,
        interim_footer: String,
        logger: Arc<SessionLogger>,
    ) -> Self {
        Self {
            guild_id,
            channel_id,
            http,
            config,
            interim_footer,
            logger,
            profiles: HashMap::new(),
            speakers: HashMap::new(),
            last_channel_poster: None,
        }
    }

    pub async fn run(mut self, mut rx: mpsc::Receiver<TranscriptEvent>) {
        let mut edit_timer =
            tokio::time::interval(Duration::from_millis(self.config.interim_edit_interval_ms));
        edit_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                maybe_event = rx.recv() => {
                    match maybe_event {
                        Some(event) => self.handle_event(event).await,
                        None => break
                    }
                }
                _ = edit_timer.tick() => {
                    if self.config.show_interim {
                        self.flush_dirty_interims().await;
                    }
                }
            }
        }

        self.finalize_open_interims().await;
    }

    async fn handle_event(&mut self, event: TranscriptEvent) {
        match event {
            TranscriptEvent::Interim { user_id, text } => {
                if !self.config.show_interim {
                    return;
                }
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    return;
                }
                let state = self.speakers.entry(user_id).or_default();
                if state.interim_text != trimmed {
                    state.interim_text = trimmed.to_string();
                    state.interim_dirty = true;
                }
            }
            TranscriptEvent::Final { user_id, text } => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    return;
                }
                self.handle_final(user_id, trimmed).await;
            }
        }
    }

    async fn flush_dirty_interims(&mut self) {
        let dirty_users: Vec<UserId> = self
            .speakers
            .iter()
            .filter_map(|(&uid, st)| if st.interim_dirty { Some(uid) } else { None })
            .collect();

        for user_id in dirty_users {
            let profile = self.resolve_profile(user_id).await;

            let (existing_msg_id, extends_last, body) = {
                let Some(state) = self.speakers.get_mut(&user_id) else {
                    continue;
                };
                if !state.interim_dirty || state.interim_text.is_empty() {
                    continue;
                }

                if state.interim_message_id.is_none()
                    && self.last_channel_poster == Some(user_id)
                    && let Some(last) = &state.last_final
                    && last.updated_at.elapsed() <= CONSECUTIVE_MERGE_WINDOW
                {
                    let combined_body = format!("{}\n{}", last.body, state.interim_text);
                    if combined_body.chars().count() <= EMBED_DESCRIPTION_MAX_CHARS {
                        state.interim_message_id = Some(last.message_id);
                        state.interim_extends_last_final = true;
                    }
                }

                let body = if state.interim_extends_last_final {
                    if let Some(last) = &state.last_final {
                        format!("{}\n{}", last.body, state.interim_text)
                    } else {
                        state.interim_text.clone()
                    }
                } else {
                    state.interim_text.clone()
                };

                state.interim_dirty = false;
                (
                    state.interim_message_id,
                    state.interim_extends_last_final,
                    body,
                )
            };

            let embed = build_interim_embed(&profile, &body, &self.interim_footer);

            if let Some(msg_id) = existing_msg_id {
                match self
                    .channel_id
                    .edit_message(&self.http, msg_id, EditMessage::new().embed(embed))
                    .await
                {
                    Ok(_) => {}
                    Err(err) => {
                        self.logger.error(
                            "discord_output",
                            format!(
                                "failed to edit interim message {msg_id} in channel {}: {err}",
                                self.channel_id
                            ),
                        );
                        if let Some(state) = self.speakers.get_mut(&user_id) {
                            state.interim_message_id = None;
                            state.interim_extends_last_final = false;
                            if extends_last {
                                state.last_final = None;
                            }
                        }
                    }
                }
            } else {
                match self
                    .channel_id
                    .send_message(&self.http, CreateMessage::new().embed(embed))
                    .await
                {
                    Ok(sent) => {
                        if let Some(state) = self.speakers.get_mut(&user_id) {
                            state.interim_message_id = Some(sent.id);
                            state.interim_extends_last_final = false;
                        }
                        self.last_channel_poster = Some(user_id);
                    }
                    Err(err) => {
                        self.logger.error(
                            "discord_output",
                            format!(
                                "failed to send interim message in channel {}: {err}",
                                self.channel_id
                            ),
                        );
                    }
                }
            }
        }
    }

    async fn handle_final(&mut self, user_id: UserId, text: &str) {
        let profile = self.resolve_profile(user_id).await;

        let (target_edit, new_body) = {
            let state = self.speakers.entry(user_id).or_default();
            state.interim_dirty = false;
            state.interim_text.clear();

            if let Some(interim_msg_id) = state.interim_message_id.take() {
                let extends_last = std::mem::take(&mut state.interim_extends_last_final);
                if extends_last && let Some(last) = &state.last_final {
                    let candidate_body = format!("{}\n{text}", last.body);
                    if candidate_body.chars().count() <= EMBED_DESCRIPTION_MAX_CHARS {
                        (Some(interim_msg_id), candidate_body)
                    } else {
                        let restored = build_final_embed(&profile, &last.body);
                        let _ = self
                            .channel_id
                            .edit_message(
                                &self.http,
                                interim_msg_id,
                                EditMessage::new().embed(restored),
                            )
                            .await;
                        (None, text.to_string())
                    }
                } else {
                    (Some(interim_msg_id), text.to_string())
                }
            } else if self.last_channel_poster == Some(user_id)
                && let Some(last) = &state.last_final
                && last.updated_at.elapsed() <= CONSECUTIVE_MERGE_WINDOW
            {
                let candidate_body = format!("{}\n{text}", last.body);
                if candidate_body.chars().count() <= EMBED_DESCRIPTION_MAX_CHARS {
                    (Some(last.message_id), candidate_body)
                } else {
                    (None, text.to_string())
                }
            } else {
                (None, text.to_string())
            }
        };

        let embed = build_final_embed(&profile, &new_body);

        let final_msg_id = if let Some(msg_id) = target_edit {
            match self
                .channel_id
                .edit_message(&self.http, msg_id, EditMessage::new().embed(embed))
                .await
            {
                Ok(_) => Some(msg_id),
                Err(err) => {
                    self.logger.error(
                        "discord_output",
                        format!(
                            "failed to edit final message {msg_id} in channel {}: {err}",
                            self.channel_id
                        ),
                    );
                    let fallback = build_final_embed(&profile, text);
                    match self
                        .channel_id
                        .send_message(&self.http, CreateMessage::new().embed(fallback))
                        .await
                    {
                        Ok(m) => Some(m.id),
                        Err(send_err) => {
                            self.logger.error(
                                "discord_output",
                                format!(
                                    "failed to send fallback final message in channel {}: {send_err}",
                                    self.channel_id
                                ),
                            );
                            None
                        }
                    }
                }
            }
        } else {
            match self
                .channel_id
                .send_message(&self.http, CreateMessage::new().embed(embed))
                .await
            {
                Ok(sent) => Some(sent.id),
                Err(err) => {
                    self.logger.error(
                        "discord_output",
                        format!(
                            "failed to send final message in channel {}: {err}",
                            self.channel_id
                        ),
                    );
                    None
                }
            }
        };

        if let Some(msg_id) = final_msg_id {
            let state = self.speakers.entry(user_id).or_default();
            state.last_final = Some(LastFinalMessage {
                message_id: msg_id,
                body: new_body,
                updated_at: Instant::now(),
            });
            self.last_channel_poster = Some(user_id);
        }
    }

    async fn finalize_open_interims(&mut self) {
        let open_users: Vec<UserId> = self
            .speakers
            .iter()
            .filter_map(|(&uid, st)| st.interim_message_id.map(|_| uid))
            .collect();

        for user_id in open_users {
            let profile = self.resolve_profile(user_id).await;
            let Some(state) = self.speakers.get_mut(&user_id) else {
                continue;
            };
            let Some(msg_id) = state.interim_message_id.take() else {
                continue;
            };
            let body = if state.interim_extends_last_final {
                match (&state.last_final, state.interim_text.is_empty()) {
                    (Some(last), false) => format!("{}\n{}", last.body, state.interim_text),
                    (Some(last), true) => last.body.clone(),
                    (None, _) => state.interim_text.clone(),
                }
            } else {
                state.interim_text.clone()
            };
            if body.trim().is_empty() {
                continue;
            }
            let embed = build_final_embed(&profile, &body);
            let _ = self
                .channel_id
                .edit_message(&self.http, msg_id, EditMessage::new().embed(embed))
                .await;
        }
    }

    async fn resolve_profile(&mut self, user_id: UserId) -> SpeakerProfile {
        if let Some(cached) = self.profiles.get(&user_id) {
            return cached.clone();
        }
        let profile = match self.guild_id.member(&self.http, user_id).await {
            Ok(member) => SpeakerProfile {
                display_name: member.display_name().to_string(),
                avatar_url: Some(member.face()),
            },
            Err(_) => match user_id.to_user(&self.http).await {
                Ok(user) => SpeakerProfile {
                    display_name: user
                        .global_name
                        .clone()
                        .unwrap_or_else(|| user.name.clone()),
                    avatar_url: Some(user.face()),
                },
                Err(_) => SpeakerProfile {
                    display_name: format!("User {user_id}"),
                    avatar_url: None,
                },
            },
        };
        self.profiles.insert(user_id, profile.clone());
        profile
    }
}

fn build_author(profile: &SpeakerProfile) -> CreateEmbedAuthor {
    let author = CreateEmbedAuthor::new(&profile.display_name);
    match &profile.avatar_url {
        Some(url) => author.icon_url(url),
        None => author,
    }
}

pub fn build_interim_embed(profile: &SpeakerProfile, text: &str, footer: &str) -> CreateEmbed {
    CreateEmbed::default()
        .author(build_author(profile))
        .description(truncate_embed_description(text))
        .footer(CreateEmbedFooter::new(footer))
        .colour(INTERIM_EMBED_COLOUR)
}

pub fn build_final_embed(profile: &SpeakerProfile, text: &str) -> CreateEmbed {
    CreateEmbed::default()
        .author(build_author(profile))
        .description(truncate_embed_description(text))
        .colour(FINAL_EMBED_COLOUR)
        .timestamp(Timestamp::now())
}

pub fn truncate_embed_description(content: &str) -> String {
    let char_count = content.chars().count();
    if char_count <= EMBED_DESCRIPTION_MAX_CHARS {
        return content.to_string();
    }
    let mut out: String = content
        .chars()
        .take(EMBED_DESCRIPTION_MAX_CHARS - 1)
        .collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_interim_and_final_embeds_serialize_expected_fields() {
        let profile = SpeakerProfile {
            display_name: "Alice".to_string(),
            avatar_url: Some("https://cdn.discordapp.com/embed/avatars/0.png".to_string()),
        };

        let interim = serde_json::to_value(build_interim_embed(
            &profile,
            "明日の定例なんですけど",
            "🎙️ 入力中...",
        ))
        .unwrap();
        assert_eq!(interim["author"]["name"], "Alice");
        assert_eq!(
            interim["author"]["icon_url"],
            "https://cdn.discordapp.com/embed/avatars/0.png"
        );
        assert_eq!(interim["description"], "明日の定例なんですけど");
        assert_eq!(interim["footer"]["text"], "🎙️ 入力中...");

        let finalized =
            serde_json::to_value(build_final_embed(&profile, "明日の定例なんですけど")).unwrap();
        assert_eq!(finalized["author"]["name"], "Alice");
        assert_eq!(finalized["description"], "明日の定例なんですけど");
        assert!(finalized.get("footer").is_none());
        assert!(finalized.get("timestamp").is_some());
    }

    #[test]
    fn truncate_multibyte_description_safely_within_4096_chars() {
        let long = "あ".repeat(5000);
        let truncated = truncate_embed_description(&long);
        assert_eq!(truncated.chars().count(), EMBED_DESCRIPTION_MAX_CHARS);
        assert!(truncated.ends_with('…'));
    }
}
