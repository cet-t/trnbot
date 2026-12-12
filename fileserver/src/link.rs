use std::{
    ffi::OsStr,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::bail;

use super::{config, crypto};

const RANDOM_TOKEN_BYTES: usize = 16;

pub struct DownloadLink {
    pub url: String,
    pub expires_at: u64,
}

pub fn make_zip_filename(prefix: &str) -> anyhow::Result<String> {
    let sanitized: String = prefix
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if sanitized.is_empty() {
        bail!("zip filename prefix must contain valid characters");
    }

    let rand_bytes = crypto::random_bytes::<RANDOM_TOKEN_BYTES>()?;
    Ok(format!(
        "{sanitized}_{}.zip",
        crypto::hex_encode(&rand_bytes)
    ))
}

pub fn create_download_link(filename: &str) -> anyhow::Result<DownloadLink> {
    let config = config::load_link_config()?;

    if !is_valid_zip_filename(filename) {
        bail!("invalid zip filename: {filename}");
    }

    let expires_at = current_unix_secs().saturating_add(config.ttl_secs);
    let sig = crypto::sign(&config.secret, filename, expires_at);
    let url = format!(
        "{}/downloads/{filename}?exp={expires_at}&sig={sig}",
        config.base_url
    );

    Ok(DownloadLink { url, expires_at })
}

pub(crate) fn is_valid_zip_filename(name: &str) -> bool {
    if name.len() <= 4 || !name.ends_with(".zip") {
        return false;
    }
    if name.contains("..") {
        return false;
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return false;
    }
    Path::new(name).file_name() == Some(OsStr::new(name))
}

pub(crate) fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
