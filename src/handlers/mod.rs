use rand::seq::IndexedRandom;
use rand_sfc::Sfc32;
use serenity::model::channel::ReactionType;
use serenity::prelude::Mentionable;
use serenity::{client::FullEvent, model::application::Interaction, prelude::Context};
use thousands::Separable;

use crate::commands::quiz;
use crate::common::{calcable, exchangable, is_me, outsource_nazotoki};
use crate::exchanger;
use crate::string_calculator::parser::TokenParser;

const REACTIONS: &[&str] = &[
    "❤️", "🤔", "🤣", "👀", "👍", "✅", "🤪", "😭", "😘", "💩", "🫂",
];

const NAZOTOKI_SIGN: &str = "謎解きをやりたい";

pub async fn event_handler(ctx: &Context, event_type: &FullEvent) -> anyhow::Result<()> {
    match event_type {
        // 謎解き外部委託
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id)
                && new_message.mentions_me(ctx).await?
                && let Ok(id) = outsource_nazotoki(ctx, new_message).await =>
        {
            let sk_m = id.mention().to_string();
            new_message
                .reply(ctx, NAZOTOKI_SIGN.replace("%Id%", &sk_m))
                .await?;
        }
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id) && new_message.mentions_me(ctx).await? =>
        {
            let mut rng: Sfc32 = rand::make_rng();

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
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id)
                && let Some((v, k)) = exchangable(new_message, ctx) =>
        {
            let rate = exchanger::get_current_rate(&k, "jpy").await?;
            new_message
                .reply(ctx, format!("{}円", (rate * v).separate_with_commas()))
                .await?;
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
