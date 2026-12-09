use serenity::{
    model::{channel::Message, id::UserId},
    prelude::{Context, Mentionable},
};

pub const BOT_ID: UserId = UserId::new(923424919172313089);

#[inline(always)]
pub const fn is_me(id: UserId) -> bool {
    id.get() == BOT_ID.get()
}

pub fn mentioned(msg: &Message, ctx: &Context) -> bool {
    let m = "@神地#7879";
    msg.content_safe(ctx).trim().contains(m)
}
