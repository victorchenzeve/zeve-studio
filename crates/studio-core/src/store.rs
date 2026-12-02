//! 任务与作品索引，存 SQLite。作品本体是普通文件，这里只记路径。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::catalog::ModelKind;
use crate::error::Result;
use crate::params::GenParams;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    /// 已创建，还没发出请求。
    Queued,
    /// 请求已发出，等上游返回（图片通常几秒到几十秒）。
    Submitting,
    /// 已拿到任务号，正在轮询（视频）。
    Polling,
    /// 正在下载到本地。
    Downloading,
    Succeeded,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::Submitting => "submitting",
            JobStatus::Polling => "polling",
            JobStatus::Downloading => "downloading",
            JobStatus::Succeeded => "succeeded",
            JobStatus::Failed => "failed",
            JobStatus::Cancelled => "cancelled",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "queued" => JobStatus::Queued,
            "submitting" => JobStatus::Submitting,
            "polling" => JobStatus::Polling,
            "downloading" => JobStatus::Downloading,
            "succeeded" => JobStatus::Succeeded,
            "cancelled" => JobStatus::Cancelled,
            _ => JobStatus::Failed,
        }
    }

    pub fn is_finished(self) -> bool {
        matches!(self, JobStatus::Succeeded | JobStatus::Failed | JobStatus::Cancelled)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub created_at: String,
    pub updated_at: String,
    pub model: String,
    pub kind: ModelKind,
    /// 线路名（catalog 里 generators 的键）。
    pub route: String,
    pub params: GenParams,
    pub status: JobStatus,
    /// 上游任务号。有了它，重试只会继续查询，不会重复提交、重复扣费。
    pub task_id: Option<String>,
    pub progress: Option<String>,
    pub error: Option<String>,
    pub files: Vec<PathBuf>,
}

pub struct Store {
    conn: Mutex<Connection>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS jobs (
    id TEXT PRIMARY KEY,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    model TEXT NOT NULL,
    kind TEXT NOT NULL,
    route TEXT NOT NULL,
    params TEXT NOT NULL,
    status TEXT NOT NULL,
    task_id TEXT,
    progress TEXT,
    error TEXT,
    files TEXT NOT NULL DEFAULT '[]'
);
CREATE INDEX IF NOT EXISTS jobs_created ON jobs(created_at DESC);
";

fn now() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

fn row_to_job(r: &Row) -> rusqlite::Result<Job> {
    let kind: String = r.get("kind")?;
    let params: String = r.get("params")?;
    let files: String = r.get("files")?;
    let status: String = r.get("status")?;
    Ok(Job {
        id: r.get("id")?,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        model: r.get("model")?,
        kind: if kind == "video" { ModelKind::Video } else { ModelKind::Image },
        route: r.get("route")?,
        params: serde_json::from_str(&params).unwrap_or_default(),
        status: JobStatus::parse(&status),
        task_id: r.get("task_id")?,
        progress: r.get("progress")?,
        error: r.get("error")?,
        files: serde_json::from_str(&files).unwrap_or_default(),
    })
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn create(&self, model: &str, kind: ModelKind, route: &str, params: &GenParams) -> Result<Job> {
        let t = now();
        let job = Job {
            id: uuid::Uuid::new_v4().to_string(),
            created_at: t.clone(),
            updated_at: t,
            model: model.into(),
            kind,
            route: route.into(),
            params: params.clone(),
            status: JobStatus::Queued,
            task_id: None,
            progress: None,
            error: None,
            files: vec![],
        };
        self.conn.lock().unwrap().execute(
            "INSERT INTO jobs (id, created_at, updated_at, model, kind, route, params, status, files)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, '[]')",
            params![
                job.id,
                job.created_at,
                job.updated_at,
                job.model,
                if kind == ModelKind::Video { "video" } else { "image" },
                job.route,
                serde_json::to_string(&job.params)?,
                job.status.as_str()
            ],
        )?;
        Ok(job)
    }

    pub fn get(&self, id: &str) -> Result<Option<Job>> {
        Ok(self
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT * FROM jobs WHERE id = ?1", [id], row_to_job)
            .optional()?)
    }

    /// 写回任务的可变字段，返回最新状态。
    pub fn save(&self, job: &mut Job) -> Result<()> {
        job.updated_at = now();
        self.conn.lock().unwrap().execute(
            "UPDATE jobs SET updated_at=?2, status=?3, task_id=?4, progress=?5, error=?6, files=?7 WHERE id=?1",
            params![
                job.id,
                job.updated_at,
                job.status.as_str(),
                job.task_id,
                job.progress,
                job.error,
                serde_json::to_string(&job.files)?
            ],
        )?;
        Ok(())
    }

    pub fn list(&self, limit: u32, offset: u32, only_succeeded: bool) -> Result<Vec<Job>> {
        let sql = if only_succeeded {
            "SELECT * FROM jobs WHERE status='succeeded' ORDER BY created_at DESC, rowid DESC LIMIT ?1 OFFSET ?2"
        } else {
            "SELECT * FROM jobs ORDER BY created_at DESC, rowid DESC LIMIT ?1 OFFSET ?2"
        };
        let conn = self.conn.lock().unwrap();
        let mut st = conn.prepare(sql)?;
        let rows = st.query_map(params![limit, offset], row_to_job)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 应用启动时还没结束的任务。
    pub fn unfinished(&self) -> Result<Vec<Job>> {
        let conn = self.conn.lock().unwrap();
        let mut st = conn.prepare(
            "SELECT * FROM jobs WHERE status IN ('queued','submitting','polling','downloading') ORDER BY created_at",
        )?;
        let rows = st.query_map([], row_to_job)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        self.conn.lock().unwrap().execute("DELETE FROM jobs WHERE id = ?1", [id])?;
        Ok(())
    }
}
