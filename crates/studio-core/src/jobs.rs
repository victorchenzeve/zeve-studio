//! 任务队列：提交 → （视频）轮询 → 下载落盘。每一步的状态都先写进 SQLite 再往下走。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use reqwest::Client;
use tokio::sync::Semaphore;
use tokio::task::AbortHandle;

use crate::catalog::Catalog;
use crate::download;
use crate::error::{GenError, Result};
use crate::generation::{self, Endpoint, PollState, Submitted};
use crate::params::GenParams;
use crate::store::{Job, JobStatus, Store};

/// 线路名 → 地址和密钥。
pub type Endpoints = HashMap<String, Endpoint>;
pub type Notify = Arc<dyn Fn(&Job) + Send + Sync>;

/// 同时向上游发起的请求数上限。
const MAX_CONCURRENT_SUBMITS: usize = 4;
/// 轮询时允许连续出错的次数（网络抖动、上游 5xx）。
const MAX_POLL_ERRORS: u32 = 10;
const DOWNLOAD_ATTEMPTS: u32 = 3;

#[derive(Clone)]
pub struct JobManager {
    inner: Arc<Inner>,
}

struct Inner {
    store: Arc<Store>,
    http: Client,
    catalog: RwLock<Catalog>,
    endpoints: RwLock<Endpoints>,
    save_root: RwLock<PathBuf>,
    notify: Notify,
    running: Mutex<HashMap<String, AbortHandle>>,
    submits: Semaphore,
    /// 单次等待视频的最长时间。到点后任务标为失败但保留任务号，重试会接着等。
    max_wait: RwLock<Duration>,
    /// 测试用：覆盖轮询间隔。
    poll_override: RwLock<Option<Duration>>,
}

pub fn http_client() -> Client {
    Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(300))
        .user_agent(concat!("zeve-studio/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("无法创建 HTTP 客户端")
}

impl JobManager {
    pub fn new(store: Arc<Store>, catalog: Catalog, save_root: PathBuf, notify: Notify) -> Self {
        Self {
            inner: Arc::new(Inner {
                store,
                http: http_client(),
                catalog: RwLock::new(catalog),
                endpoints: RwLock::new(HashMap::new()),
                save_root: RwLock::new(save_root),
                notify,
                running: Mutex::new(HashMap::new()),
                submits: Semaphore::new(MAX_CONCURRENT_SUBMITS),
                max_wait: RwLock::new(Duration::from_secs(2 * 60 * 60)),
                poll_override: RwLock::new(None),
            }),
        }
    }

    pub fn store(&self) -> &Store {
        &self.inner.store
    }
    pub fn http(&self) -> &Client {
        &self.inner.http
    }
    pub fn catalog(&self) -> Catalog {
        self.inner.catalog.read().unwrap().clone()
    }
    pub fn set_catalog(&self, c: Catalog) {
        *self.inner.catalog.write().unwrap() = c;
    }
    pub fn set_endpoints(&self, e: Endpoints) {
        *self.inner.endpoints.write().unwrap() = e;
    }
    pub fn endpoints(&self) -> Endpoints {
        self.inner.endpoints.read().unwrap().clone()
    }
    pub fn set_save_root(&self, p: PathBuf) {
        *self.inner.save_root.write().unwrap() = p;
    }
    pub fn save_root(&self) -> PathBuf {
        self.inner.save_root.read().unwrap().clone()
    }
    pub fn set_max_wait(&self, d: Duration) {
        *self.inner.max_wait.write().unwrap() = d;
    }
    pub fn set_poll_interval(&self, d: Option<Duration>) {
        *self.inner.poll_override.write().unwrap() = d;
    }

    /// 新建任务并在后台开始执行。
    pub fn submit(&self, model: &str, params: GenParams) -> Result<Job> {
        if params.prompt.trim().is_empty() {
            return Err(GenError::Config("请填写提示词".into()));
        }
        for p in &params.reference_images {
            if !p.is_file() {
                return Err(GenError::Config(format!("找不到参考图：{}", p.display())));
            }
        }
        let resolved = self.catalog().resolve(model)?;
        if !self.inner.endpoints.read().unwrap().contains_key(&resolved.route_name) {
            return Err(GenError::Config(format!(
                "{} 线路还没有配置密钥，请先到设置里填写",
                resolved.route.label.as_deref().unwrap_or(&resolved.route_name)
            )));
        }
        let job = self.inner.store.create(model, resolved.model.kind, &resolved.route_name, &params)?;
        (self.inner.notify)(&job);
        self.spawn(job.id.clone());
        Ok(job)
    }

    /// 重试失败或已取消的任务。已有任务号的只继续查询，不重新提交。
    pub fn retry(&self, id: &str) -> Result<Job> {
        let mut job = self.inner.store.get(id)?.ok_or_else(|| GenError::Other("任务不存在".into()))?;
        if !job.status.is_finished() || job.status == JobStatus::Succeeded {
            return Ok(job);
        }
        job.status = if job.task_id.is_some() { JobStatus::Polling } else { JobStatus::Queued };
        job.error = None;
        job.progress = None;
        self.inner.store.save(&mut job)?;
        (self.inner.notify)(&job);
        self.spawn(job.id.clone());
        Ok(job)
    }

    pub async fn cancel(&self, id: &str) -> Result<()> {
        if let Some(h) = self.inner.running.lock().unwrap().remove(id) {
            h.abort();
        }
        let Some(mut job) = self.inner.store.get(id)? else { return Ok(()) };
        if job.status.is_finished() {
            return Ok(());
        }
        if let (Some(tid), Some(ep)) = (&job.task_id, self.endpoint_for(&job)) {
            if let Ok(r) = self.catalog().resolve(&job.model) {
                generation::cancel(&self.inner.http, &r.route.route_type, &ep, tid).await;
            }
        }
        job.status = JobStatus::Cancelled;
        job.progress = None;
        self.inner.store.save(&mut job)?;
        (self.inner.notify)(&job);
        Ok(())
    }

    /// 应用启动时调用：接着等上次没等完的任务。
    pub fn resume_unfinished(&self) -> Result<usize> {
        let mut n = 0;
        for mut job in self.inner.store.unfinished()? {
            if job.task_id.is_none() && job.status == JobStatus::Submitting {
                // 请求已经发出但没收到回复，无法确认上游是否已经生成。自动重发可能重复扣费，所以交给用户决定。
                job.status = JobStatus::Failed;
                job.error = Some("上次关闭应用时请求还没返回，无法确认是否已生成。需要的话请点重试。".into());
                self.inner.store.save(&mut job)?;
                (self.inner.notify)(&job);
                continue;
            }
            self.spawn(job.id.clone());
            n += 1;
        }
        Ok(n)
    }

    /// 退出应用时调用：停掉后台任务，但不改数据库里的状态，下次启动由 `resume_unfinished` 接着做。
    pub fn shutdown(&self) {
        for (_, h) in self.inner.running.lock().unwrap().drain() {
            h.abort();
        }
    }

    pub fn is_running(&self, id: &str) -> bool {
        self.inner.running.lock().unwrap().contains_key(id)
    }

    fn endpoint_for(&self, job: &Job) -> Option<Endpoint> {
        self.inner.endpoints.read().unwrap().get(&job.route).cloned()
    }

    fn spawn(&self, id: String) {
        let me = self.clone();
        let key = id.clone();
        let mut running = self.inner.running.lock().unwrap();
        if running.contains_key(&id) {
            return;
        }
        let handle = tokio::spawn(async move {
            me.run(&id).await;
            me.inner.running.lock().unwrap().remove(&id);
        });
        running.insert(key, handle.abort_handle());
    }

    fn update(&self, job: &mut Job) {
        if let Err(e) = self.inner.store.save(job) {
            eprintln!("保存任务状态失败：{e}");
        }
        (self.inner.notify)(job);
    }

    async fn run(&self, id: &str) {
        let Ok(Some(mut job)) = self.inner.store.get(id) else { return };
        if let Err(e) = self.drive(&mut job).await {
            job.status = JobStatus::Failed;
            job.progress = None;
            job.error = Some(match (&e, &job.task_id) {
                (GenError::Network(_), Some(t)) => format!("{e}。上游任务号 {t} 已保留，点重试会继续查询，不会重复扣费。"),
                _ => e.to_string(),
            });
            self.update(&mut job);
        }
    }

    async fn drive(&self, job: &mut Job) -> Result<()> {
        let ep = self.endpoint_for(job).ok_or_else(|| GenError::Config("这条线路还没有配置密钥".into()))?;
        let resolved = self.catalog().resolve(&job.model)?;
        let route_type = resolved.route.route_type.clone();
        let http = self.inner.http.clone();

        let artifacts = match job.task_id.clone() {
            Some(tid) => self.wait(job, &route_type, &ep, &tid).await?,
            None => {
                let permit = self.inner.submits.acquire().await.map_err(|e| GenError::Other(e.to_string()))?;
                job.status = JobStatus::Submitting;
                job.progress = Some("已提交，等待上游返回".into());
                self.update(job);
                let submitted =
                    generation::submit(&http, &route_type, &ep, &job.model, resolved.model.kind, &job.params).await;
                drop(permit);
                match submitted? {
                    Submitted::Done(a) => a,
                    Submitted::Task(tid) => {
                        // 先存任务号，再开始等。
                        job.task_id = Some(tid.clone());
                        job.status = JobStatus::Polling;
                        job.progress = Some("排队中".into());
                        self.update(job);
                        self.wait(job, &route_type, &ep, &tid).await?
                    }
                }
            }
        };

        job.status = JobStatus::Downloading;
        job.progress = Some(format!("正在保存 {} 个文件", artifacts.len()));
        self.update(job);
        let root = self.save_root();
        let mut last_err = None;
        for attempt in 0..DOWNLOAD_ATTEMPTS {
            match download::save_all(&http, &root, job, &artifacts).await {
                Ok(files) => {
                    job.files = files;
                    job.status = JobStatus::Succeeded;
                    job.progress = None;
                    job.error = None;
                    self.update(job);
                    return Ok(());
                }
                Err(e) => {
                    last_err = Some(e);
                    tokio::time::sleep(Duration::from_secs(2u64 << attempt)).await;
                }
            }
        }
        Err(last_err.unwrap())
    }

    async fn wait(
        &self,
        job: &mut Job,
        route_type: &str,
        ep: &Endpoint,
        tid: &str,
    ) -> Result<Vec<generation::RemoteArtifact>> {
        let interval = self
            .inner
            .poll_override
            .read()
            .unwrap()
            .unwrap_or(Duration::from_secs(generation::poll_interval_secs(route_type)));
        let max_wait = *self.inner.max_wait.read().unwrap();
        let started = tokio::time::Instant::now();
        let mut errors = 0;
        if job.status != JobStatus::Polling {
            job.status = JobStatus::Polling;
            self.update(job);
        }
        loop {
            match generation::poll(&self.inner.http, route_type, ep, tid).await {
                Ok(PollState::Done(a)) => return Ok(a),
                Ok(PollState::Failed(msg)) => return Err(GenError::Failed(msg)),
                Ok(PollState::Running(state)) => {
                    errors = 0;
                    let secs = started.elapsed().as_secs();
                    let label = match state.as_deref() {
                        Some("queued") | Some("pending") => "排队中",
                        _ => "生成中",
                    };
                    let text = format!("{label}，已等待 {secs} 秒");
                    if job.progress.as_deref() != Some(&text) {
                        job.progress = Some(text);
                        (self.inner.notify)(job);
                    }
                }
                Err(e @ GenError::Upstream { status, .. }) if status < 500 && status != 429 => return Err(e),
                Err(e) => {
                    errors += 1;
                    if errors >= MAX_POLL_ERRORS {
                        return Err(e);
                    }
                }
            }
            if started.elapsed() >= max_wait {
                return Err(GenError::Network(format!("等待超过 {} 分钟仍未完成", max_wait.as_secs() / 60)));
            }
            tokio::time::sleep(interval).await;
        }
    }
}
