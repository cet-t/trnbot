use std::sync::Arc;
use std::time::Duration;

use ::serenity::builder::{
    CreateActionRow, CreateButton, CreateInteractionResponse, CreateInteractionResponseMessage,
    EditInteractionResponse,
};
use ::serenity::collector::ComponentInteractionCollector;
use ::serenity::futures::StreamExt;
use ::serenity::model::Colour;
use ::serenity::model::application::ButtonStyle;
use ::serenity::model::channel::EmbedField;
use ::serenity::model::id::UserId;
use ::serenity::prelude::Mentionable;
use ::serenity::utils::CreateQuickModal;
use hashbrown::HashSet;
use poise::CreateReply;
use poise::serenity_prelude as serenity;
use rand::{RngExt, SeedableRng};
use rand_sfc::Sfc64;
use seren_ex::Context;
use serenity::builder::{CreateEmbed, CreateEmbedFooter, EditMessage};
use tokio::sync::{Mutex, watch};

use crate::quiz_works::common::{BASE_URL, INDEX_RANGE, QuizState, diff_to_colour};
use crate::quiz_works::matcher::is_correct;
use crate::quiz_works::types::Quiz;
use crate::state::BotState;

const BTN_ANSWER: &str = "btn_answer";
const BTN_CLOSE: &str = "btn_close";

const FIELD_THEME: usize = 0;
const FIELD_TAG: usize = 1;
const FIELD_DIFFICULTY: usize = 2;
const FIELD_ANSWERS: usize = 3;

const MAX_ANSWERS: usize = 3;

const CORRECT_FB: &str = "⭕️";
const INCORRECT_FB: &str = "❌️";

#[poise::command(
    slash_command,
    name_localized("ja", "クイズ成績"),
    description_localized("ja", "クイズの成績を確認")
)]
pub async fn quiz_stat(
    ctx: Context<'_>,
    #[name_localized("ja", "ユーザー")]
    #[description_localized("ja", "成績を確認するユーザー（既定値は自分）")]
    user_id: Option<UserId>,
) -> anyhow::Result<()> {
    let target_id = user_id.unwrap_or_else(|| ctx.author().id);
    let bot_state = BotState::from_ctx(ctx).await?;
    let stat = bot_state.store.load_quiz_data(target_id).await?;

    let embed = match stat {
        Some(stat) if stat.total_count() > 0 => {
            let total = stat.total_count();
            let accuracy_s = stat
                .accuracy()
                .map(|acc| format!("{acc:.1}% ({}/{total})", stat.correct_count))
                .unwrap_or("-".to_owned());
            let avg_diff_s = stat
                .avg_correct_difficulty
                .map(|d| format!("{d:.2} / 5.0"))
                .unwrap_or("-".to_owned());
            let colour = stat
                .avg_correct_difficulty
                .map(|d| diff_to_colour(Some(d as f32)))
                .unwrap_or(Colour::BLURPLE);

            let embed = CreateEmbed::default()
                .title("クイズ成績")
                .colour(colour)
                .field("ユーザー", target_id.mention().to_string(), false)
                .field("正解数", format!("{} 回", stat.correct_count), true)
                .field("不正解数", format!("{} 回", stat.incorrect_count), true)
                .field("正答率", accuracy_s, true)
                .field("正解平均難易度", avg_diff_s, true);

            // プライバシー保護でいったんなし
            // if let Some(ts) = stat.last_answered_at {
            //     embed.field("最終回答", format!("<t:{ts}:R>"), true)
            // } else {
            embed
            // }
        }
        _ => CreateEmbed::default()
            .title("クイズ成績")
            .colour(Colour::DARK_GREY)
            .field("ユーザー", target_id.mention().to_string(), false)
            .description("まだクイズの回答記録がありません。"),
    };

    ctx.send(CreateReply::default().embed(embed)).await?;

    Ok(())
}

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
        let s: Vec<_> = quiz.tags.iter().map(|tag| format!("||{tag}||")).collect();
        s.join("\n")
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
                .embed(make_nquiz_embed(
                    &quiz.question,
                    "",
                    "タグ",
                    &tags_s,
                    "難易度",
                    &diff_s,
                    "正解者",
                    "-",
                    &url,
                    colour_e,
                ))
                .components(vec![answer_buttons(false)]),
        )
        .await?;

    let msg = rep_h.into_message().await?;
    let msg_id = msg.id;

    let serenity_ctx = ctx.serenity_context().clone();
    let fields = Arc::new(msg.embeds.first().map(|e| e.fields.clone()).unwrap());
    let quiz = Arc::new(quiz);
    let url = Arc::new(url);
    let state = Arc::new(Mutex::new(QuizState::new(msg)));

    tokio::spawn(async move {
        let mut interactions = ComponentInteractionCollector::new(&serenity_ctx)
            .message_id(msg_id)
            .stream();
        let (fin_s, mut fin_r) = watch::channel(false);

        loop {
            let interaction = tokio::select! {
                changed = fin_r.changed() => {
                    if changed.is_err() || *fin_r.borrow() {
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
                    let quiz = Arc::clone(&quiz);
                    let url = Arc::clone(&url);
                    let fin_s = fin_s.clone();

                    let bot_state = bot_state.clone();
                    tokio::spawn(async move {
                        let modal_r = match interaction
                            .quick_modal(
                                &serenity_ctx,
                                CreateQuickModal::new("クイズ")
                                    .timeout(Duration::from_secs(60))
                                    .short_field("回答"),
                            )
                            .await
                        {
                            Ok(Some(r)) => r,
                            _ => return,
                        };

                        let user_answer = modal_r.inputs.first().map(String::as_str).unwrap_or("");
                        let mut correct = is_correct(user_answer, &quiz.answer);
                        let mut deferred = false;

                        if !correct {
                            let (finished, already_answered) = {
                                let state = state.lock().await;
                                (state.finished, state.answers.contains(&interaction.user.id))
                            };
                            if finished {
                                send_modal_reply(
                                    &serenity_ctx,
                                    &modal_r.interaction,
                                    deferred,
                                    "置いてかれてる",
                                )
                                .await;
                                return;
                            }

                            if already_answered {
                                send_modal_reply(
                                    &serenity_ctx,
                                    &modal_r.interaction,
                                    deferred,
                                    "あ、勘で当てたかwそかそかw",
                                )
                                .await;
                                return;
                            }

                            if let Some(judge) = &bot_state.llm_judge
                                && judge.should_evaluate(user_answer)
                            {
                                deferred = modal_r
                                    .interaction
                                    .defer_ephemeral(&serenity_ctx)
                                    .await
                                    .is_ok();

                                if let Ok(judged) =
                                    judge.judge(&quiz.question, &quiz.answer, user_answer).await
                                {
                                    correct = judged;
                                }
                            }
                        }

                        if !correct {
                            if deferred {
                                let (finished, already_answered) = {
                                    let state = state.lock().await;
                                    (state.finished, state.answers.contains(&interaction.user.id))
                                };
                                if finished {
                                    send_modal_reply(
                                        &serenity_ctx,
                                        &modal_r.interaction,
                                        deferred,
                                        "置いてかれてる",
                                    )
                                    .await;
                                    return;
                                }

                                if already_answered {
                                    send_modal_reply(
                                        &serenity_ctx,
                                        &modal_r.interaction,
                                        deferred,
                                        "あ、勘で当てたかwそかそかw",
                                    )
                                    .await;
                                    return;
                                }
                            }

                            if let Err(e) = bot_state
                                .store
                                .record_quiz_result(
                                    interaction.user.id,
                                    index,
                                    false,
                                    quiz.difficulty,
                                )
                                .await
                            {
                                eprintln!("{e:#}");
                            }

                            send_modal_reply(
                                &serenity_ctx,
                                &modal_r.interaction,
                                deferred,
                                bot_state
                                    .assets
                                    .quiz
                                    .incorrect_message()
                                    .unwrap_or(INCORRECT_FB),
                            )
                            .await;
                            return;
                        }

                        let mut state = state.lock().await;
                        if state.finished {
                            send_modal_reply(
                                &serenity_ctx,
                                &modal_r.interaction,
                                deferred,
                                "置いてかれてる",
                            )
                            .await;
                            return;
                        }

                        if !state.answers.insert(interaction.user.id) {
                            send_modal_reply(
                                &serenity_ctx,
                                &modal_r.interaction,
                                deferred,
                                "何回当てるんや",
                            )
                            .await;
                            return;
                        }

                        if let Err(e) = bot_state
                            .store
                            .record_quiz_result(interaction.user.id, index, true, quiz.difficulty)
                            .await
                        {
                            eprintln!("{e:#}");
                        }

                        let is_fin = state.answers.len() >= MAX_ANSWERS;
                        if is_fin {
                            state.finished = true;
                        }

                        send_modal_reply(
                            &serenity_ctx,
                            &modal_r.interaction,
                            deferred,
                            bot_state
                                .assets
                                .quiz
                                .correct_message()
                                .unwrap_or(CORRECT_FB),
                        )
                        .await;

                        let answers_s = make_answers_s(&state.answers);
                        let edit = on_answered(
                            colour_e,
                            Some(&answers_s),
                            &fields,
                            &url,
                            &quiz.answer,
                            is_fin,
                        );

                        let _ = state.msg.edit(&serenity_ctx, edit).await;

                        if is_fin {
                            let _ = fin_s.send(true);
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
                        colour_e,
                        Some(&answers_s),
                        &fields,
                        &url,
                        &quiz.answer,
                        true,
                    );
                    let _ = state.msg.edit(&serenity_ctx, edit).await;

                    let _ = fin_s.send(true);
                    break;
                }
                _ => {}
            }
        }
    });

    Ok(())
}

async fn send_modal_reply(
    ctx: &serenity::Context,
    interaction: &serenity::ModalInteraction,
    deferred: bool,
    label: impl Into<String>,
) {
    if deferred {
        let _ = interaction
            .edit_response(ctx, EditInteractionResponse::new().content(label))
            .await;
    } else {
        let _ = interaction.create_response(ctx, make_msg(label)).await;
    }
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

    let embed = make_nquiz_embed(
        &theme.name,
        &theme.value,
        &tags.name,
        &tags.value,
        &diff.name,
        &diff.value,
        &answers.name,
        answers_s.unwrap_or(&answers.value),
        url,
        colour_e,
    );

    let embed = if is_fin {
        embed.field("答え", format!("||{answer}||"), false)
    } else {
        embed
    };

    EditMessage::new()
        .embed(embed)
        .components(vec![answer_buttons(is_fin)])
}

#[allow(clippy::too_many_arguments)]
fn make_nquiz_embed(
    theme_n: &str,
    theme_v: &str,
    tags_n: &str,
    tags_v: &str,
    diff_n: &str,
    diff_v: &str,
    ans_n: &str,
    ans_v: &str,
    url: &str,
    colour: Colour,
) -> CreateEmbed {
    CreateEmbed::default()
        .colour(colour)
        .field(theme_n, theme_v, false)
        .field(tags_n, tags_v, true)
        .field(diff_n, diff_v, true)
        .field(ans_n, ans_v, false)
        .footer(CreateEmbedFooter::new(url))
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
