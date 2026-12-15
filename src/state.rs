use std::sync::Arc;

use anyhow::Context;

use crate::assets::quiz::Quiz;
use crate::quiz_works::llm_judge::LlmJudge;
use crate::store::{QuizStore, Store};

#[derive(Debug, Clone)]
pub struct Assets {
    pub quiz: Quiz,
}

impl Assets {
    pub fn load() -> anyhow::Result<Self> {
        Ok(Self {
            quiz: Quiz::load()?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct BotState {
    pub assets: Assets,
    pub store: Store,
    pub quiz_store: QuizStore,
    pub llm_judge: Option<LlmJudge>,
}

impl BotState {
    pub fn load() -> anyhow::Result<Self> {
        Ok(Self {
            assets: Assets::load()?,
            store: Store::load()?,
            quiz_store: QuizStore::load()?,
            llm_judge: LlmJudge::from_env()?,
        })
    }

    pub fn from_type_map(data: &serenity::prelude::TypeMap) -> anyhow::Result<Arc<Self>> {
        data.get::<Self>()
            .cloned()
            .context("BotState が初期化されていません")
    }

    pub async fn from_serenity(ctx: &serenity::prelude::Context) -> anyhow::Result<Arc<Self>> {
        let data = ctx.data.read().await;
        Self::from_type_map(&data)
    }

    pub async fn from_ctx(ctx: seren_ex::Context<'_>) -> anyhow::Result<Arc<Self>> {
        Self::from_serenity(ctx.serenity_context()).await
    }
}

impl serenity::prelude::TypeMapKey for BotState {
    type Value = Arc<Self>;
}
