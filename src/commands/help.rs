use seren_ex::{Context, reply};

#[poise::command(
    slash_command,
    name_localized("ja", "ndm"),
    description_localized("ja", "m 面のサイコロを n 個振る")
)]
pub async fn help(ctx: Context<'_>) -> anyhow::Result<()> {
    let cmds = [(stringify!(random::ndm), "1d100 みたいなやつ")];
    let out = cmds
        .map(|(name, desc)| format!("{name}: {desc}"))
        .join("\n");

    ctx.send(reply!("{out}")).await?;

    Ok(())
}
