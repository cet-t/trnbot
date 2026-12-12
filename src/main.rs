use std::sync::Arc;

use seren_ex::{CommandRegistration, FrameworkConfig, SetupOptions, StartOptions, token};
use serenity::{model::id::UserId, prelude::GatewayIntents};

use crate::{handlers::event_handler, state::BotState};

mod assets;
mod commands;
mod common;
mod handlers;
mod quiz_works;
mod state;
mod zipper;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv()?;
    fileserver::validate_link_config()?;

    let state = Arc::new(BotState::load()?);

    let mut client = seren_ex::client_builder(StartOptions {
        token_key: None,
        intents: GatewayIntents::GUILDS
            | GatewayIntents::GUILD_MESSAGES
            | GatewayIntents::MESSAGE_CONTENT,
        framework: FrameworkConfig {
            options: poise::FrameworkOptions {
                commands: commands::commands(),
                event_handler: |_fw, evt| {
                    Box::pin(async move { event_handler(_fw.serenity_context, evt).await })
                },
                owners: token!("OWNERS")?
                    .split(',')
                    .map(|s| s.parse::<UserId>())
                    .filter_map(Result::ok)
                    .collect(),
                ..Default::default()
            },
            common_commands: None,
            setup: SetupOptions {
                presence: None,
                registration: CommandRegistration::Global,
                log_ready: true,
                custom: None,
            },
        },
    })?
    .type_map_insert::<BotState>(state)
    .await?;

    client.start().await?;

    Ok(())
}
