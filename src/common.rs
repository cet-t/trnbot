use serenity::{
    model::{channel::Message, id::UserId},
    prelude::Context,
};

use crate::string_calculator::lexer::{Lexer, LexerToken};

pub const BOT_ID_RAW: u64 = 923424919172313089;

#[inline(always)]
pub const fn is_me(id: UserId) -> bool {
    id.get() == BOT_ID_RAW
}

pub fn mentioned(msg: &Message, ctx: &Context) -> bool {
    let m = "@とろんぼっと#7879";
    msg.content_safe(ctx).trim().contains(m)
}

pub fn calcable(msg: &Message, ctx: &Context) -> Option<Vec<LexerToken>> {
    let content = msg.content_safe(ctx).trim().to_owned();

    let mut lexer = Lexer::new(&content[..content.len() - 1]);
    lexer.get_tokens()
}
