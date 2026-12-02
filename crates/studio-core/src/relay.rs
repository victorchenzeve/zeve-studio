//! 中转站自己的接口（余额、上架模型）。生成接口沿用方舟和百炼的官方格式，走 generation.rs。

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{GenError, Result};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Balance {
    #[serde(default)]
    pub email: Option<String>,
    pub balance: i64,
    #[serde(default)]
    pub unit: Option<String>,
}

pub async fn balance(http: &Client, base_url: &str, api_key: &str) -> Result<Balance> {
    let url = format!("{}/v1/me", base_url.trim_end_matches('/'));
    let resp = http.get(url).bearer_auth(api_key).send().await?;
    let status = resp.status().as_u16();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if status >= 400 {
        let message = v
            .get("detail")
            .map(|d| d.as_str().map(str::to_string).unwrap_or_else(|| d.to_string()))
            .unwrap_or_else(|| format!("HTTP {status}"));
        return Err(GenError::Upstream { vendor: "中转站", status, message });
    }
    Ok(serde_json::from_value(v)?)
}

/// 中转站上架的模型 ID（用来在界面上只显示能用的模型）。失败时返回 None，界面退回到本地目录。
pub async fn listed_models(http: &Client, base_url: &str) -> Option<Vec<String>> {
    let url = format!("{}/v1/models", base_url.trim_end_matches('/'));
    let v: Value = http.get(url).send().await.ok()?.json().await.ok()?;
    let arr = v.get("models").and_then(Value::as_array)?;
    Some(arr.iter().filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string)).collect())
}
