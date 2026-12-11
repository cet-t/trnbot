use moelle_a::{Sfc64, moelle::Rng};
use seren_ex::{Context, reply};

#[poise::command(
    slash_command,
    name_localized("ja", "ndm"),
    description_localized("ja", "m 面のサイコロを n 個振る")
)]
pub async fn ndm(
    ctx: Context<'_>,
    #[description_localized("ja", "サイコロの数")] n: u8,
    #[description_localized("ja", "面の数")] m: u16,
) -> anyhow::Result<()> {
    let user = ctx.author();

    let mut rng = {
        let id = user.id.get();
        let now = chrono::Utc::now().timestamp_millis() as u64;
        let seed = id.wrapping_mul(now);
        Sfc64::from(seed)
    };

    let out = {
        let values = Vec::from_fn(n as usize, |_| {
            let n = rng.randi(1, m as i64);
            format!("`{n}`")
        });

        values.join(" ")
    };
    ctx.send(reply!("{out}")).await?;

    Ok(())
}
