use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use chrono::Local;
use discord_archiver::{
    ArchiveImageMode, ArchiveOptions, Archiver, CollectOptions, DEFAULT_MAX_INLINE_BYTES,
    RenderArchiveHtmlOptions,
};
use poise::CreateReply;
use rust_i18n::t;
use seren::{Context, reply, toolkit::Bool};
use serenity::{
    builder::{CreateEmbed, CreateMessage},
    model::{Colour, channel::MessageFlags, id::ChannelId},
    prelude::Mentionable,
};

use crate::zipper;

mod colours {
    use serenity::model::{Colour, colour::colours::branding::GREEN};

    pub const SUCCESS: Colour = GREEN;
    pub const WORKING: Colour = Colour::BLUE;
    pub const FAILURE: Colour = Colour::RED;
}

#[poise::command(
    slash_command,
    name_localized("ja", "履歴を保存"),
    description_localized("ja", "履歴を保存しDMに送信する")
)]
pub async fn archive(
    ctx: Context<'_>,
    #[name_localized("ja", "保存するチャンネル")]
    #[description_localized(
        "ja",
        "保存するチャンネル、テキストチャットのみ対応/既定値: コマンドを実行したチャンネル"
    )]
    channel_id: Option<ChannelId>,
    #[name_localized("ja", "動画ファイルをダウンロード")]
    #[description_localized(
        "ja",
        "動画ファイルをダウンロードするか、容量を超過する場合はいいえ/規定値: はい"
    )]
    download_video: Option<Bool>,
) -> anyhow::Result<()> {
    let timer = Instant::now();

    let channel_id = channel_id.unwrap_or_else(|| ctx.channel_id());
    let download_video = download_video.unwrap_or(Bool::True);
    let locale = ctx.locale().unwrap_or("ja");

    let make_msg = |msg: &str, col: Colour| {
        CreateReply::default()
            .embed(
                CreateEmbed::new()
                    .title("")
                    .description("")
                    .field(
                        t!("archive.field.target", locale = locale),
                        channel_id.mention().to_string(),
                        false,
                    )
                    .field(t!("archive.field.status", locale = locale), msg, false)
                    .colour(col),
            )
            .ephemeral(true)
    };

    let msg = ctx
        .send(make_msg(
            &t!("archive.status.saving", locale = locale),
            colours::WORKING,
        ))
        .await?;

    ctx.defer_ephemeral().await?;

    let archive_dir = PathBuf::from(fileserver::LOG_DIR);
    fs::create_dir_all(&archive_dir)?;

    let archiver = Archiver::from_context(ctx.serenity_context())?;
    let Ok(result) = archiver
        .archive_channel_with_options(
            channel_id.to_string(),
            format!("./{}", fileserver::LOG_DIR),
            &archive_options(channel_id, download_video),
        )
        .await
    else {
        msg.edit(
            ctx,
            make_msg(
                &t!("archive.error.archive_failed", locale = locale),
                colours::FAILURE,
            ),
        )
        .await?;
        return Ok(());
    };

    let Some(src_dir) = result.html_path.parent() else {
        msg.edit(
            ctx,
            make_msg(
                &t!("archive.error.missing_parent_dir", locale = locale),
                colours::FAILURE,
            ),
        )
        .await?;
        return Ok(());
    };

    let Some(dst_name) = src_dir.file_name().and_then(OsStr::to_str) else {
        msg.edit(
            ctx,
            make_msg(
                &t!("archive.error.missing_dir_name", locale = locale),
                colours::FAILURE,
            ),
        )
        .await?;
        return Ok(());
    };

    let Ok(zip_filename) = fileserver::make_zip_filename(dst_name) else {
        msg.edit(
            ctx,
            make_msg(
                &t!("archive.error.zip_filename_failed", locale = locale),
                colours::FAILURE,
            ),
        )
        .await?;
        return Ok(());
    };
    let dst_path = format!("./{}/{zip_filename}", fileserver::LOG_DIR);
    let dst_file = Path::new(&dst_path);

    if zipper::zip_directory(src_dir, dst_file).is_err() {
        msg.edit(
            ctx,
            make_msg(
                &t!("archive.error.zip_failed", locale = locale),
                colours::FAILURE,
            ),
        )
        .await?;
        return Ok(());
    }

    let Ok(link) = fileserver::create_download_link(&zip_filename) else {
        msg.edit(
            ctx,
            make_msg(
                &t!("archive.error.link_failed", locale = locale),
                colours::FAILURE,
            ),
        )
        .await?;
        return Ok(());
    };

    if send_dm(&ctx, &link, locale).await.is_err() {
        msg.edit(
            ctx,
            make_msg(
                &t!("archive.error.dm_failed", locale = locale),
                colours::FAILURE,
            ),
        )
        .await?;
        return Ok(());
    }

    let elapsed = timer.elapsed().as_secs();
    msg.edit(
        ctx,
        make_msg(
            &t!(
                "archive.status.completed",
                locale = locale,
                elapsed = elapsed
            ),
            colours::SUCCESS,
        ),
    )
    .await?;

    Ok(())
}

#[poise::command(slash_command, owners_only)]
pub async fn cleanup(ctx: Context<'_>) -> anyhow::Result<()> {
    let dir = PathBuf::from(fileserver::LOG_DIR);
    if dir.exists() {
        let paths = fs::read_dir(dir)?
            .filter_map(Result::ok)
            .map(|e| e.path());

        for path in paths {
            if path.is_dir() {
                fs::remove_dir_all(path)?;
            } else if path.is_file() {
                fs::remove_file(path)?;
            }
        }
    }

    ctx.send(reply!("cleanup").ephemeral(true)).await?;

    Ok(())
}

fn archive_options(id: ChannelId, download_video: impl Into<bool>) -> ArchiveOptions {
    let now = Local::now();

    ArchiveOptions {
        collect: CollectOptions {
            folder_name: Some(format!("{id}_{}", now.format("%Y%m%d%H%M%S"))),
            resolve_member_nicknames: true,
            download_assets: true,
            download_videos: download_video.into(), // 容量超過防止でダウンロードしない
            asset_timeout: Duration::ZERO,
        },
        html: RenderArchiveHtmlOptions {
            image_mode: ArchiveImageMode::Relative,
            max_inline_bytes: DEFAULT_MAX_INLINE_BYTES,
        },
    }
}

async fn send_dm(
    ctx: &Context<'_>,
    link: &fileserver::DownloadLink,
    locale: &str,
) -> anyhow::Result<()> {
    let guild_id = ctx.guild_id().unwrap_or_default().get();
    let channel_id = ctx.channel_id().get();
    let msg = CreateMessage::default()
        .content(format!(
            "https://discord.com/channels/{guild_id}/{channel_id}\n\
             📦 {}: {}\n\
             ⏳ {}: <t:{}:F> (<t:{}:R>)",
            t!("archive.dm.download", locale = locale),
            link.url,
            t!("archive.dm.expires_at", locale = locale),
            link.expires_at,
            link.expires_at
        ))
        .flags(MessageFlags::SUPPRESS_NOTIFICATIONS);

    ctx.author().direct_message(ctx.http(), msg).await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use rust_i18n::t;

    #[test]
    fn archive_locale_keys_resolve_and_fallback_to_ja() {
        let keys = [
            "archive.field.target",
            "archive.field.status",
            "archive.status.saving",
            "archive.error.archive_failed",
            "archive.error.missing_parent_dir",
            "archive.error.missing_dir_name",
            "archive.error.zip_filename_failed",
            "archive.error.zip_failed",
            "archive.error.link_failed",
            "archive.error.dm_failed",
            "archive.dm.download",
            "archive.dm.expires_at",
        ];

        for key in keys {
            let ja = t!(key, locale = "ja");
            let en = t!(key, locale = "en");
            let en_us = t!(key, locale = "en-US");
            let fallback = t!(key, locale = "fr");

            assert!(!ja.is_empty(), "{key} should not be empty for ja");
            assert_ne!(ja, format!("ja.{key}"), "{key} missing for ja");
            assert!(!en.is_empty(), "{key} should not be empty for en");
            assert_ne!(en, format!("en.{key}"), "{key} missing for en");
            assert_ne!(en, ja, "{key} should have an English translation");
            assert_eq!(en_us, en, "{key} should resolve en-US to en");
            assert_eq!(
                fallback, ja,
                "{key} should fall back to ja for unknown locale"
            );
        }

        assert_eq!(
            t!("archive.status.completed", locale = "ja", elapsed = 12),
            "✅ 保存完了 (12 秒)"
        );
        assert_eq!(
            t!("archive.status.completed", locale = "en-US", elapsed = 12),
            "✅ Archive complete (12s)"
        );
        assert_eq!(
            t!("archive.status.completed", locale = "fr", elapsed = 12),
            "✅ 保存完了 (12 秒)"
        );
    }
}
