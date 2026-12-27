mod config;
mod crypto;
mod link;
#[cfg(feature = "server")]
mod server;
#[cfg(feature = "server")]
mod tunnel;

pub const LOG_DIR: &str = "logs/archive";

pub use config::validate_link_config;
pub use link::{DownloadLink, create_download_link, make_zip_filename};
#[cfg(feature = "server")]
pub use server::{BoundServer, bind};
#[cfg(feature = "server")]
pub use tunnel::{TunnelHandle, spawn_tunnel};
