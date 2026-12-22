use serenity::{model::channel::Message, prelude::Context};
use thousands::Separable;

use crate::{
    exchanger,
    string_calculator::{lexer::LexerToken, parser::TokenParser},
};

pub async fn calculate(ctx: &Context, msg: &Message, binding: &[LexerToken]) -> anyhow::Result<()> {
    let mut parser = TokenParser::new(binding);
    let res = parser.parse_expression()?;
    msg.reply(&ctx, format!("{res}")).await?;

    Ok(())
}

pub async fn exchange(ctx: &Context, msg: &Message, k: String, v: f64) -> anyhow::Result<()> {
    let rate = exchanger::get_current_rate(&k, "jpy").await?;
    msg.reply(ctx, format!("{}円", (rate * v).separate_with_commas()))
        .await?;

    Ok(())
}
