use serenity::{client::FullEvent, prelude::Context};

use crate::common::{is_me, mentioned};

#[allow(clippy::single_match)]
pub async fn event_handler(ctx: &Context, event_type: &FullEvent) -> anyhow::Result<()> {
    match event_type {
        FullEvent::Message { new_message: msg } if !is_me(msg.author.id) && mentioned(msg, ctx) => {
            let content = msg.content_safe(&ctx.cache);
            if !content.is_empty() {
                msg.reply(&ctx.http, content).await?;
            }
        }
        _ => {}
    }

    Ok(())
}
