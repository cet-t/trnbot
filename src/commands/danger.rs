use poise::CreateReply;
use seren_ex::Context;
use serenity::model::channel::Message;

#[poise::command(
    slash_command,
    name_localized("ja", "メッセージを削除"),
    description_localized("ja", "他ボット/メンバーのメッセージは削除不可")
)]
pub async fn delete_msg(
    ctx: Context<'_>,
    #[name_localized("ja", "メッセージのリンク")] msg: Message,
) -> anyhow::Result<()> {
    if msg.author.id == ctx.data().bot_id {
        let r = ctx
            .send(CreateReply::default().content("削除するよ").ephemeral(true))
            .await?;
        msg.delete(ctx).await?;
        r.edit(
            ctx,
            CreateReply::default().content("削除したよ").ephemeral(true),
        )
        .await?;
    } else {
        ctx.send(
            CreateReply::default()
                .content("削除できないよ")
                .ephemeral(true),
        )
        .await?;
    }

    Ok(())
}
