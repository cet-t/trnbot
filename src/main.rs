use seren_ex::{CommandRegistration, FrameworkConfig, SetupOptions, StartOptions, token};
use serenity::{model::id::UserId, prelude::GatewayIntents};

use crate::handlers::event_handler;

mod commands;
mod common;
mod file_server;
mod handlers;
mod quiz_works;
mod zipper;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv()?;
    file_server::spawn().await?;
    file_server::spawn_tunnel().await?;

    seren_ex::start(StartOptions {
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
    })
    .await?;

    Ok(())
}
