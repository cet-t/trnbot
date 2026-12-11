use std::process::Stdio;

use anyhow::Context;
use seren_ex::token;
use tokio::process::Command;

pub async fn spawn_tunnel() -> anyhow::Result<()> {
    let token = token!("CF_TOKEN")?;

    let mut child = Command::new("cloudflared")
        .args(["tunnel", "--no-autoupdate", "run"])
        .env("TUNNEL_TOKEN", token)
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .context("failed to spawn cloudflared (is `cloudflared` installed and in PATH?)")?;

    println!("[file_server] cloudflared tunnel started");
    tokio::spawn(async move {
        match child.wait().await {
            Ok(status) => eprintln!("[file_server] cloudflared exited: {status}"),
            Err(err) => eprintln!("[file_server] failed to wait on cloudflared: {err}"),
        }
    });

    Ok(())
}
