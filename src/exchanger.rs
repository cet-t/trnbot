const BASE_URL: &str = "https://api.frankfurter.dev/v2/rate";

#[derive(Clone, Copy, serde::Deserialize)]
struct Response {
    rate: f64,
}

pub async fn get_current_rate(f: &str, t: &str) -> anyhow::Result<f64> {
    if f.len() != 3 || t.len() != 3 {
        anyhow::bail!("");
    }

    let r = reqwest::get(format!("{BASE_URL}/{f}/{t}")).await?;
    let a: Response = serde_json::from_str(&r.text().await?)?;

    Ok(a.rate)
}
