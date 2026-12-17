use rand::{RngExt, SeedableRng};
use rand_sfc::Sfc64;
use seren_ex::{Context, reply};

#[poise::command(
    slash_command,
    name_localized("ja", "ndm"),
    description_localized("ja", "m 面のサイコロを n 個振る")
)]
pub async fn ndm(
    ctx: Context<'_>,
    #[description_localized("ja", "サイコロの数(1 ~ 2^8-1)")] n: u8,
    #[description_localized("ja", "面の数(1 ~ 2^6-1)")] m: u16,
) -> anyhow::Result<()> {
    let n = n.max(1);
    let m = m.max(1);

    let user = ctx.author();

    let mut rng = {
        let id = user.id.get();
        let now = chrono::Utc::now().timestamp_millis() as u64;
        let seed = id.wrapping_mul(now);
        Sfc64::seed_from_u64(seed)
    };

    let out = {
        let values = Vec::from_fn(n as usize, |_| {
            let n = rng.random_range(1..=(m as i64));
            format!("`{n}`")
        });

        values.join(" ")
    };
    ctx.send(reply!("{out}")).await?;

    Ok(())
}
