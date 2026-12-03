use std::path::{Path, PathBuf};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::Result;

fn one() -> u32 {
    1
}

/// 一次生成的参数。参考图存本地路径，提交时才读成 data URL，避免把大图塞进数据库和界面消息。
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct GenParams {
    pub prompt: String,
    #[serde(default = "one")]
    pub n: u32,
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub seed: Option<i64>,
    #[serde(default)]
    pub reference_images: Vec<PathBuf>,
    /// 原样并入请求体的厂商参数，例如 Seedance 的 duration、resolution。
    #[serde(default)]
    pub extra: Map<String, Value>,
}

impl GenParams {
    pub fn reference_data_urls(&self) -> Result<Vec<String>> {
        self.reference_images.iter().map(|p| data_url(p)).collect()
    }
}

pub fn mime_for_path(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        _ => "image/png",
    }
}

pub fn data_url(p: &Path) -> Result<String> {
    let bytes = std::fs::read(p)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:{};base64,{}", mime_for_path(p), b64))
}
