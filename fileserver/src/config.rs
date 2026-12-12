use std::env;
#[cfg(feature = "server")]
use std::{net::SocketAddr, path::PathBuf};

use anyhow::{Context, bail};

#[cfg(feature = "server")]
use super::LOG_DIR;

#[cfg(feature = "server")]
const DEFAULT_BIND_ADDR: &str = "127.0.0.1:8080";
const DEFAULT_BASE_URL: &str = "https://discord-archive-bot-contents.cet.run";
const DEFAULT_TTL_SECS: u64 = 60 * 60 * 24;

pub(crate) struct LinkConfig {
    pub base_url: String,
    pub secret: Vec<u8>,
    pub ttl_secs: u64,
}

#[cfg(feature = "server")]
pub(crate) struct ServerConfig {
    pub log_dir: PathBuf,
    pub bind_addr: SocketAddr,
    pub secret: Vec<u8>,
}

pub fn validate_link_config() -> anyhow::Result<()> {
    let _ = load_link_config()?;
    Ok(())
}

pub(crate) fn load_link_config() -> anyhow::Result<LinkConfig> {
    let base_url = match env::var("FILE_SERVER_BASE_URL") {
        Ok(url) if !url.trim().is_empty() => url,
        _ => DEFAULT_BASE_URL.to_string(),
    }
    .trim_end_matches('/')
    .to_string();

    let secret = load_secret()?;

    let ttl_secs = match env::var("FILE_SERVER_TTL_SECS") {
        Ok(v) if !v.is_empty() => v
            .parse::<u64>()
            .context("FILE_SERVER_TTL_SECS must be a positive integer")?,
        _ => DEFAULT_TTL_SECS,
    };

    Ok(LinkConfig {
        base_url,
        secret,
        ttl_secs,
    })
}

#[cfg(feature = "server")]
pub(crate) fn load_server_config() -> anyhow::Result<ServerConfig> {
    let bind_addr_str = match env::var("FILE_SERVER_BIND") {
        Ok(v) if !v.trim().is_empty() => v,
        _ => DEFAULT_BIND_ADDR.to_string(),
    };
    let bind_addr: SocketAddr = bind_addr_str
        .parse()
        .with_context(|| format!("invalid FILE_SERVER_BIND address: {bind_addr_str}"))?;

    let log_dir = match env::var("FILE_SERVER_LOG_DIR") {
        Ok(v) if !v.trim().is_empty() => PathBuf::from(v),
        _ => PathBuf::from(LOG_DIR),
    };

    let secret = load_secret()?;

    Ok(ServerConfig {
        log_dir,
        bind_addr,
        secret,
    })
}

fn load_secret() -> anyhow::Result<Vec<u8>> {
    match env::var("FILE_SERVER_SECRET") {
        Ok(s) if !s.trim().is_empty() => Ok(s.into_bytes()),
        _ => bail!("FILE_SERVER_SECRET must be set in .env (shared between trnbot and fileserver)"),
    }
}
