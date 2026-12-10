use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use chrono::Local;
use discord_archiver::{
    ArchiveImageMode, ArchiveOptions, Archiver, CollectOptions, DEFAULT_MAX_INLINE_BYTES,
    RenderArchiveHtmlOptions,
};
use seren_ex::{Context, reply};
use serenity::{
    builder::{CreateAttachment, CreateEmbed, CreateMessage},
    model::id::ChannelId,
    prelude::Mentionable,
};
use tokio::fs::File;

use crate::zipper;

const LOG_DIR: &str = "logs";

fn archive_options(id: ChannelId) -> ArchiveOptions {
    let now = Local::now();

    ArchiveOptions {
        collect: CollectOptions {
            folder_name: Some(format!("{id}_{}", now.format("%Y%m%d%H%M%S"))),
            resolve_member_nicknames: true,
            download_assets: true,
            asset_timeout: Duration::ZERO,
        },
        html: RenderArchiveHtmlOptions {
            image_mode: ArchiveImageMode::Relative,
            max_inline_bytes: DEFAULT_MAX_INLINE_BYTES,
        },
    }
}

async fn notify(ctx: &Context<'_>, dst_file: &Path) -> anyhow::Result<()> {
    let file = {
        let f = File::open(dst_file).await?;
        CreateAttachment::file(&f, dst_file.to_string_lossy()).await?
    };

    let guild_id = ctx.guild_id().unwrap_or_default().get();
    let channel_id = ctx.channel_id().get();
    let msg = CreateMessage::default()
        .content(format!(
            "https://discord.com/channels/{guild_id}/{channel_id}"
        ))
        .add_file(file);

    ctx.author().direct_message(ctx.http(), msg).await?;

    Ok(())
}

#[poise::command(slash_command)]
pub async fn archive(ctx: Context<'_>, channel_id: Option<ChannelId>) -> anyhow::Result<()> {
    let channel_id = channel_id.unwrap_or(ctx.channel_id());

    let make_msg = |msg: &str| {
        reply!("")
            .embed(
                CreateEmbed::new()
                    .title("")
                    .description("")
                    .field("対象", channel_id.mention().to_string(), false)
                    .field("ステータス", msg, false),
            )
            .ephemeral(true)
    };

    let msg = ctx.send(make_msg("🔁 保存中…")).await?;

    ctx.defer_ephemeral().await?;

    let archiver = Archiver::from_context(ctx.serenity_context())?;
    let Ok(result) = archiver
        .archive_channel_with_options(
            channel_id.to_string(),
            format!("./{LOG_DIR}"),
            &archive_options(channel_id),
        )
        .await
    else {
        msg.edit(ctx, make_msg("🚫 保存失敗！履歴どっかいった！"))
            .await?;
        return Ok(());
    };

    let Some(src_dir) = result.html_path.parent() else {
        msg.edit(ctx, make_msg("🚫 保存失敗！なんで？")).await?;
        return Ok(());
    };

    let Some(dst_name) = src_dir.file_name().and_then(OsStr::to_str) else {
        msg.edit(ctx, make_msg("🚫 保存失敗！保存先わけわかめ！"))
            .await?;
        return Ok(());
    };
    let dst_path = format!("./{LOG_DIR}/{dst_name}.zip");
    let dst_file = Path::new(&dst_path);

    if zipper::zip_directory(src_dir, dst_file).is_err() {
        msg.edit(ctx, make_msg("🚫 保存失敗！ZIP圧縮ミス！"))
            .await?;
        return Ok(());
    }

    notify(&ctx, dst_file).await?;

    msg.edit(ctx, make_msg("✅ 保存完了")).await?;

    Ok(())
}

#[poise::command(slash_command, owners_only)]
pub async fn cleanup(ctx: Context<'_>) -> anyhow::Result<()> {
    let dir = PathBuf::from(LOG_DIR);
    fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .try_for_each(|path| {
            if path.is_dir() {
                fs::remove_dir_all(path)?;
            } else if path.is_file() {
                fs::remove_file(path)?;
            }

            anyhow::Ok(())
        })?;

    ctx.send(reply!("cleanup").ephemeral(true)).await?;

    Ok(())
}
