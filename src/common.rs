use serenity::{
    model::{channel::Message, id::UserId},
    prelude::Context,
};

pub const BOT_ID_RAW: u64 = 923424919172313089;

#[inline(always)]
pub const fn is_me(id: UserId) -> bool {
    id.get() == BOT_ID_RAW
}

pub fn mentioned(msg: &Message, ctx: &Context) -> bool {
    let m = "@とろんぼっと#7879";
    msg.content_safe(ctx).trim().contains(m)
}
