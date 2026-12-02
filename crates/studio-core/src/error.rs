use thiserror::Error;

#[derive(Debug, Error)]
pub enum GenError {
    /// 上游明确拒绝（余额不足、参数错误、内容被拒）。原样展示，不重试。
    #[error("{vendor} 返回 {status}：{message}")]
    Upstream { vendor: &'static str, status: u16, message: String },

    /// 网络层失败（连不上、超时、连接被重置）。可以重试。
    #[error("网络错误：{0}")]
    Network(String),

    /// 上游任务本身失败（视频生成失败、被取消）。
    #[error("生成失败：{0}")]
    Failed(String),

    #[error("未知模型：{0}")]
    UnknownModel(String),

    #[error("{0}")]
    Config(String),

    #[error("文件读写失败：{0}")]
    Io(#[from] std::io::Error),

    #[error("数据库错误：{0}")]
    Db(#[from] rusqlite::Error),

    #[error("{0}")]
    Other(String),
}

impl GenError {
    pub fn retryable(&self) -> bool {
        matches!(self, GenError::Network(_))
            || matches!(self, GenError::Upstream { status, .. } if *status == 429 || *status >= 500)
    }
}

impl From<reqwest::Error> for GenError {
    fn from(e: reqwest::Error) -> Self {
        GenError::Network(e.to_string())
    }
}

impl From<serde_json::Error> for GenError {
    fn from(e: serde_json::Error) -> Self {
        GenError::Other(format!("JSON 解析失败：{e}"))
    }
}

pub type Result<T> = std::result::Result<T, GenError>;
