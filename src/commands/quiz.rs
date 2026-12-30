use std::time::Duration;

use ::serenity::builder::{
    CreateActionRow, CreateButton, CreateInteractionResponse, CreateInteractionResponseMessage,
    EditInteractionResponse,
};
use ::serenity::model::Colour;
use ::serenity::model::application::{ButtonStyle, ComponentInteraction};
use ::serenity::model::id::UserId;
use ::serenity::prelude::Mentionable;
use ::serenity::utils::CreateQuickModal;
use poise::CreateReply;
use poise::serenity_prelude as serenity;
use rand::seq::IndexedRandom;
use rand::{RngExt, SeedableRng};
use rand_sfc::Sfc64;
use seren::Context;
use seren::toolkit::Bool;
use serenity::builder::{CreateEmbed, CreateEmbedFooter, EditMessage};
use thousands::Separable;

use crate::quiz_works::common::{
    INDEX_RANGE, diff_to_colour, fetch_filtered_quiz_ids, format_difficulty, format_tags,
    parse_quiz,
};
use crate::quiz_works::matcher::is_correct;
use crate::state::BotState;
use crate::store::quiz_db::{NewQuizSession, QuizSession, RecordAnswerOutcome};

const BTN_ANSWER: &str = "btn_answer";
const BTN_CLOSE: &str = "btn_close";

const MAX_ANSWERS: usize = 5;

const CORRECT_FB: &str = "⭕️";
const INCORRECT_FB: &str = "❌️";

pub fn is_quiz_button(custom_id: &str) -> bool {
    matches!(custom_id, BTN_ANSWER | BTN_CLOSE)
}

pub async fn handle_component_interaction(
    serenity_ctx: serenity::Context,
    interaction: ComponentInteraction,
) -> anyhow::Result<()> {
    match interaction.data.custom_id.as_str() {
        BTN_ANSWER => handle_answer_button(&serenity_ctx, &interaction).await,
        BTN_CLOSE => handle_close_button(&serenity_ctx, &interaction).await,
        _ => Ok(()),
    }
}

#[poise::command(
    slash_command,
    prefix_command,
    aliases("クイズ成績"),
    name_localized("ja", "クイズ成績"),
    description_localized("ja", "クイズの成績を確認")
)]
pub async fn quiz_stat(
    ctx: Context<'_>,
    #[name_localized("ja", "ユーザー")]
    #[description_localized("ja", "成績を確認するユーザー(既定値は自分)")]
    user_id: Option<UserId>,
    #[name_localized("ja", "自分だけ見る")]
    #[description_localized("ja", "一時メッセージとして送信(既定値は\"はい\")")]
    hidden: Option<Bool>,
) -> anyhow::Result<()> {
    let target_id = user_id.unwrap_or_else(|| ctx.author().id);
    let hidden = hidden.unwrap_or(Bool::True).get();

    let bot_state = BotState::from_ctx(ctx).await?;
    let stat = bot_state.store.load_quiz_data(target_id).await?;

    let embed = match stat {
        Some(stat) if stat.total_count() > 0 => {
            let total = stat.total_count();
            let accuracy_s = stat
                .accuracy()
                .map(|acc| format!("{acc:.1}% ({}/{total})", stat.correct_count))
                .unwrap_or_else(|| "-".to_owned());
            let avg_diff_s = stat
                .avg_correct_difficulty
                .map(|d| format!("{d:.2} / 5.0"))
                .unwrap_or_else(|| "-".to_owned());
            let colour = stat
                .avg_correct_difficulty
                .map(|d| diff_to_colour(Some(d as f32)))
                .unwrap_or_else(|| Colour::BLURPLE);

            CreateEmbed::default()
                .colour(colour)
                .field("ユーザー", target_id.mention().to_string(), false)
                .field("正解数", format!("{} 回", stat.correct_count), true)
                .field("不正解数", format!("{} 回", stat.incorrect_count), true)
                .field("正答率", accuracy_s, true)
                .field("正解平均難易度", avg_diff_s, true)
        }
        _ => CreateEmbed::default()
            .colour(Colour::DARK_GREY)
            .field("ユーザー", target_id.mention().to_string(), false)
            .description("まだクイズの回答記録がありません。"),
    };

    ctx.send(
        CreateReply::default()
            .embed(embed.title("クイズ戦績"))
            .ephemeral(hidden),
    )
    .await?;

    Ok(())
}

#[poise::command(
    slash_command,
    prefix_command,
    aliases("クイズランキング"),
    // owners_only,
    name_localized("ja", "クイズランキング"),
    description_localized("ja", "クイズのランキングを確認")
)]
pub async fn quiz_leaderboard(
    ctx: Context<'_>,
    #[name_localized("ja", "自分だけ見る")]
    #[description_localized("ja", "一時メッセージとして送信(既定値は\"はい\")")]
    hidden: Option<Bool>,
) -> anyhow::Result<()> {
    let hidden = hidden.unwrap_or(Bool::True).get();
    if hidden {
        ctx.defer_ephemeral().await?;
    } else {
        ctx.defer().await?;
    }

    let state = BotState::from_serenity(ctx.serenity_context()).await?;
    let store = state.store.load_user_store().await?;

    let guild_id = ctx.guild_id();

    let users: Vec<_> = {
        let mut users = Vec::new();
        for (id, user) in store.users() {
            users.push((id.to_owned(), user.quiz));
        }

        users.sort_by_key(|(_, data)| data.score());
        users.reverse();

        let mut out = Vec::with_capacity(users.len());

        for (i, (id, data)) in users.into_iter().enumerate() {
            let is_member = match guild_id {
                Some(guild_id) => ctx.http().get_member(guild_id, id).await.is_ok(),
                None => false,
            };

            let name = if is_member {
                id.to_user(ctx).await.map(|u| u.name)
            } else {
                id.to_user(ctx).await.map(|u| {
                    let name: Vec<_> = u.name.chars().collect();
                    format!(
                        "{}..{}",
                        name.first().unwrap_or(&'*'),
                        name.last().unwrap_or(&'*')
                    )
                })
            };

            let s = format!(
                "{:>2}. {}: {}",
                i + 1,
                name.unwrap_or_else(|_| "*..*".to_owned()),
                data.score().separate_with_commas()
            );
            out.push(s);
        }
        out
    };

    ctx.send(
        CreateReply::default()
            .content(format!("クイズランキング\n```\n{}\n```", users.join("\n")))
            .ephemeral(hidden),
    )
    .await?;

    Ok(())
}

#[poise::command(
    slash_command,
    prefix_command,
    aliases("まともクイズ"),
    name_localized("ja", "まともクイズ"),
    description_localized("ja", "少しは楽しめるかもしれないクイズ")
)]
pub async fn quiz_easy(ctx: Context<'_>) -> anyhow::Result<()> {
    let _typing = ctx.defer_or_broadcast().await?;

    let bot_state = BotState::from_ctx(ctx).await?;
    let qids = fetch_filtered_quiz_ids().await?;
    let mut rng = make_rng(ctx.author().id);
    if let Some(index) = qids.choose(&mut rng).copied() {
        send_quiz(ctx, &bot_state, index).await
    } else {
        anyhow::bail!("")
    }
}

#[poise::command(
    slash_command,
    prefix_command,
    aliases("クイズ"),
    name_localized("ja", "クイズ"),
    description_localized("ja", "ふつうのクイズ")
)]
pub async fn quiz_normal(
    ctx: Context<'_>,
    #[name_localized("ja", "番号")]
    #[description_localized("ja", "1 ~ 19344")]
    index: Option<u16>,
) -> anyhow::Result<()> {
    let _typing = ctx.defer_or_broadcast().await?;

    let bot_state = BotState::from_ctx(ctx).await?;

    let index = index.map(|i| i as i64).unwrap_or_else(|| {
        let mut rng = make_rng(ctx.author().id);
        rng.random_range(INDEX_RANGE)
    });

    send_quiz(ctx, &bot_state, index).await
}

fn make_rng(user_id: UserId) -> Sfc64 {
    let id = user_id.get();
    let now = chrono::Utc::now().timestamp_millis() as u64;
    Sfc64::seed_from_u64(id.wrapping_mul(now))
}

async fn send_quiz(ctx: Context<'_>, bot_state: &BotState, index: i64) -> anyhow::Result<()> {
    let (url, quiz) = parse_quiz(index).await?;
    let tags_s = format_tags(&quiz.tags);
    let diff_s = format_difficulty(quiz.difficulty);
    let colour_e = diff_to_colour(quiz.difficulty);

    let rep_h = ctx
        .send(
            CreateReply::default()
                .embed(make_nquiz_embed(
                    [&quiz.question, ""],
                    ["タグ", &tags_s],
                    ["難易度", &diff_s],
                    ["正解者", "-"],
                    &url,
                    colour_e,
                ))
                .components(vec![answer_buttons(false)]),
        )
        .await?;

    let msg = rep_h.into_message().await?;

    bot_state
        .quiz_store
        .create_session(NewQuizSession {
            message_id: msg.id,
            channel_id: msg.channel_id,
            quiz_id: index,
            question: quiz.question,
            answer: quiz.answer,
            tags_text: tags_s,
            difficulty: quiz.difficulty,
            url,
        })
        .await?;

    Ok(())
}

async fn handle_answer_button(
    serenity_ctx: &serenity::Context,
    interaction: &ComponentInteraction,
) -> anyhow::Result<()> {
    let bot_state = BotState::from_serenity(serenity_ctx).await?;
    let msg_id = interaction.message.id;

    let Some(session) = bot_state.quiz_store.load_session(msg_id).await? else {
        let _ = interaction
            .create_response(
                serenity_ctx,
                make_msg("このクイズは終了したか、再起動前のため回答できません。"),
            )
            .await;
        return Ok(());
    };

    if session.finished {
        let _ = interaction
            .create_response(serenity_ctx, make_msg("置いてかれてる"))
            .await;
        return Ok(());
    }

    let modal_r = match interaction
        .quick_modal(
            serenity_ctx,
            CreateQuickModal::new("クイズ")
                .timeout(Duration::from_secs(60))
                .short_field("回答"),
        )
        .await
    {
        Ok(Some(r)) => r,
        _ => return Ok(()),
    };

    let user_answer = modal_r
        .inputs
        .first()
        .map(String::as_str)
        .unwrap_or_default();
    let mut correct = is_correct(user_answer, &session.answer);
    let mut deferred = false;

    if !correct {
        if check_early_stop(
            serenity_ctx,
            &bot_state,
            msg_id,
            interaction.user.id,
            &modal_r.interaction,
            deferred,
        )
        .await?
        {
            return Ok(());
        }

        if let Some(judge) = bot_state.llm_judge.as_ref()
            && judge.should_evaluate(user_answer)
        {
            deferred = modal_r
                .interaction
                .defer_ephemeral(serenity_ctx)
                .await
                .is_ok();

            if let Ok(judged) = judge
                .judge(&session.question, &session.answer, user_answer)
                .await
            {
                correct = judged;
            }
        }
    }

    if !correct {
        if deferred
            && check_early_stop(
                serenity_ctx,
                &bot_state,
                msg_id,
                interaction.user.id,
                &modal_r.interaction,
                deferred,
            )
            .await?
        {
            return Ok(());
        }

        let _ = bot_state
            .store
            .record_quiz_result(
                interaction.user.id,
                session.quiz_id,
                false,
                session.difficulty,
            )
            .await;

        send_modal_reply(
            serenity_ctx,
            &modal_r.interaction,
            deferred,
            bot_state
                .assets
                .quiz
                .incorrect_message()
                .unwrap_or(INCORRECT_FB),
        )
        .await;

        return Ok(());
    }

    let msg_lock = bot_state.quiz_store.message_lock(msg_id);
    let result = async {
        let _guard = msg_lock.lock().await;
        let outcome = bot_state
            .quiz_store
            .record_correct_answer(msg_id, interaction.user.id, MAX_ANSWERS)
            .await?;

        match outcome {
            RecordAnswerOutcome::NotFound | RecordAnswerOutcome::Finished => {
                send_modal_reply(
                    serenity_ctx,
                    &modal_r.interaction,
                    deferred,
                    "置いてかれてる",
                )
                .await;
            }
            RecordAnswerOutcome::AlreadyAnswered => {
                send_modal_reply(
                    serenity_ctx,
                    &modal_r.interaction,
                    deferred,
                    "何回当てるんや",
                )
                .await;
            }
            RecordAnswerOutcome::Recorded { answers, is_fin } => {
                let _ = bot_state
                    .store
                    .record_quiz_result(
                        interaction.user.id,
                        session.quiz_id,
                        true,
                        session.difficulty,
                    )
                    .await;

                send_modal_reply(
                    serenity_ctx,
                    &modal_r.interaction,
                    deferred,
                    bot_state
                        .assets
                        .quiz
                        .correct_message()
                        .unwrap_or(CORRECT_FB),
                )
                .await;

                let edit = build_quiz_edit(&session, &answers, is_fin);
                let _ = interaction
                    .channel_id
                    .edit_message(serenity_ctx, msg_id, edit)
                    .await;
            }
        }

        Ok(())
    }
    .await;

    bot_state.quiz_store.cleanup_message_lock(msg_id, &msg_lock);
    result
}

async fn handle_close_button(
    serenity_ctx: &serenity::Context,
    interaction: &ComponentInteraction,
) -> anyhow::Result<()> {
    let bot_state = BotState::from_serenity(serenity_ctx).await?;
    let msg_id = interaction.message.id;

    let Some(session) = bot_state.quiz_store.load_session(msg_id).await? else {
        let _ = interaction
            .create_response(serenity_ctx, make_msg("終わったか動いてないかの2択"))
            .await;
        return Ok(());
    };

    let _ = interaction
        .create_response(serenity_ctx, CreateInteractionResponse::Acknowledge)
        .await;

    let msg_lock = bot_state.quiz_store.message_lock(msg_id);
    let result = async {
        let _guard = msg_lock.lock().await;
        if let Some(answers) = bot_state.quiz_store.finish_session(msg_id).await? {
            let edit = build_quiz_edit(&session, &answers, true);
            let _ = interaction
                .channel_id
                .edit_message(serenity_ctx, msg_id, edit)
                .await;
        }
        Ok(())
    }
    .await;

    bot_state.quiz_store.cleanup_message_lock(msg_id, &msg_lock);
    result
}

async fn check_early_stop(
    serenity_ctx: &serenity::Context,
    bot_state: &BotState,
    msg_id: serenity::MessageId,
    user_id: UserId,
    modal_interaction: &serenity::ModalInteraction,
    deferred: bool,
) -> anyhow::Result<bool> {
    match bot_state.quiz_store.load_status(msg_id, user_id).await? {
        None => {
            send_modal_reply(serenity_ctx, modal_interaction, deferred, "置いてかれてる").await;
            Ok(true)
        }
        Some(status) if status.finished => {
            send_modal_reply(serenity_ctx, modal_interaction, deferred, "置いてかれてる").await;
            Ok(true)
        }
        Some(status) if status.already_answered => {
            send_modal_reply(
                serenity_ctx,
                modal_interaction,
                deferred,
                "あ、勘で当てたかwそかそかw",
            )
            .await;
            Ok(true)
        }
        Some(_) => Ok(false),
    }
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

fn make_answers_s(answers: &[UserId]) -> String {
    if answers.is_empty() {
        return "-".to_owned();
    }
    let s: Vec<_> = answers
        .iter()
        .map(|id| format!("- {}", id.mention()))
        .collect();
    s.join("\n")
}

fn build_quiz_edit(session: &QuizSession, answers: &[UserId], is_fin: bool) -> EditMessage {
    let colour_e = diff_to_colour(session.difficulty);
    let diff_s = format_difficulty(session.difficulty);
    let answers_s = make_answers_s(answers);

    let embed = make_nquiz_embed(
        [&session.question, ""],
        ["タグ", &session.tags_text],
        ["難易度", &diff_s],
        ["正解者", &answers_s],
        &session.url,
        colour_e,
    );

    let embed = if is_fin {
        embed.field("答え", format!("||{}||", session.answer), false)
    } else {
        embed
    };

    EditMessage::new()
        .embed(embed)
        .components(vec![answer_buttons(is_fin)])
}

#[allow(clippy::too_many_arguments)]
fn make_nquiz_embed(
    theme: [&str; 2],
    tags: [&str; 2],
    diff: [&str; 2],
    ans: [&str; 2],
    url: &str,
    colour: Colour,
) -> CreateEmbed {
    CreateEmbed::default()
        .colour(colour)
        .field(theme[0], theme[1], false)
        .field(tags[0], tags[1], true)
        .field(diff[0], diff[1], true)
        .field(ans[0], ans[1], false)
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
