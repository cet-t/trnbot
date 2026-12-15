use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use hashbrown::HashMap;
use rusqlite::{Connection, OptionalExtension, params};
use serenity::model::id::{ChannelId, MessageId, UserId};
use tokio::sync::Mutex as AsyncMutex;

use crate::store::DATA_DIR;

const QUIZ_DB_FILE: &str = "trnbot_quiz.db";
const FINISHED_RETENTION_SECS: i64 = 60 * 60 * 24;

#[derive(Debug, Clone, PartialEq)]
pub struct NewQuizSession {
    pub message_id: MessageId,
    pub channel_id: ChannelId,
    pub quiz_id: i64,
    pub question: String,
    pub answer: String,
    pub tags_text: String,
    pub difficulty: Option<f32>,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuizSession {
    pub message_id: MessageId,
    pub channel_id: ChannelId,
    pub quiz_id: i64,
    pub question: String,
    pub answer: String,
    pub tags_text: String,
    pub difficulty: Option<f32>,
    pub url: String,
    pub finished: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuizSessionStatus {
    pub finished: bool,
    pub already_answered: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordAnswerOutcome {
    NotFound,
    Finished,
    AlreadyAnswered,
    Recorded { answers: Vec<UserId>, is_fin: bool },
}

#[derive(Debug, Clone)]
pub struct QuizStore {
    conn: Arc<Mutex<Connection>>,
    locks: Arc<Mutex<HashMap<MessageId, Arc<AsyncMutex<()>>>>>,
}

#[allow(unused)]
impl QuizStore {
    pub fn open(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }

        let conn = Connection::open(path)?;
        configure_connection(&conn)?;
        init_schema(&conn)?;
        cleanup_old_finished_sessions(&conn, FINISHED_RETENTION_SECS)?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            locks: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn load() -> anyhow::Result<Self> {
        let path = PathBuf::from(DATA_DIR).join(QUIZ_DB_FILE);
        Self::open(path)
    }

    pub fn open_in_memory() -> anyhow::Result<Self> {
        let conn = Connection::open_in_memory()?;
        configure_connection(&conn)?;
        init_schema(&conn)?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            locks: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn message_lock(&self, message_id: MessageId) -> Arc<AsyncMutex<()>> {
        let mut locks = self
            .locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Arc::clone(
            locks
                .entry(message_id)
                .or_insert_with(|| Arc::new(AsyncMutex::new(()))),
        )
    }

    pub fn cleanup_message_lock(&self, message_id: MessageId, lock: &Arc<AsyncMutex<()>>) {
        let mut locks = self
            .locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(existing) = locks.get(&message_id)
            && Arc::ptr_eq(existing, lock)
            && Arc::strong_count(existing) == 2
        {
            locks.remove(&message_id);
        }
    }

    pub async fn create_session(&self, session: NewQuizSession) -> anyhow::Result<()> {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let conn = conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            let now = Utc::now().timestamp();
            conn.execute(
                "INSERT INTO quiz_sessions (
                     message_id,
                     channel_id,
                     quiz_id,
                     question,
                     answer,
                     tags_text,
                     difficulty,
                     url,
                     finished,
                     created_at
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9)",
                params![
                    session.message_id.get() as i64,
                    session.channel_id.get() as i64,
                    session.quiz_id,
                    session.question,
                    session.answer,
                    session.tags_text,
                    session.difficulty.map(f64::from),
                    session.url,
                    now,
                ],
            )?;
            Ok(())
        })
        .await?
    }

    pub async fn load_session(&self, message_id: MessageId) -> anyhow::Result<Option<QuizSession>> {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let conn = conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            conn.query_row(
                "SELECT
                     message_id,
                     channel_id,
                     quiz_id,
                     question,
                     answer,
                     tags_text,
                     difficulty,
                     url,
                     finished,
                     created_at
                 FROM quiz_sessions
                 WHERE message_id = ?1",
                params![message_id.get() as i64],
                |row| {
                    let raw_mid: i64 = row.get(0)?;
                    let raw_cid: i64 = row.get(1)?;
                    let quiz_id: i64 = row.get(2)?;
                    let question: String = row.get(3)?;
                    let answer: String = row.get(4)?;
                    let tags_text: String = row.get(5)?;
                    let difficulty: Option<f64> = row.get(6)?;
                    let url: String = row.get(7)?;
                    let finished: i64 = row.get(8)?;
                    let created_at: i64 = row.get(9)?;
                    Ok((
                        raw_mid, raw_cid, quiz_id, question, answer, tags_text, difficulty, url,
                        finished, created_at,
                    ))
                },
            )
            .optional()?
            .map(
                |(
                    raw_mid,
                    raw_cid,
                    quiz_id,
                    question,
                    answer,
                    tags_text,
                    difficulty,
                    url,
                    finished,
                    created_at,
                )| {
                    Ok(QuizSession {
                        message_id: MessageId::new(raw_mid as u64),
                        channel_id: ChannelId::new(raw_cid as u64),
                        quiz_id,
                        question,
                        answer,
                        tags_text,
                        difficulty: difficulty.map(|d| d as f32),
                        url,
                        finished: finished != 0,
                        created_at,
                    })
                },
            )
            .transpose()
        })
        .await?
    }

    pub async fn load_status(
        &self,
        message_id: MessageId,
        user_id: UserId,
    ) -> anyhow::Result<Option<QuizSessionStatus>> {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let conn = conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            let mid = message_id.get() as i64;
            let finished: Option<i64> = conn
                .query_row(
                    "SELECT finished FROM quiz_sessions WHERE message_id = ?1",
                    params![mid],
                    |row| row.get(0),
                )
                .optional()?;

            let Some(finished) = finished else {
                return Ok(None);
            };

            let already_answered: bool = conn
                .query_row(
                    "SELECT 1 FROM quiz_session_answers
                     WHERE message_id = ?1 AND user_id = ?2",
                    params![mid, user_id.get() as i64],
                    |_| Ok(()),
                )
                .optional()?
                .is_some();

            Ok(Some(QuizSessionStatus {
                finished: finished != 0,
                already_answered,
            }))
        })
        .await?
    }

    pub async fn record_correct_answer(
        &self,
        message_id: MessageId,
        user_id: UserId,
        max_answers: usize,
    ) -> anyhow::Result<RecordAnswerOutcome> {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut conn = conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            let tx = conn.transaction()?;
            let mid = message_id.get() as i64;

            let finished: Option<i64> = tx
                .query_row(
                    "SELECT finished FROM quiz_sessions WHERE message_id = ?1",
                    params![mid],
                    |row| row.get(0),
                )
                .optional()?;

            let Some(finished) = finished else {
                return Ok(RecordAnswerOutcome::NotFound);
            };
            if finished != 0 {
                return Ok(RecordAnswerOutcome::Finished);
            }

            let now = Utc::now().timestamp();
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO quiz_session_answers (message_id, user_id, answered_at)
                 VALUES (?1, ?2, ?3)",
                params![mid, user_id.get() as i64, now],
            )?;
            if inserted == 0 {
                return Ok(RecordAnswerOutcome::AlreadyAnswered);
            }

            let answers = query_session_answers(&tx, mid)?;
            let is_fin = answers.len() >= max_answers;
            if is_fin {
                tx.execute(
                    "UPDATE quiz_sessions SET finished = 1, finished_at = ?2 WHERE message_id = ?1",
                    params![mid, now],
                )?;
            }

            tx.commit()?;
            Ok(RecordAnswerOutcome::Recorded { answers, is_fin })
        })
        .await?
    }

    pub async fn finish_session(
        &self,
        message_id: MessageId,
    ) -> anyhow::Result<Option<Vec<UserId>>> {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut conn = conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            let tx = conn.transaction()?;
            let mid = message_id.get() as i64;

            let finished: Option<i64> = tx
                .query_row(
                    "SELECT finished FROM quiz_sessions WHERE message_id = ?1",
                    params![mid],
                    |row| row.get(0),
                )
                .optional()?;

            let Some(0) = finished else {
                return Ok(None);
            };

            let now = Utc::now().timestamp();
            tx.execute(
                "UPDATE quiz_sessions SET finished = 1, finished_at = ?2 WHERE message_id = ?1",
                params![mid, now],
            )?;

            let answers = query_session_answers(&tx, mid)?;
            tx.commit()?;
            Ok(Some(answers))
        })
        .await?
    }

    pub async fn checkpoint(&self) -> anyhow::Result<()> {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let conn = conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            let (busy, _log, _checkpointed): (i64, i64, i64) =
                conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })?;

            if busy != 0 {
                anyhow::bail!("");
            }

            Ok(())
        })
        .await?
    }
}

fn configure_connection(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;
         PRAGMA foreign_keys = ON;",
    )?;

    Ok(())
}

fn init_schema(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS quiz_sessions (
             message_id  INTEGER PRIMARY KEY,
             channel_id  INTEGER NOT NULL,
             quiz_id     INTEGER NOT NULL,
             question    TEXT NOT NULL,
             answer      TEXT NOT NULL,
             tags_text   TEXT NOT NULL,
             difficulty  REAL,
             url         TEXT NOT NULL,
             finished    INTEGER NOT NULL DEFAULT 0,
             created_at  INTEGER NOT NULL,
             finished_at INTEGER
         );

         CREATE TABLE IF NOT EXISTS quiz_session_answers (
             message_id  INTEGER NOT NULL,
             user_id     INTEGER NOT NULL,
             answered_at INTEGER NOT NULL,
             PRIMARY KEY (message_id, user_id),
             FOREIGN KEY (message_id) REFERENCES quiz_sessions(message_id) ON DELETE CASCADE
         );

         CREATE INDEX IF NOT EXISTS idx_quiz_sessions_finished_at
             ON quiz_sessions (finished, finished_at);",
    )?;

    Ok(())
}

fn cleanup_old_finished_sessions(conn: &Connection, retention_secs: i64) -> anyhow::Result<()> {
    let cutoff = Utc::now().timestamp() - retention_secs;
    conn.execute(
        "DELETE FROM quiz_sessions
         WHERE finished = 1 AND finished_at IS NOT NULL AND finished_at < ?1",
        params![cutoff],
    )?;
    Ok(())
}

fn query_session_answers(conn: &Connection, message_id: i64) -> anyhow::Result<Vec<UserId>> {
    let mut stmt = conn.prepare(
        "SELECT user_id
         FROM quiz_session_answers
         WHERE message_id = ?1
         ORDER BY answered_at ASC, rowid ASC",
    )?;
    let mut rows = stmt.query(params![message_id])?;
    let mut answers = Vec::new();
    while let Some(row) = rows.next()? {
        let raw_uid: i64 = row.get(0)?;
        answers.push(UserId::new(raw_uid as u64));
    }
    Ok(answers)
}
