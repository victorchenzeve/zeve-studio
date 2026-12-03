//! zeve studio 的生成层。
//!
//! 思路参考御（YU）的 `yu/providers/generation`：模型目录按“线路”分组，每条线路一种协议
//! （方舟、百炼），厂商返回的链接一到两天就过期，所以拿到结果立刻下载到本地。
//! 与御不同的是：视频任务的任务号在轮询前就写进 SQLite，应用中途关闭也能接着等，
//! 重试一个已有任务号的任务只会继续查询，不会重新提交、重复扣费。

pub mod catalog;
pub mod download;
pub mod error;
pub mod generation;
pub mod jobs;
pub mod params;
pub mod relay;
pub mod store;

pub use catalog::{Catalog, ModelEntry, ModelKind, Route};
pub use error::{GenError, Result};
pub use generation::{Endpoint, RemoteArtifact};
pub use jobs::{Endpoints, JobManager};
pub use params::GenParams;
pub use store::{Job, JobStatus, Store};

/// 本地时间（给界面层用，免得它再单独依赖 chrono）。
pub fn local_now() -> chrono::DateTime<chrono::Local> {
    chrono::Local::now()
}
