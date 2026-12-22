use serenity::{
    model::channel::Message,
    prelude::{Context, Mentionable},
};

pub async fn nazotoki(ctx: &Context, msg: &Message, m: impl Mentionable) -> anyhow::Result<()> {
    const NAZOTOKI_SIGN: &str = "謎解きをやりたい";

    let sk_m = m.mention().to_string();
    msg.reply(ctx, NAZOTOKI_SIGN.replace("%Id%", &sk_m)).await?;

    Ok(())
}
