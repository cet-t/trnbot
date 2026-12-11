use std::{
    env,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use anyhow::Context;

use super::{LOG_DIR, crypto};

const DEFAULT_BIND_ADDR: &str = "127.0.0.1:8080";
const DEFAULT_BASE_URL: &str = "https://discord-archive-bot-contents.cet.run";
const DEFAULT_TTL_SECS: u64 = 60 * 60 * 24;

pub(super) struct ServerConfig {
    pub log_dir: PathBuf,
    pub bind_addr: SocketAddr,
    pub base_url: String,
    pub secret: Vec<u8>,
    pub ttl_secs: u64,
}

static CONFIG: OnceLock<Arc<ServerConfig>> = OnceLock::new();

pub(super) fn init() -> anyhow::Result<Arc<ServerConfig>> {
    let bind_addr_str =
        env::var("FILE_SERVER_BIND").unwrap_or_else(|_| DEFAULT_BIND_ADDR.to_string());
    let bind_addr: SocketAddr = bind_addr_str
        .parse()
        .with_context(|| format!("invalid FILE_SERVER_BIND address: {bind_addr_str}"))?;

    let base_url = match env::var("FILE_SERVER_BASE_URL") {
        Ok(url) if !url.trim().is_empty() => url,
        _ => DEFAULT_BASE_URL.to_string(),
    }
    .trim_end_matches('/')
    .to_string();

    let secret = match env::var("FILE_SERVER_SECRET") {
        Ok(s) if !s.is_empty() => s.into_bytes(),
        _ => crypto::random_bytes::<32>()?.to_vec(),
    };

    let ttl_secs = match env::var("FILE_SERVER_TTL_SECS") {
        Ok(v) if !v.is_empty() => v
            .parse::<u64>()
            .context("FILE_SERVER_TTL_SECS must be a positive integer")?,
        _ => DEFAULT_TTL_SECS,
    };

    let config = Arc::new(ServerConfig {
        log_dir: PathBuf::from(LOG_DIR),
        bind_addr,
        base_url,
        secret,
        ttl_secs,
    });

    CONFIG
        .set(Arc::clone(&config))
        .map_err(|_| anyhow::anyhow!("file_server::spawn() was already called"))?;

    Ok(config)
}

pub(super) fn get() -> anyhow::Result<&'static Arc<ServerConfig>> {
    CONFIG
        .get()
        .context("file server is not initialized; call file_server::spawn() first")
}
