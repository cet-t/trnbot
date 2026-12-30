use poise::FrameworkContext;
use rand::seq::IndexedRandom;
use serenity::model::channel::{Message, ReactionType};
use serenity::{client::FullEvent, model::application::Interaction};

use crate::commands::quiz;
use crate::common::{calcable, exchangable, is_me, outsource_nazotoki};

mod computes;
mod outsource;
mod skb_quiz_failure;

const REACTIONS: &[&str] = &[
    "❤️", "🤔", "🤣", "👀", "👍", "✅", "🤪", "😭", "😘", "💩", "🫂",
];

/// ignore prefix command
fn is_mention_prefix_command(
    fw: FrameworkContext<'_, seren::Data, anyhow::Error>,
    msg: &Message,
) -> bool {
    if msg.author.bot {
        return false;
    }

    let Some(rest) = msg
        .content
        .strip_prefix("<@")
        .map(|s| s.trim_start_matches('!'))
        .and_then(|s| s.strip_prefix(&fw.bot_id().to_string()))
        .and_then(|s| s.strip_prefix('>'))
        .map(str::trim_start)
    else {
        return false;
    };

    let mut command_tree = Vec::new();
    poise::dispatch::find_command(
        &fw.options.commands,
        rest,
        fw.options.prefix_options.case_insensitive_commands,
        &mut command_tree,
    )
    .is_some()
        && command_tree
            .last()
            .is_some_and(|c| c.prefix_action.is_some())
}

pub async fn event_handler(
    fw: FrameworkContext<'_, seren::Data, anyhow::Error>,
    event_type: &FullEvent,
) -> anyhow::Result<()> {
    let ctx = fw.serenity_context;

    match event_type {
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id)
                && new_message.mentions_me(ctx).await?
                && let Ok(id) = outsource_nazotoki(ctx, new_message).await =>
        {
            outsource::nazotoki(ctx, new_message, id).await?;
        }
        FullEvent::Message { new_message }
            if !is_me(new_message.author.id)
                && new_message.mentions_me(ctx).await?
                && !is_mention_prefix_command(fw, new_message) =>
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
