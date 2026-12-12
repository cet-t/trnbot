use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, watch};

use ::serenity::builder::{
    CreateActionRow, CreateButton, CreateInteractionResponse, CreateInteractionResponseMessage,
};
use ::serenity::collector::ComponentInteractionCollector;
use ::serenity::futures::StreamExt;
use ::serenity::model::Colour;
use ::serenity::model::application::ButtonStyle;
use ::serenity::model::channel::{EmbedField, Message};
use ::serenity::model::id::UserId;
use ::serenity::prelude::Mentionable;
use ::serenity::utils::CreateQuickModal;
use poise::CreateReply;
use poise::serenity_prelude as serenity;
use rand::{RngExt, SeedableRng};
use rand_sfc::Sfc64;
use seren_ex::Context;
use serenity::builder::{CreateEmbed, CreateEmbedFooter, EditMessage};

use crate::quiz_works::common::{BASE_URL, INDEX_RANGE, diff_to_colour};
use crate::quiz_works::types::Quiz;
use crate::state::BotState;

const _QUIZ_DIR: &str = "quiz";

const BTN_ANSWER: &str = "btn_answer";
const BTN_CLOSE: &str = "btn_close";

const FIELD_THEME: usize = 0;
const FIELD_TAG: usize = 1;
const FIELD_DIFFICULTY: usize = 2;
const FIELD_ANSWERS: usize = 3;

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
        Sfc64::seed_from_u64(id.wrapping_mul(now))
    };

    let bot_state = BotState::from_ctx(ctx).await?;

    let index = rng.random_range(INDEX_RANGE);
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

    let colour_e = diff_to_colour(quiz.difficulty);
    let rep_h = ctx
        .send(
            CreateReply::default()
                .embed(
                    CreateEmbed::default()
                        .colour(colour_e)
                        .field(quiz.question, "", false)
                        .field("タグ", tags_s, false)
                        .field("難易度", diff_s, false)
                        .field("正解者", "-", false)
                        .footer(CreateEmbedFooter::new(&url)),
                )
                .components(vec![answer_buttons(false)]),
        )
        .await?;

    let msg = rep_h.into_message().await?;
    let msg_id = msg.id;

    let serenity_ctx = ctx.serenity_context().clone();
    let fields = Arc::new(msg.embeds.first().map(|e| e.fields.clone()).unwrap());
    let quiz_answer = Arc::new(quiz.answer);
    let url = Arc::new(url);
    let state = Arc::new(Mutex::new(QuizState {
        answers: HashSet::new(),
        finished: false,
        msg,
    }));

    tokio::spawn(async move {
        let mut interactions = ComponentInteractionCollector::new(&serenity_ctx)
            .message_id(msg_id)
            .stream();
        let (fin_tx, mut fin_rx) = watch::channel(false);

        loop {
            let interaction = tokio::select! {
                changed = fin_rx.changed() => {
                    if changed.is_err() || *fin_rx.borrow() {
                        break;
                    }
                    continue;
                }
                item = interactions.next() => match item {
                    Some(interaction) => interaction,
                    None => break,
                }
            };

            match interaction.data.custom_id.as_str() {
                BTN_ANSWER => {
                    let serenity_ctx = serenity_ctx.clone();
                    let state = Arc::clone(&state);
                    let fields = Arc::clone(&fields);
                    let quiz_answer = Arc::clone(&quiz_answer);
                    let url = Arc::clone(&url);
                    let fin_tx = fin_tx.clone();

                    let mut rng = rng.clone();
                    let bot_state = bot_state.clone();
                    tokio::spawn(async move {
                        let Ok(Some(modal_r)) = interaction
                            .quick_modal(
                                &serenity_ctx,
                                CreateQuickModal::new("クイズ")
                                    .timeout(Duration::from_secs(60))
                                    .short_field("回答"),
                            )
                            .await
                        else {
                            return;
                        };

                        if !is_correct(modal_r.inputs.first(), &quiz_answer) {
                            let _ = modal_r
                                .interaction
                                .create_response(
                                    &serenity_ctx,
                                    make_msg(
                                        bot_state
                                            .assets
                                            .quiz
                                            .incorrect_message(&mut rng)
                                            .unwrap_or(""),
                                    ),
                                )
                                .await;
                            return;
                        }

                        let mut state = state.lock().await;
                        if state.finished {
                            let _ = modal_r
                                .interaction
                                .create_response(
                                    &serenity_ctx,
                                    make_msg("このクイズはすでに終了しています"),
                                )
                                .await;
                            return;
                        }

                        let _ = state.answers.insert(interaction.user.id);

                        let is_fin = state.answers.len() >= MAX_ANSWERS;
                        if is_fin {
                            state.finished = true;
                        }

                        let _ = modal_r
                            .interaction
                            .create_response(
                                &serenity_ctx,
                                make_msg(
                                    bot_state
                                        .assets
                                        .quiz
                                        .correct_message(&mut rng)
                                        .unwrap_or(""),
                                ),
                            )
                            .await;

                        let answers_s = make_answers_s(&state.answers);
                        let edit_colour = if is_fin { Colour::DARK_GREY } else { colour_e };
                        let edit = on_answered(
                            edit_colour,
                            Some(&answers_s),
                            &fields,
                            &url,
                            &quiz_answer,
                            is_fin,
                        );

                        let _ = state.msg.edit(&serenity_ctx, edit).await;

                        if is_fin {
                            let _ = fin_tx.send(true);
                        }
                    });
                }
                BTN_CLOSE => {
                    let _ = interaction
                        .create_response(&serenity_ctx, CreateInteractionResponse::Acknowledge)
                        .await;

                    let mut state = state.lock().await;
                    if state.finished {
                        break;
                    }
                    state.finished = true;

                    let answers_s = make_answers_s(&state.answers);
                    let edit = on_answered(
                        Colour::DARK_GREY,
                        Some(&answers_s),
                        &fields,
                        &url,
                        &quiz_answer,
                        true,
                    );
                    let _ = state.msg.edit(&serenity_ctx, edit).await;

                    let _ = fin_tx.send(true);
                    break;
                }
                _ => {}
            }
        }
    });

    Ok(())
}

struct QuizState {
    answers: HashSet<UserId>,
    finished: bool,
    msg: Message,
}

fn make_msg(label: impl Into<String>) -> CreateInteractionResponse {
    CreateInteractionResponse::Message(
        CreateInteractionResponseMessage::new()
            .content(label)
            .ephemeral(true),
    )
}

fn make_answers_s(answers: &HashSet<UserId>) -> String {
    if answers.is_empty() {
        return "-".to_owned();
    }
    let s: Vec<_> = answers
        .iter()
        .map(|id| format!("- {}", id.mention()))
        .collect();
    s.join("\n")
}

fn on_answered(
    colour_e: Colour,
    answers_s: Option<&str>,
    fields: &[EmbedField],
    url: &str,
    answer: &str,
    is_fin: bool,
) -> EditMessage {
    let theme = fields.get(FIELD_THEME).unwrap();
    let tags = fields.get(FIELD_TAG).unwrap();
    let diff = fields.get(FIELD_DIFFICULTY).unwrap();
    let answers = fields.get(FIELD_ANSWERS).unwrap();

    let embed = CreateEmbed::default()
        .colour(colour_e)
        .field(&theme.name, &theme.value, false)
        .field(&tags.name, &tags.value, false)
        .field(&diff.name, &diff.value, false)
        .field(&answers.name, answers_s.unwrap_or(&answers.value), false)
        .footer(CreateEmbedFooter::new(url));

    let embed = if is_fin {
        embed.field("答え", format!("||{answer}||"), false)
    } else {
        embed
    };

    EditMessage::new()
        .embed(embed)
        .components(vec![answer_buttons(is_fin)])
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
        CreateButton::new(BTN_CLOSE)
            .label("見る")
            .style(ButtonStyle::Danger)
            .disabled(disabled),
    ])
}
