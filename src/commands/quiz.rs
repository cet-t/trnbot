use std::io::Read;
use std::time::Duration;
use std::{fs, io::Write, path::Path};

use ::serenity::builder::{
    CreateActionRow, CreateButton, CreateInteractionResponse, CreateInteractionResponseMessage,
};
use ::serenity::collector::ComponentInteractionCollector;
use ::serenity::futures::StreamExt;
use ::serenity::model::application::ButtonStyle;
use ::serenity::model::id::UserId;
use ::serenity::prelude::Mentionable;
use ::serenity::utils::CreateQuickModal;
use moelle_a::{Sfc64, moelle::Rng};
use poise::CreateReply;
use poise::serenity_prelude as serenity;
use seren_ex::Context;
use serenity::builder::{CreateEmbed, CreateEmbedFooter, EditMessage};

use crate::quiz_works::types::Quiz;

const BASE_URL: &str = "https://quiz-works.com/detail";
const INDEX_MIN: i64 = 1;
const INDEX_MAX: i64 = 19344;

const QUIZ_DIR: &str = "quiz";

const BTN_ANSWER: &str = "btn_answer";

const FIELD_THEME: usize = 0;
const FIELD_TAG: usize = 1;
const FIELD_DIFFICULTY: usize = 2;
const FIELD_ANSWER: usize = 3;

const MAX_ANSWERS: usize = 3;

#[poise::command(
    slash_command,
    name_localized("ja", "クイズ"),
    description_localized("ja", "ふつうのクイズ")
)]
pub async fn quiz_normal(ctx: Context<'_>) -> anyhow::Result<()> {
    let mut rng = {
        let id = ctx.author().id.get();
        let now = chrono::Utc::now().timestamp_millis() as u64;
        Sfc64::from(id.wrapping_mul(now))
    };

    let index = rng.randi(INDEX_MIN, INDEX_MAX);
    let url = format!("{BASE_URL}/{index}");
    let response = reqwest::get(&url).await?;
    let text = response.text().await?;
    let quiz = Quiz::parse(&text)?;

    let tags_s = {
        let s: Vec<_> = quiz.tags.iter().map(|tag| format!("||#{tag}||")).collect();
        s.join(" ")
    };

    let diff_s = {
        let v = quiz
            .difficulty
            .map(|d| format!("{d:.1}"))
            .unwrap_or("-".to_owned());
        format!("{v} / 5.0")
    };

    // 順序を保持したいため Vec
    let mut answers = Vec::<UserId>::new();

    let rep_h = ctx
        .send(
            CreateReply::default()
                .embed(
                    CreateEmbed::default()
                        .field(quiz.question, "", false)
                        .field("タグ", tags_s, false)
                        .field("難易度", diff_s, false)
                        .field("正解者", "-", false)
                        .footer(CreateEmbedFooter::new(&url)),
                )
                .components(vec![answer_buttons(false)]),
        )
        .await?;

    let mut msg = rep_h.into_message().await?;
    let msg_id = msg.id;

    let make_msg = |label: String| {
        CreateInteractionResponse::Message(
            CreateInteractionResponseMessage::new()
                .content(label)
                .ephemeral(true),
        )
    };

    let serenity_ctx = ctx.serenity_context().clone();
    let fields = msg.embeds.first().map(|e| e.fields.clone()).unwrap();
    tokio::spawn(async move {
        let mut interactions = ComponentInteractionCollector::new(&serenity_ctx)
            .message_id(msg_id)
            .stream();

        while let Some(interaction) = interactions.next().await {
            if interaction.data.custom_id.as_str() != BTN_ANSWER {
                continue;
            }

            let Ok(Some(modal_r)) = interaction
                .quick_modal(
                    &serenity_ctx,
                    CreateQuickModal::new("クイズ")
                        .timeout(Duration::from_secs(60))
                        .short_field("回答"),
                )
                .await
            else {
                continue;
            };

            if is_correct(modal_r.inputs.first(), &quiz.answer) {
                let _ = modal_r
                    .interaction
                    .create_response(&serenity_ctx, make_msg("aiueo".to_owned()))
                    .await;
                continue;
            };

            if !answers.contains(&interaction.user.id) {
                answers.push(interaction.user.id);
            }

            let _ = modal_r
                .interaction
                .create_response(&serenity_ctx, make_msg("お…？".to_owned()))
                .await;

            let answers_s = {
                let s: Vec<_> = answers
                    .iter()
                    .enumerate()
                    .map(|(i, id)| format!("{}. {}", i + 1, id.mention()))
                    .collect();
                s.join("\n")
            };

            let theme = fields.get(FIELD_THEME).unwrap();
            let tags = fields.get(FIELD_TAG).unwrap();
            let diff = fields.get(FIELD_DIFFICULTY).unwrap();
            let answers = fields.get(FIELD_ANSWER).unwrap();

            let edit = EditMessage::new().embed(
                CreateEmbed::default()
                    .field(&theme.name, &theme.value, false)
                    .field(&tags.name, &tags.value, false)
                    .field(&diff.name, &diff.value, false)
                    .field(&answers.name, answers_s, false),
            );
            let _ = msg.edit(&serenity_ctx, edit).await;
        }
    })
    .await?;

    Ok(())
}

fn is_correct(input: Option<&String>, cor: &str) -> bool {
    input
        .map(|a| a.trim().to_string())
        .map(|s| cor == s)
        .unwrap_or(false)
}

fn answer_buttons(disabled: bool) -> CreateActionRow {
    CreateActionRow::Buttons(vec![
        CreateButton::new(BTN_ANSWER)
            .label("答える")
            .style(ButtonStyle::Success)
            .disabled(disabled),
    ])
}
