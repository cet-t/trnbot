use std::{env, process::Stdio};

use anyhow::{Context, bail};
use tokio::{process::Command, sync::oneshot, task::JoinHandle};

pub struct TunnelHandle {
    stop_tx: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
}

impl TunnelHandle {
    pub async fn shutdown(mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        let _ = self.task.await;
    }
}

pub fn spawn_tunnel() -> anyhow::Result<TunnelHandle> {
    let token = match env::var("CF_TOKEN") {
        Ok(t) if !t.trim().is_empty() => t,
        _ => bail!("CF_TOKEN must be set in .env"),
    };

    let mut child = Command::new("cloudflared")
        .args(["tunnel", "--no-autoupdate", "run"])
        .env("TUNNEL_TOKEN", token)
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .context("failed to spawn cloudflared (is `cloudflared` installed and in PATH?)")?;

    println!("[fileserver] cloudflared tunnel started");

    let (stop_s, stop_r) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        tokio::select! {
            res = child.wait() => {
                match res {
                    Ok(status) => eprintln!("[fileserver] cloudflared exited: {status}"),
                    Err(err) => eprintln!("[fileserver] failed to wait on cloudflared: {err}"),
                }
            }
            _ = stop_r => {
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
        }
    });

    Ok(TunnelHandle {
        stop_tx: Some(stop_s),
        task,
    })
}
