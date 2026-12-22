use std::ops::RangeInclusive;

use serenity::model::{
    Colour,
    colour::colours::{
        branding::{GREEN, RED, YELLOW},
        roles::{DARK_GREY, ORANGE, PURPLE},
    },
};

use crate::quiz_works::types::{Quiz, parse_quiz_ids};

const BASE_URL: &str = "https://quiz-works.com/detail";
pub const INDEX_RANGE: RangeInclusive<i64> = 1..=19344;

// 音楽/アニメ/ゲーム/芸能/映画/ドラマ
pub const BASE_URL_FILTERED: &str = "https://quiz-works.com/?p_d_question=&p_d_target=0&p_d_eval_1=1.0&p_d_eval_2=1.5&p_d_eval_0=on&p_d_andor=1&p_d=1&p_d_tags=%E9%9F%B3%E6%A5%BD%2C%E3%82%A2%E3%83%8B%E3%83%A1%E3%83%BB%E3%82%B2%E3%83%BC%E3%83%A0%2C%E8%8A%B8%E8%83%BD%2C%E6%98%A0%E7%94%BB%E3%83%BB%E3%83%89%E3%83%A9%E3%83%9E";

const DIFF_COLOURS: &[(f32, Colour)] = &[
    (1.5, GREEN),
    (2.0, YELLOW),
    (3.0, ORANGE),
    (4.0, RED),
    (4.5, PURPLE),
];
const DIFF_COLOUR_INSANE: Colour = PURPLE;
const DIFF_COLOUR_INVALID: Colour = DARK_GREY;

pub fn diff_to_colour(diff: Option<f32>) -> Colour {
    let Some(diff) = &diff else {
        return DIFF_COLOUR_INVALID;
    };

    for (t, c) in DIFF_COLOURS {
        if t > diff {
            return c.to_owned();
        }
    }

    DIFF_COLOUR_INSANE
}

pub fn format_tags(tags: &[String]) -> String {
    let s: Vec<_> = tags.iter().map(|tag| format!("||{tag}||")).collect();
    s.join("\n")
}

pub fn format_difficulty(difficulty: Option<f32>) -> String {
    let v = difficulty
        .map(|d| format!("{d:.1}"))
        .unwrap_or_else(|| "-".to_owned());
    format!("{v} / 5.0")
}

pub async fn parse_quiz(idx: i64) -> anyhow::Result<(String, Quiz)> {
    let url = format!("{BASE_URL}/{idx}");
    let response = reqwest::get(&url).await?;
    let text = response.text().await?;
    Quiz::parse(&text).map(|quiz| (url, quiz))
}

pub async fn fetch_filtered_quiz_ids() -> anyhow::Result<Vec<i64>> {
    let response = reqwest::get(BASE_URL_FILTERED).await?.error_for_status()?;
    let text = response.text().await?;
    parse_quiz_ids(&text)
}
