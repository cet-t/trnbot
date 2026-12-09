use std::{path::Path, time::Duration};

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

#[poise::command(slash_command)]
pub async fn archive(ctx: Context<'_>, channel_id: Option<ChannelId>) -> anyhow::Result<()> {
    let channel_id = channel_id.unwrap_or(ctx.channel_id());

    let make_embed = |msg: &str| {
        CreateEmbed::new()
            .title("")
            .description("")
            .field("対象", channel_id.mention().to_string(), false)
            .field("ステータス", msg, false)
    };

    let msg = ctx
        .send(reply!("").embed(make_embed("🔁 保存中…")).ephemeral(true))
        .await?;

    ctx.defer_ephemeral().await?;

    let archiver = Archiver::from_context(ctx.serenity_context())?;
    let result = archiver
        .archive_channel_with_options(
            channel_id.to_string(),
            "./logs",
            &archive_options(channel_id),
        )
        .await?;

    let src_dir = result.html_path.parent().unwrap();

    let dst_path = format!(
        "./logs/{}.zip",
        src_dir.file_name().and_then(|s| s.to_str()).unwrap()
    );
    let dst_file = Path::new(&dst_path);

    zipper::zip_directory(src_dir, dst_file)?;

    ctx.author()
        .direct_message(
            ctx.http(),
            CreateMessage::default()
                .content(ctx.guild_id().unwrap().name(ctx.cache()).unwrap())
                .add_file(
                    CreateAttachment::file(
                        &File::open(dst_file).await?,
                        dst_file.to_string_lossy(),
                    )
                    .await?,
                ),
        )
        .await?;

    msg.edit(
        ctx,
        reply!("").embed(make_embed("✅ 保存完了")).ephemeral(true),
    )
    .await?;

    Ok(())
}
