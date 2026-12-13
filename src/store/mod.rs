pub mod db;
pub mod quiz_data;
pub mod quiz_record;
pub mod user_data;
pub mod user_store;

pub use db::Store;

const DATA_DIR: &str = "data";
