use serenity::{
    model::{channel::Message, id::UserId},
    prelude::Context,
};

use crate::string_calculator::lexer::{Lexer, LexerToken};

pub const BOT_ID_RAW: u64 = 923424919172313089;
const MENTION_STR: &str = "@とろんぼっと#7879";

#[inline(always)]
pub const fn is_me(id: UserId) -> bool {
    id.get() == BOT_ID_RAW
}

pub fn mentioned(msg: &Message, ctx: &Context) -> bool {
    msg.content_safe(ctx).trim().contains(MENTION_STR)
}

pub fn calcable(msg: &Message, ctx: &Context) -> Option<Vec<LexerToken>> {
    let content = msg.content_safe(ctx).trim().to_owned();

    content
        .is_ascii()
        .then(|| {
            let s = content.get(..content.len() - 1)?;
            let mut lexer = Lexer::new(s);
            lexer.get_tokens()
        })
        .flatten()
}
