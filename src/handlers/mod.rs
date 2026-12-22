use rand::seq::IndexedRandom;
use serenity::model::channel::ReactionType;
use serenity::{client::FullEvent, model::application::Interaction, prelude::Context};

use crate::commands::quiz;
use crate::common::{calcable, exchangable, is_me, outsource_nazotoki};

mod computes;
mod outsource;

const REACTIONS: &[&str] = &[
    "❤️", "🤔", "🤣", "👀", "👍", "✅", "🤪", "😭", "😘", "💩", "🫂",
];

pub async fn event_handler(ctx: &Context, event_type: &FullEvent) -> anyhow::Result<()> {
    match event_type {
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id)
                && new_message.mentions_me(ctx).await?
                && let Ok(id) = outsource_nazotoki(ctx, new_message).await =>
        {
            outsource::nazotoki(ctx, new_message, id).await?;
        }
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id) && new_message.mentions_me(ctx).await? =>
        {
            let mut rng: rand_sfc::Sfc32 = rand::make_rng();

            if let Some(&reaction) = REACTIONS.choose(&mut rng) {
                new_message
                    .react(&ctx.http, ReactionType::Unicode(reaction.to_owned()))
                    .await?;
            }
        }
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id)
                && let Some(binding) = calcable(new_message, ctx) =>
        {
            computes::calculate(ctx, new_message, &binding).await?;
        }
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id)
                && let Some((v, k)) = exchangable(new_message, ctx) =>
        {
            computes::exchange(ctx, new_message, k, v).await?;
        }
        FullEvent::InteractionCreate {
            interaction: Interaction::Component(component),
        } if quiz::is_quiz_button(&component.data.custom_id) => {
            let ctx = ctx.clone();
            let component = component.clone();
            tokio::spawn(async move {
                let _ = quiz::handle_component_interaction(ctx, component).await;
            });
        }
        _ => {}
    }

    Ok(())
}
