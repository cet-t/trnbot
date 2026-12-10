use seren_ex::{
    CommandRegistration, CommonCommands, FrameworkConfig, SetupOptions, StartOptions, token,
};
use serenity::{model::id::UserId, prelude::GatewayIntents};

use crate::handlers::event_handler;

mod commands;
mod common;
mod handlers;
mod zipper;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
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
                owners: {
                    dotenvy::dotenv()?;
                    let ids: Vec<_> = token!("OWNERS")?
                        .split(',')
                        .map(|s| s.parse::<UserId>())
                        .filter_map(Result::ok)
                        .collect();

                    ids.into_iter().collect()
                },

                ..Default::default()
            },
            common_commands: Some(CommonCommands::Ping | CommonCommands::Info),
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
