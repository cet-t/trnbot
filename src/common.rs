use std::{env, num::NonZeroU8};

use serenity::{
    model::{channel::Message, id::UserId},
    prelude::Context,
};

use crate::string_calculator::{
    builtin::Constant,
    lexer::{Lexer, LexerToken},
};

pub const BOT_ID_RAW: u64 = 923424919172313089;

#[inline(always)]
pub const fn is_me(id: UserId) -> bool {
    id.get() == BOT_ID_RAW
}

pub async fn outsource_nazotoki(ctx: &Context, msg: &Message) -> anyhow::Result<UserId> {
    let content = msg.content_safe(ctx).trim().to_owned();

    if msg.mentions_me(ctx).await?
        && content.contains("謎解きをやりたい")
        && let Ok(Ok(skbot_id)) = env::var("SK_BOT_ID").map(|id| id.parse())
    {
        Ok(skbot_id)
    } else {
        anyhow::bail!("")
    }
}

pub fn calcable(msg: &Message, ctx: &Context) -> Option<Vec<LexerToken>> {
    let content = msg.content_safe(ctx).trim().to_owned();

    let s = content.strip_suffix('=')?;
    if s.chars()
        .all(|c| c.is_ascii() || Constant::from_name(c.encode_utf8(&mut [0u8; 4])).is_some())
    {
        Lexer::new(s).get_tokens()
    } else {
        None
    }
}

pub fn exchangable(msg: &Message, ctx: &Context) -> Option<(f64, String)> {
    let content = msg.content_safe(ctx).trim().to_owned();

    let s = content.strip_suffix('=')?;
    let tor = s.len() - 3;

    let k = s.get(tor..)?.to_ascii_lowercase();

    let n: f64 = {
        use lexical_core::{NumberFormatBuilder, ParseFloatOptions, parse_with_options};

        const COMMA_SEP: u128 = NumberFormatBuilder::new()
            .digit_separator(NonZeroU8::new(b','))
            .build_strict();
        const OPTIONS: ParseFloatOptions = ParseFloatOptions::new();

        parse_with_options::<f64, COMMA_SEP>(s.get(..tor)?.as_bytes(), &OPTIONS).ok()?
    };

    Some((n, k))
}
