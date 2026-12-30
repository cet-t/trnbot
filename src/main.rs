use std::{collections::HashSet, env, sync::Arc};

use anyhow::Context;
use poise::PrefixFrameworkOptions;
use seren::{CommandRegistration, FrameworkConfig, SetupOptions, StartOptions};
use serenity::{
    model::{id::UserId, user::OnlineStatus},
    prelude::GatewayIntents,
};

use crate::{handlers::event_handler, state::BotState};

mod assets;
mod commands;
mod common;
mod exchanger;
mod handlers;
mod quiz_works;
mod state;
mod store;
mod string_calculator;
mod zipper;

rust_i18n::i18n!("locales", fallback = ["ja"]);

fn load_owners() -> anyhow::Result<HashSet<UserId>> {
    Ok(env::var("OWNERS")?
        .split(',')
        .map(str::parse)
        .filter_map(Result::ok)
        .collect())
}

pub const RELEASE: bool = !cfg!(debug_assertions);

#[tokio::main]
async fn main() -> anyhow::Result<!> {
    stt::init_crypto_provider();
    dotenvy::dotenv()?;
    fileserver::validate_link_config()?;

    let stt_config = Arc::new(stt::AppConfig::load()?);
    let gemini_api_key = env::var("GEMINI_API_KEY")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .context("required GEMINI_API_KEY")?;

    let state = Arc::new(BotState::load()?);

    let builder = seren::client_builder(StartOptions {
        token_key: None,
        intents: GatewayIntents::GUILDS
            | GatewayIntents::GUILD_MESSAGES
            | GatewayIntents::GUILD_VOICE_STATES
            | GatewayIntents::MESSAGE_CONTENT,
        framework: FrameworkConfig {
            options: poise::FrameworkOptions {
                prefix_options: PrefixFrameworkOptions {
                    prefix: None,
                    mention_as_prefix: true,
                    ..Default::default()
                },
                commands: commands::commands(),
                event_handler: |fw, evt| Box::pin(async move { event_handler(fw, evt).await }),
                owners: load_owners()?,
                ..Default::default()
            },
            common_commands: None,
            setup: SetupOptions {
                presence: None,
                registration: CommandRegistration::Global,
                log_ready: true,
                custom: None,
            }
            .setup(|ctx, _ready, _fw| {
                Box::pin(async move {
                    let status = if RELEASE {
                        OnlineStatus::DoNotDisturb
                    } else {
                        OnlineStatus::Online
                    };

                    ctx.set_presence(None, status);

                    Ok(())
                })
            }),
        },
    })?
    .type_map_insert::<BotState>(Arc::clone(&state));

    let (builder, stt_manager) =
        stt::register_transcription(builder, stt_config, Some(gemini_api_key));
    let mut client = builder.await?;

    let shard_manager = Arc::clone(&client.shard_manager);
    let stt_manager_shutdown = Arc::clone(&stt_manager);
    let shutdown_handle = tokio::spawn(async move {
        wait_for_shutdown_signal().await;
        stt_manager_shutdown.stop_all().await;
        shard_manager.shutdown_all().await;
    });

    let start_result = client.start().await;
    shutdown_handle.abort();
    stt_manager.stop_all().await;

    let store_cp = state.store.checkpoint().await;
    let quiz_cp = state.quiz_store.checkpoint().await;
    store_cp?;
    quiz_cp?;

    start_result?;

    anyhow::bail!("stop trnbot")
}

async fn wait_for_shutdown_signal() {
    let ctrl_c = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => {
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}
