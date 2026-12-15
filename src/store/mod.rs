pub mod db;
pub mod quiz_data;
pub mod quiz_db;
pub mod quiz_record;
pub mod user_data;
pub mod user_store;

pub use db::Store;
pub use quiz_db::QuizStore;

const DATA_DIR: &str = "data";
