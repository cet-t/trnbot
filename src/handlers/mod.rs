use rand::seq::IndexedRandom;
use rand_sfc::Sfc32;
use serenity::model::channel::ReactionType;
use serenity::{client::FullEvent, model::application::Interaction, prelude::Context};

use crate::commands::quiz;
use crate::common::{calcable, is_me, mentioned};
use crate::string_calculator::parser::TokenParser;

const REACTIONS: &[&str] = &[
    "❤️", "🤔", "🤣", "👀", "👍", "✅", "🤪", "😭", "😘", "💩", "🫂",
];

pub async fn event_handler(ctx: &Context, event_type: &FullEvent) -> anyhow::Result<()> {
    match event_type {
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id) && mentioned(new_message, ctx) =>
        {
            let mut rng: Sfc32 = rand::make_rng::<Sfc32>();

            if let Some(reaction) = REACTIONS.choose(&mut rng) {
                new_message
                    .react(&ctx.http, ReactionType::Unicode(reaction.to_string()))
                    .await?;
            }
        }
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id)
                && let Some(binding) = calcable(new_message, ctx) =>
        {
            let mut parser = TokenParser::new(&binding);
            let res = parser.parse_expression()?;
            new_message.reply(&ctx, format!("{res}")).await?;
        }
        FullEvent::InteractionCreate {
            interaction: Interaction::Component(component),
        } if quiz::is_quiz_button(&component.data.custom_id) => {
            let ctx = ctx.clone();
            let component = component.clone();
            tokio::spawn(async move {
                if let Err(e) = quiz::handle_component_interaction(ctx, component).await {
                    eprintln!("{e:#}");
                }
            });
        }
        _ => {}
    }

    Ok(())
}
