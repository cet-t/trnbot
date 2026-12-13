use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::Context as _;
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serenity::model::id::UserId;

use crate::store::DATA_DIR;
use crate::store::quiz_data::QuizData;
use crate::store::quiz_record::QuizRecord;
use crate::store::user_data::UserData;
use crate::store::user_store::UserStore;

const DB_FILE: &str = "trnbot.db";

#[derive(Debug, Clone)]
pub struct Store {
    conn: Arc<Mutex<Connection>>,
}

#[allow(unused)]
impl Store {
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

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn load() -> anyhow::Result<Self> {
        let path = PathBuf::from(DATA_DIR).join(DB_FILE);
        Self::open(path)
    }

    pub fn open_in_memory() -> anyhow::Result<Self> {
        let conn = Connection::open_in_memory()?;
        configure_connection(&conn)?;
        init_schema(&conn)?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub async fn record_quiz_result(
        &self,
        user_id: UserId,
        quiz_id: i64,
        is_correct: bool,
        difficulty: Option<f32>,
    ) -> anyhow::Result<QuizData> {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut conn = conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            record_quiz_result_tx(&mut conn, user_id, quiz_id, is_correct, difficulty)
        })
        .await
        .context("")?
    }

    pub async fn load_quiz_data(&self, user_id: UserId) -> anyhow::Result<Option<QuizData>> {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let conn = conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            query_quiz_data(&conn, user_id)
        })
        .await?
    }

    pub async fn load_user_data(&self, user_id: UserId) -> anyhow::Result<Option<UserData>> {
        Ok(self
            .load_quiz_data(user_id)
            .await?
            .map(|quiz| UserData { quiz }))
    }

    pub async fn load_user_store(&self) -> anyhow::Result<UserStore> {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let conn = conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;

            let mut stmt = conn.prepare(
                "SELECT
                    user_id,
                    correct_count,
                    incorrect_count,
                    correct_difficulty_sum,
                    correct_difficulty_count,
                    last_answered_at
                 FROM quiz_stats",
            )?;

            let mut rows = stmt.query([])?;
            let mut store = UserStore::new();
            while let Some(row) = rows.next()? {
                let user_id = i64_to_user_id(row.get::<_, i64>(0)?)?;
                let quiz = quiz_data_from_row(row, 1)?;
                store.add(user_id, UserData { quiz });
            }

            Ok(store)
        })
        .await?
    }

    pub async fn load_recent_history(
        &self,
        user_id: UserId,
        limit: usize,
    ) -> anyhow::Result<Vec<QuizRecord>> {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let conn = conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;

            let mut stmt = conn.prepare(
                "SELECT user_id, quiz_id, is_correct, difficulty, answered_at
                 FROM quiz_history
                 WHERE user_id = ?1
                 ORDER BY answered_at DESC, id DESC
                 LIMIT ?2",
            )?;

            let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
            let mut rows = stmt.query(params![user_id_to_i64(user_id), limit_i64])?;
            let mut records = Vec::new();
            while let Some(row) = rows.next()? {
                let raw_uid: i64 = row.get(0)?;
                let quiz_id: i64 = row.get(1)?;
                let is_correct: i64 = row.get(2)?;
                let difficulty: Option<f64> = row.get(3)?;
                let answered_at: i64 = row.get(4)?;

                records.push(QuizRecord {
                    user_id: i64_to_user_id(raw_uid)?,
                    quiz_id,
                    is_correct: is_correct != 0,
                    difficulty: difficulty.map(|d| d as f32),
                    answered_at,
                });
            }

            Ok(records)
        })
        .await
        .context("")?
    }

    pub async fn reset_quiz_data(&self, user_id: UserId) -> anyhow::Result<()> {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut conn = conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            let tx = conn.transaction()?;
            let uid = user_id_to_i64(user_id);
            tx.execute("DELETE FROM quiz_stats WHERE user_id = ?1", params![uid])?;
            tx.execute("DELETE FROM quiz_history WHERE user_id = ?1", params![uid])?;
            tx.commit()?;
            Ok(())
        })
        .await
        .context("")?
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
        .await
        .context("")?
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
        "CREATE TABLE IF NOT EXISTS quiz_stats (
             user_id                  INTEGER PRIMARY KEY,
             correct_count            INTEGER NOT NULL DEFAULT 0,
             incorrect_count          INTEGER NOT NULL DEFAULT 0,
             correct_difficulty_sum   REAL NOT NULL DEFAULT 0.0,
             correct_difficulty_count INTEGER NOT NULL DEFAULT 0,
             last_answered_at         INTEGER
         );

         CREATE TABLE IF NOT EXISTS quiz_history (
             id          INTEGER PRIMARY KEY AUTOINCREMENT,
             user_id     INTEGER NOT NULL,
             quiz_id     INTEGER NOT NULL,
             is_correct  INTEGER NOT NULL,
             difficulty  REAL,
             answered_at INTEGER NOT NULL
         );

         CREATE INDEX IF NOT EXISTS idx_quiz_history_user_id
             ON quiz_history (user_id, answered_at DESC);",
    )?;

    Ok(())
}

fn record_quiz_result_tx(
    conn: &mut Connection,
    user_id: UserId,
    quiz_id: i64,
    is_correct: bool,
    difficulty: Option<f32>,
) -> anyhow::Result<QuizData> {
    let tx = conn.transaction()?;
    let uid = user_id_to_i64(user_id);
    let now = Utc::now().timestamp();
    let diff_f64 = difficulty.map(f64::from);

    tx.execute(
        "INSERT INTO quiz_history (user_id, quiz_id, is_correct, difficulty, answered_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![uid, quiz_id, i64::from(is_correct), diff_f64, now],
    )?;

    let correct_inc = i64::from(is_correct);
    let incorrect_inc = i64::from(!is_correct);
    let (diff_sum_inc, diff_cnt_inc) = match (is_correct, diff_f64) {
        (true, Some(d)) => (d, 1_i64),
        _ => (0.0, 0_i64),
    };

    tx.execute(
        "INSERT INTO quiz_stats (
             user_id,
             correct_count,
             incorrect_count,
             correct_difficulty_sum,
             correct_difficulty_count,
             last_answered_at
         )
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(user_id) DO UPDATE SET
             correct_count = correct_count + excluded.correct_count,
             incorrect_count = incorrect_count + excluded.incorrect_count,
             correct_difficulty_sum = correct_difficulty_sum + excluded.correct_difficulty_sum,
             correct_difficulty_count = correct_difficulty_count + excluded.correct_difficulty_count,
             last_answered_at = excluded.last_answered_at",
        params![uid, correct_inc, incorrect_inc, diff_sum_inc, diff_cnt_inc, now],
    )?;

    let data = query_quiz_data(&tx, user_id)?.context("")?;
    tx.commit()?;

    Ok(data)
}

fn query_quiz_data(conn: &Connection, user_id: UserId) -> anyhow::Result<Option<QuizData>> {
    conn.query_row(
        "SELECT
             correct_count,
             incorrect_count,
             correct_difficulty_sum,
             correct_difficulty_count,
             last_answered_at
         FROM quiz_stats
         WHERE user_id = ?1",
        params![user_id_to_i64(user_id)],
        |row| quiz_data_from_row(row, 0),
    )
    .optional()
    .map_err(Into::into)
}

fn quiz_data_from_row(row: &Row<'_>, offset: usize) -> rusqlite::Result<QuizData> {
    let correct_count: i64 = row.get(offset)?;
    let incorrect_count: i64 = row.get(offset + 1)?;
    let diff_sum: f64 = row.get(offset + 2)?;
    let diff_count: i64 = row.get(offset + 3)?;
    let last_answered_at: Option<i64> = row.get(offset + 4)?;

    let avg_correct_difficulty = if diff_count > 0 {
        Some(diff_sum / diff_count as f64)
    } else {
        None
    };

    Ok(QuizData {
        correct_count: u32::try_from(correct_count.max(0)).unwrap_or(u32::MAX),
        incorrect_count: u32::try_from(incorrect_count.max(0)).unwrap_or(u32::MAX),
        avg_correct_difficulty,
        last_answered_at,
    })
}

#[inline]
fn user_id_to_i64(id: UserId) -> i64 {
    id.get() as i64
}

#[inline]
fn i64_to_user_id(raw: i64) -> anyhow::Result<UserId> {
    let raw_u64 = raw as u64;
    if raw_u64 == 0 {
        anyhow::bail!("無効な user_id (0) がデータベースに含まれています");
    }
    Ok(UserId::new(raw_u64))
}
