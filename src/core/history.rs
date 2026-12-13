// language: Rust, file: src/core/history.rs, target: Windows, Cargo
use rusqlite::{Connection, params};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tracing::{debug, error};

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct SessionRecord {
    pub id: i64,
    pub started_at: f64,
    pub ended_at: f64,
    pub duration_sec: f64,
    pub source_folder: String,
    pub output_folder: String,
    pub total_pages: i64,
    pub successful_pages: i64,
    pub failed_pages: i64,
    pub total_chapters: i64,
    pub credits_spent: f64,
    pub translator: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct HistoryTotals {
    pub session_count: i64,
    pub total_pages: i64,
    pub successful_pages: i64,
    pub failed_pages: i64,
    pub credits_spent: f64,
    pub total_duration_sec: f64,
}

#[derive(Clone)]
pub struct HistoryManager {
    conn: Option<Arc<Mutex<Connection>>>,
}

impl HistoryManager {
    pub fn open_default() -> Self {
        let path = default_db_path();
        Self::open_at(path)
    }

    pub fn open_at(db_path: PathBuf) -> Self {
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match Connection::open(&db_path) {
            Ok(conn) => {
                let migrate_sql = "
                    CREATE TABLE IF NOT EXISTS sessions (
                        id               INTEGER PRIMARY KEY AUTOINCREMENT,
                        started_at       REAL    NOT NULL,
                        ended_at         REAL    NOT NULL,
                        duration_sec     REAL    NOT NULL,
                        source_folder    TEXT    NOT NULL DEFAULT '',
                        output_folder    TEXT    NOT NULL DEFAULT '',
                        total_pages      INTEGER NOT NULL DEFAULT 0,
                        successful_pages INTEGER NOT NULL DEFAULT 0,
                        failed_pages     INTEGER NOT NULL DEFAULT 0,
                        total_chapters   INTEGER NOT NULL DEFAULT 0,
                        credits_spent    REAL    NOT NULL DEFAULT 0.0,
                        translator       TEXT    NOT NULL DEFAULT ''
                    );
                ";
                if let Err(e) = conn.execute_batch(migrate_sql) {
                    error!("HistoryManager: tablo olusturulamadi: {}", e);
                    return Self { conn: None };
                }
                debug!("HistoryManager: DB acildi: {}", db_path.display());
                Self {
                    conn: Some(Arc::new(Mutex::new(conn))),
                }
            }
            Err(e) => {
                error!("HistoryManager: DB acilamadi: {}", e);
                Self { conn: None }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_session(
        &self,
        started_at: f64,
        ended_at: f64,
        source_folder: &str,
        output_folder: &str,
        total_pages: i64,
        successful_pages: i64,
        failed_pages: i64,
        total_chapters: i64,
        credits_spent: f64,
        translator: &str,
    ) {
        let Some(conn) = &self.conn else { return };
        let duration = (ended_at - started_at).max(0.0);
        if let Ok(guard) = conn.lock()
            && let Err(e) = guard.execute(
                "INSERT INTO sessions
                    (started_at, ended_at, duration_sec, source_folder, output_folder,
                     total_pages, successful_pages, failed_pages, total_chapters,
                     credits_spent, translator)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    started_at,
                    ended_at,
                    duration,
                    source_folder,
                    output_folder,
                    total_pages,
                    successful_pages,
                    failed_pages,
                    total_chapters,
                    credits_spent,
                    translator,
                ],
            )
        {
            error!("HistoryManager: kayit hatasi: {}", e);
        }
    }

    pub fn get_sessions(&self, limit: i64) -> Vec<SessionRecord> {
        let Some(conn) = &self.conn else {
            return Vec::new();
        };
        let Ok(guard) = conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) =
            guard.prepare("SELECT * FROM sessions ORDER BY started_at DESC LIMIT ?1")
        else {
            return Vec::new();
        };

        let rows = stmt.query_map(params![limit], |row| {
            Ok(SessionRecord {
                id: row.get("id")?,
                started_at: row.get("started_at")?,
                ended_at: row.get("ended_at")?,
                duration_sec: row.get("duration_sec")?,
                source_folder: row.get("source_folder")?,
                output_folder: row.get("output_folder")?,
                total_pages: row.get("total_pages")?,
                successful_pages: row.get("successful_pages")?,
                failed_pages: row.get("failed_pages")?,
                total_chapters: row.get("total_chapters")?,
                credits_spent: row.get("credits_spent")?,
                translator: row.get("translator")?,
            })
        });

        match rows {
            Ok(iter) => iter.filter_map(|r| r.ok()).collect(),
            Err(e) => {
                error!("HistoryManager: okuma hatasi: {}", e);
                Vec::new()
            }
        }
    }

    pub fn get_totals(&self) -> HistoryTotals {
        let Some(conn) = &self.conn else {
            return HistoryTotals::default();
        };
        let Ok(guard) = conn.lock() else {
            return HistoryTotals::default();
        };
        let sql = "
            SELECT
                COUNT(*),
                COALESCE(SUM(total_pages), 0),
                COALESCE(SUM(successful_pages), 0),
                COALESCE(SUM(failed_pages), 0),
                COALESCE(SUM(credits_spent), 0.0),
                COALESCE(SUM(duration_sec), 0.0)
            FROM sessions
        ";
        guard
            .query_row(sql, [], |row| {
                Ok(HistoryTotals {
                    session_count: row.get(0)?,
                    total_pages: row.get(1)?,
                    successful_pages: row.get(2)?,
                    failed_pages: row.get(3)?,
                    credits_spent: row.get(4)?,
                    total_duration_sec: row.get(5)?,
                })
            })
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        let Some(conn) = &self.conn else { return };
        if let Ok(guard) = conn.lock()
            && let Err(e) = guard.execute("DELETE FROM sessions", [])
        {
            error!("HistoryManager: temizleme hatasi: {}", e);
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    if let Some(proj) = directories::BaseDirs::new() {
        proj.config_dir().join("ToriiBatch")
    } else {
        PathBuf::from("ToriiBatch")
    }
}

fn default_db_path() -> PathBuf {
    app_data_dir().join("history.db")
}
