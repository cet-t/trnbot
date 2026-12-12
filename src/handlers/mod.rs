use serenity::{client::FullEvent, prelude::Context};

use crate::common::{is_me, mentioned};

pub async fn event_handler(ctx: &Context, event_type: &FullEvent) -> anyhow::Result<()> {
    match event_type {
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id) && mentioned(new_message, ctx) =>
        {
            let content = new_message.content_safe(&ctx.cache);
            if !content.is_empty() {
                new_message.reply(&ctx.http, content).await?;
            }
        }
        _ => {}
    }

    Ok(())
}
