use rand::seq::IndexedRandom;
use rand_sfc::Sfc32;
use serenity::{
    client::FullEvent,
    model::channel::{Message, ReactionType},
    prelude::Context,
};

use crate::common::{is_me, mentioned};

#[derive(Debug, Clone, Copy)]
struct Judge;

impl Judge {
    const O: &[&str] = &["⭕️", "✅"];
    const X: &[&str] = &["❌️"];

    pub fn yes() -> Option<ReactionType> {
        let mut rng: Sfc32 = rand::make_rng();

        Self::O
            .choose(&mut rng)
            .map(|&o| ReactionType::Unicode(o.to_owned()))
    }

    pub fn no() -> ReactionType {
        todo!()
    }
}

pub async fn event_handler(ctx: &Context, event_type: &FullEvent) -> anyhow::Result<()> {
    match event_type {
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id) && mentioned(new_message, ctx) =>
        {
            let content = new_message.content_safe(&ctx.cache);
            if !content.is_empty() {
                new_message.reply(&ctx.http, content).await?;

                if let Some(o) = Judge::yes() {
                    new_message.react(&ctx.http, o).await?;
                }
            }
        }
        // FullEvent::Message { new_message } => {
        //     on_message(ctx, new_message).await?;
        // }
        _ => {}
    }

    Ok(())
}

async fn on_message(ctx: &Context, msg: &Message) -> anyhow::Result<()> {
    // msg.react(&ctx.http, ReactionType::Unicode(O.to_owned()))
    //     .await?;

    Ok(())
}
