use std::{
    fmt::Display,
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use chrono::Local;
use serenity::all::ChannelId;

pub const TRANSCRIBE_LOG_DIR: &str = "logs/transcribe";

struct FileSink {
    path: PathBuf,
    file: Option<File>,
}

pub struct SessionLogger {
    sink: Option<Mutex<FileSink>>,
}

impl SessionLogger {
    pub fn for_channel(channel_id: ChannelId) -> Arc<Self> {
        let timestamp = Local::now().format("%Y%m%d%H%M%S");
        let path = Path::new(TRANSCRIBE_LOG_DIR).join(format!("{timestamp}_{channel_id}.log"));
        Self::with_path(path)
    }

    pub fn with_path(path: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            sink: Some(Mutex::new(FileSink { path, file: None })),
        })
    }

    #[allow(dead_code)]
    pub fn noop() -> Arc<Self> {
        Arc::new(Self { sink: None })
    }

    pub fn error(&self, component: &str, message: impl Display) {
        let Some(sink_lock) = &self.sink else {
            return;
        };
        let Ok(mut sink) = sink_lock.lock() else {
            return;
        };
        if sink.file.is_none() {
            if let Some(parent) = sink.path.parent()
                && fs::create_dir_all(parent).is_err()
            {
                return;
            }
            let Ok(file) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&sink.path)
            else {
                return;
            };
            sink.file = Some(file);
        }

        if let Some(file) = sink.file.as_mut() {
            let now = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
            let _ = writeln!(file, "[{now}] [ERROR] [{component}] {message}");
            let _ = file.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_error_lines_lazily_to_log_file() {
        let dir =
            std::env::temp_dir().join(format!("trnbot_stt_logger_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("20261227162500_12345.log");

        let logger = SessionLogger::with_path(path.clone());
        assert!(
            !path.exists(),
            "log file should not be created before errors"
        );

        logger.error("gemini", "websocket handshake failed");
        assert!(path.exists(), "log file should be created on first error");

        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("[ERROR] [gemini] websocket handshake failed"));

        let _ = fs::remove_dir_all(&dir);
    }
}
