use std::sync::Arc;

use anyhow::{Context as _, bail};
use poise::CreateReply;
use rust_i18n::t;
use seren::{Context, VoiceChannel};
use serenity::{
    all::{Colour, CreateMessage, GuildChannel, Mentionable},
    builder::CreateEmbed,
    model::colour::colours::branding::GREEN,
};

use stt::{GuildTranscriptionManager, StartError, TranscriptionManagerKey};

async fn get_manager(ctx: Context<'_>) -> anyhow::Result<Arc<GuildTranscriptionManager>> {
    let data = ctx.serenity_context().data.read().await;
    data.get::<TranscriptionManagerKey>().cloned().context("")
}

#[poise::command(
    slash_command,
    guild_only,
    subcommands("start", "stop", "status"),
    subcommand_required,
    name_localized("ja", "文字起こし")
)]
pub async fn transcribe(_ctx: Context<'_>) -> anyhow::Result<()> {
    Ok(())
}

#[poise::command(slash_command, guild_only, name_localized("ja", "開始"))]
pub async fn start(
    ctx: Context<'_>,
    #[description = "Output channel for transcripts (defaults to this channel)"]
    #[description_localized("ja", "文字起こし結果の出力先チャンネル（未指定時はこのチャンネル）")]
    #[channel_types("Text", "Voice", "PublicThread", "PrivateThread", "News")]
    channel: Option<GuildChannel>,
) -> anyhow::Result<()> {
    ctx.defer().await?;

    let locale = ctx.locale().unwrap_or("ja");

    let Some(guild_id) = ctx.guild_id() else {
        return Ok(());
    };

    let Some(voice_channel_id) = ctx.get_voice_channel().await else {
        return Ok(());
    };

    let output_channel_id = channel.map(|c| c.id).unwrap_or_else(|| ctx.channel_id());
    let manager = get_manager(ctx).await?;

    if let Err(err) = manager
        .start(
            ctx.serenity_context(),
            guild_id,
            voice_channel_id,
            output_channel_id,
            t!("transcribe.output.interim_footer", locale = locale).into_owned(),
        )
        .await
    {
        let key = match err {
            StartError::Disabled => "transcribe.error.disabled",
            StartError::MissingApiKey => "transcribe.error.missing_api_key",
            StartError::AlreadyRunning => "transcribe.error.already_running",
            StartError::VoiceJoinFailed => "transcribe.error.voice_join_failed",
            StartError::SongbirdNotInitialized => bail!(""),
        };
        bail!("{}", t!(key, locale = locale));
    }

    let notify_on_join = manager.config().transcription.output.notify_on_join;
    let notice_embed = CreateEmbed::default()
        .title(t!("transcribe.start.title", locale = locale))
        .field(
            t!("transcribe.start.field.voice_channel", locale = locale),
            voice_channel_id.mention().to_string(),
            true,
        )
        .field(
            t!("transcribe.start.field.output_channel", locale = locale),
            output_channel_id.mention().to_string(),
            true,
        )
        .colour(GREEN);

    if notify_on_join && output_channel_id != ctx.channel_id() {
        output_channel_id
            .send_message(
                &ctx.serenity_context().http,
                CreateMessage::new().embed(notice_embed.clone()),
            )
            .await?;
    }

    ctx.send(CreateReply::default().embed(notice_embed)).await?;

    Ok(())
}

#[poise::command(slash_command, guild_only, name_localized("ja", "終了"))]
pub async fn stop(ctx: Context<'_>) -> anyhow::Result<()> {
    ctx.defer().await?;

    let locale = ctx.locale().unwrap_or("ja");

    let Some(guild_id) = ctx.guild_id() else {
        return Ok(());
    };

    let manager = get_manager(ctx).await?;
    let was_running = manager.stop(ctx.serenity_context(), guild_id).await?;

    let embed = if was_running {
        CreateEmbed::default()
            .title(t!("transcribe.stop.title", locale = locale))
            .colour(GREEN)
    } else {
        CreateEmbed::default()
            .description(t!("transcribe.stop.not_running", locale = locale))
            .colour(Colour::from_rgb(0x95, 0xA5, 0xA6))
    };

    ctx.send(CreateReply::default().embed(embed)).await?;

    Ok(())
}

#[poise::command(slash_command, guild_only, name_localized("ja", "ステータス"))]
pub async fn status(ctx: Context<'_>) -> anyhow::Result<()> {
    ctx.defer_ephemeral().await?;

    let locale = ctx.locale().unwrap_or("ja");

    let Some(guild_id) = ctx.guild_id() else {
        let embed = CreateEmbed::default()
            .description(t!("transcribe.error.guild_only", locale = locale))
            .colour(Colour::RED);
        ctx.send(CreateReply::default().embed(embed).ephemeral(true))
            .await?;
        return Ok(());
    };

    let manager = get_manager(ctx).await?;
    let Some(stat) = manager.status(guild_id) else {
        let embed = CreateEmbed::default()
            .description(t!("transcribe.status.not_running", locale = locale))
            .colour(Colour::from_rgb(0x95, 0xA5, 0xA6));
        ctx.send(CreateReply::default().embed(embed).ephemeral(true))
            .await?;
        return Ok(());
    };

    let elapsed_str = {
        let total_secs = stat.elapsed.as_secs();
        let hours = total_secs / 3600;
        let mins = (total_secs % 3600) / 60;
        let secs = total_secs % 60;

        if hours > 0 {
            t!(
                "transcribe.status.elapsed.hours",
                locale = locale,
                hours = hours,
                mins = format!("{mins:02}"),
                secs = format!("{secs:02}")
            )
        } else {
            t!(
                "transcribe.status.elapsed.minutes",
                locale = locale,
                mins = mins,
                secs = format!("{secs:02}")
            )
        }
    };

    let total_tokens = stat
        .usage
        .prompt_tokens
        .saturating_add(stat.usage.candidates_tokens);

    let embed = CreateEmbed::default()
        .title(t!("transcribe.status.title", locale = locale))
        .field(
            t!("transcribe.status.field.voice_channel", locale = locale),
            stat.voice_channel_id.mention().to_string(),
            true,
        )
        .field(
            t!("transcribe.status.field.output_channel", locale = locale),
            stat.output_channel_id.mention().to_string(),
            true,
        )
        .field(
            t!("transcribe.status.field.active_speakers", locale = locale),
            stat.active_speaker_sessions.to_string(),
            false,
        )
        .field(
            t!("transcribe.status.field.elapsed", locale = locale),
            format!("**{elapsed_str}**"),
            false,
        )
        .field(
            t!("transcribe.status.field.estimated_tokens", locale = locale),
            format!(
                "**{total_tokens}** (In: {} / Out: {})",
                stat.usage.prompt_tokens, stat.usage.candidates_tokens,
            ),
            false,
        )
        .field(
            t!("transcribe.status.field.rotations", locale = locale),
            stat.rotations.to_string(),
            false,
        )
        .field(
            t!("transcribe.status.field.reconnects", locale = locale),
            stat.reconnects.to_string(),
            false,
        )
        .field(
            t!("transcribe.status.field.dropped_frames", locale = locale),
            stat.dropped_frames.to_string(),
            false,
        );

    ctx.send(CreateReply::default().embed(embed).ephemeral(true))
        .await?;
    Ok(())
}
