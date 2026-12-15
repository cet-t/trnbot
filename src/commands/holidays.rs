use std::str::FromStr;

use chrono::{Datelike, Local};
use poise::CreateReply;
use seren_ex::Context;
use serenity::builder::CreateEmbed;

const URL: &str = "https://holidays-jp.github.io/api/v1/date.csv";

#[poise::command(
    slash_command,
    name_localized("ja", "残りの祝日"),
    description_localized("ja", "現実を見よう")
)]
pub async fn remain_holidays(ctx: Context<'_>) -> anyhow::Result<()> {
    let response = reqwest::get(URL).await?;
    let csv = response.text().await?;

    let now = Local::now().date_naive();
    let holidays = csv
        .split('\n')
        .map(|line| {
            let values: Vec<_> = line.split(',').collect();
            let date = values
                .first()
                .and_then(|s| chrono::NaiveDate::from_str(s).ok());
            let name = values.last().cloned();
            (date, name)
        })
        .filter_map(|(dt, n)| Some((dt?, n?)))
        .filter(|(dt, _)| (now.year() == dt.year()) && (&now <= dt));

    let s: Vec<_> = holidays
        .map(|(date, name)| format!("{}: {name}", date.format("%Y/%m/%d")))
        .collect();

    let reply = if s.is_empty() {
        CreateReply::default().embed(
            CreateEmbed::default()
                .title(format!("{}年", now.year()))
                .description(s.join("\n")),
        )
    } else {
        CreateReply::default().content("祝日なし、地獄確定".to_owned())
    };

    ctx.send(reply).await?;

    Ok(())
}
