mod config;
mod crypto;
mod link;
mod server;
mod tunnel;

pub const LOG_DIR: &str = "logs";

pub use link::{DownloadLink, create_download_link, make_zip_filename};
pub use server::spawn;
pub use tunnel::spawn_tunnel;
