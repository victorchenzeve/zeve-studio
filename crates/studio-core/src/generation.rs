//! 两种上游协议：火山方舟（Seedream 同步出图、Seedance 异步视频任务）和阿里百炼原生接口（Qwen-Image）。
//! 中转站沿用这两家的官方格式，所以直连和走中转站是同一份代码，只换地址和密钥。
//!
//! 与御的 `generate()` 一步到底不同，这里拆成 `submit` 和 `poll`：任务号一拿到就交给调用方存盘，
//! 之后无论等多久、应用是否重启，都只查询，不重新提交。

use reqwest::{Client, Response};
use serde_json::{json, Map, Value};

use crate::catalog::ModelKind;
use crate::error::{GenError, Result};
use crate::params::GenParams;

pub const ARK: &str = "ark";
pub const DASHSCOPE: &str = "dashscope_image";
const DS_PATH: &str = "/services/aigc/multimodal-generation/generation";

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub base_url: String,
    pub api_key: String,
}

impl Endpoint {
    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url.trim_end_matches('/'), path)
    }
}

/// 上游给出的一个结果：多数是会过期的链接，少数直接给字节。
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteArtifact {
    pub mime: String,
    pub url: Option<String>,
    pub data: Option<Vec<u8>>,
}

impl RemoteArtifact {
    fn url(mime: &str, url: &str) -> Self {
        Self { mime: mime.into(), url: Some(url.into()), data: None }
    }
}

#[derive(Debug)]
pub enum Submitted {
    Done(Vec<RemoteArtifact>),
    Task(String),
}

#[derive(Debug)]
pub enum PollState {
    Running(Option<String>),
    Done(Vec<RemoteArtifact>),
    Failed(String),
}

pub async fn submit(
    http: &Client,
    route_type: &str,
    ep: &Endpoint,
    model: &str,
    kind: ModelKind,
    params: &GenParams,
) -> Result<Submitted> {
    match route_type {
        ARK if kind == ModelKind::Video => ark_video_create(http, ep, model, params).await,
        ARK => ark_image(http, ep, model, params).await,
        DASHSCOPE => ds_generate(http, ep, model, params).await,
        other => Err(GenError::Config(format!("不支持的线路类型：{other}"))),
    }
}

pub async fn poll(http: &Client, route_type: &str, ep: &Endpoint, task_id: &str) -> Result<PollState> {
    match route_type {
        ARK => ark_video_poll(http, ep, task_id).await,
        DASHSCOPE => ds_poll(http, ep, task_id).await,
        other => Err(GenError::Config(format!("不支持的线路类型：{other}"))),
    }
}

/// 尽力取消上游任务（只有方舟视频支持）。失败不报错。
pub async fn cancel(http: &Client, route_type: &str, ep: &Endpoint, task_id: &str) {
    if route_type == ARK {
        let _ = http
            .delete(ep.url(&format!("/contents/generations/tasks/{task_id}")))
            .bearer_auth(&ep.api_key)
            .send()
            .await;
    }
}

/// 推荐的轮询间隔（秒）。与御一致：方舟视频 5 秒，百炼图片 2 秒。
pub fn poll_interval_secs(route_type: &str) -> u64 {
    if route_type == ARK {
        5
    } else {
        2
    }
}

// ---------------- 方舟 ----------------

fn merge_extra(payload: &mut Map<String, Value>, extra: &Map<String, Value>) {
    for (k, v) in extra {
        payload.insert(k.clone(), v.clone());
    }
}

async fn ark_image(http: &Client, ep: &Endpoint, model: &str, p: &GenParams) -> Result<Submitted> {
    let mut body = Map::new();
    body.insert("model".into(), json!(model));
    body.insert("prompt".into(), json!(p.prompt));
    body.insert("n".into(), json!(p.n.max(1)));
    if let Some(s) = &p.size {
        body.insert("size".into(), json!(s));
    }
    if let Some(seed) = p.seed {
        body.insert("seed".into(), json!(seed));
    }
    let refs = p.reference_data_urls()?;
    // Seedream 的参考图字段叫 image。丢掉它不会报错，只会生成一张无关的新图，所以必须带上。
    match refs.len() {
        0 => {}
        1 => {
            body.insert("image".into(), json!(refs[0]));
        }
        _ => {
            body.insert("image".into(), json!(refs));
        }
    }
    merge_extra(&mut body, &p.extra);
    let resp = http.post(ep.url("/images/generations")).bearer_auth(&ep.api_key).json(&body).send().await?;
    let v = ark_json(resp).await?;
    let mut out = Vec::new();
    for item in v.get("data").and_then(Value::as_array).into_iter().flatten() {
        if let Some(u) = item.get("url").and_then(Value::as_str) {
            out.push(RemoteArtifact::url("image/png", u));
        } else if let Some(b) = item.get("b64_json").and_then(Value::as_str) {
            use base64::Engine;
            let data = base64::engine::general_purpose::STANDARD
                .decode(b)
                .map_err(|e| GenError::Other(format!("方舟返回的图片数据无法解码：{e}")))?;
            out.push(RemoteArtifact { mime: "image/png".into(), url: None, data: Some(data) });
        }
    }
    if out.is_empty() {
        return Err(GenError::Failed("方舟没有返回图片".into()));
    }
    Ok(Submitted::Done(out))
}

async fn ark_video_create(http: &Client, ep: &Endpoint, model: &str, p: &GenParams) -> Result<Submitted> {
    let mut content = vec![json!({"type": "text", "text": p.prompt})];
    for u in p.reference_data_urls()? {
        content.push(json!({"type": "image_url", "image_url": {"url": u}}));
    }
    let mut body = Map::new();
    body.insert("model".into(), json!(model));
    body.insert("content".into(), Value::Array(content));
    if let Some(seed) = p.seed {
        body.insert("seed".into(), json!(seed));
    }
    merge_extra(&mut body, &p.extra);
    let resp = http
        .post(ep.url("/contents/generations/tasks"))
        .bearer_auth(&ep.api_key)
        .json(&body)
        .send()
        .await?;
    let v = ark_json(resp).await?;
    let id = v.get("id").and_then(Value::as_str).unwrap_or_default();
    if id.is_empty() {
        return Err(GenError::Failed("方舟接受了视频任务，但没有返回任务号".into()));
    }
    Ok(Submitted::Task(id.to_string()))
}

async fn ark_video_poll(http: &Client, ep: &Endpoint, task_id: &str) -> Result<PollState> {
    let resp = http
        .get(ep.url(&format!("/contents/generations/tasks/{task_id}")))
        .bearer_auth(&ep.api_key)
        .send()
        .await?;
    let v = ark_json(resp).await?;
    let status = v.get("status").and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase();
    match status.as_str() {
        "succeeded" => {
            let url = v.pointer("/content/video_url").and_then(Value::as_str).unwrap_or_default();
            if url.is_empty() {
                return Ok(PollState::Failed("任务显示成功，但没有返回视频地址".into()));
            }
            Ok(PollState::Done(vec![RemoteArtifact::url("video/mp4", url)]))
        }
        "failed" | "cancelled" | "canceled" | "expired" => Ok(PollState::Failed(error_text(&v).unwrap_or(status))),
        _ => Ok(PollState::Running(Some(status))),
    }
}

fn error_text(v: &Value) -> Option<String> {
    // 中转站自己的错误（余额不足、密钥无效）用 FastAPI 的 {"detail": ...} 格式。
    if let Some(d) = v.get("detail") {
        let text = d.as_str().map(str::to_string).unwrap_or_else(|| d.to_string());
        return Some(match text.as_str() {
            "insufficient balance" => "中转站余额不足".to_string(),
            "invalid api key" | "missing api key" => "中转站密钥无效".to_string(),
            _ => text,
        });
    }
    let e = v.get("error")?;
    if let Some(s) = e.as_str() {
        return Some(s.to_string());
    }
    let msg = e.get("message").and_then(Value::as_str);
    let code = e.get("code").and_then(Value::as_str);
    match (code, msg) {
        (Some(c), Some(m)) => Some(format!("{c}：{m}")),
        (_, Some(m)) => Some(m.to_string()),
        (Some(c), _) => Some(c.to_string()),
        _ => Some(e.to_string()),
    }
}

async fn ark_json(resp: Response) -> Result<Value> {
    let status = resp.status().as_u16();
    let text = resp.text().await?;
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if status >= 400 {
        let message = error_text(&v).unwrap_or(text);
        return Err(GenError::Upstream { vendor: "方舟", status, message });
    }
    Ok(v)
}

// ---------------- 百炼 ----------------

fn ds_body(model: &str, p: &GenParams) -> Result<Value> {
    // 参考图在前、指令在后，与百炼官方编辑示例的顺序一致。
    let mut content: Vec<Value> = p.reference_data_urls()?.into_iter().map(|u| json!({"image": u})).collect();
    content.push(json!({"text": p.prompt}));
    let mut parameters = Map::new();
    if let Some(s) = &p.size {
        parameters.insert("size".into(), json!(s));
    }
    if p.n > 1 {
        parameters.insert("n".into(), json!(p.n));
    }
    if let Some(seed) = p.seed {
        parameters.insert("seed".into(), json!(seed));
    }
    merge_extra(&mut parameters, &p.extra);
    let mut body = json!({
        "model": model,
        "input": {"messages": [{"role": "user", "content": content}]},
    });
    if !parameters.is_empty() {
        body["parameters"] = Value::Object(parameters);
    }
    Ok(body)
}

fn ds_artifacts(v: &Value) -> Result<Vec<RemoteArtifact>> {
    let mut out = Vec::new();
    for choice in v.pointer("/output/choices").and_then(Value::as_array).into_iter().flatten() {
        for block in choice.pointer("/message/content").and_then(Value::as_array).into_iter().flatten() {
            if let Some(u) = block.get("image").and_then(Value::as_str) {
                out.push(RemoteArtifact::url("image/png", u));
            }
        }
    }
    if out.is_empty() {
        // 百炼拒绝提示词时返回 200 加空结果，这是一个真实结果，要报给用户。
        let code = v.get("code").and_then(Value::as_str).unwrap_or("无错误码");
        return Err(GenError::Failed(format!("百炼没有返回图片（{code}）")));
    }
    Ok(out)
}

async fn ds_generate(http: &Client, ep: &Endpoint, model: &str, p: &GenParams) -> Result<Submitted> {
    let resp = http.post(ep.url(DS_PATH)).bearer_auth(&ep.api_key).json(&ds_body(model, p)?).send().await?;
    let v = ds_json(resp).await?;
    Ok(Submitted::Done(ds_artifacts(&v)?))
}

async fn ds_poll(http: &Client, ep: &Endpoint, task_id: &str) -> Result<PollState> {
    let resp = http.get(ep.url(&format!("/tasks/{task_id}"))).bearer_auth(&ep.api_key).send().await?;
    let v = ds_json(resp).await?;
    let status = v.pointer("/output/task_status").and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase();
    match status.as_str() {
        "succeeded" => match ds_artifacts(&v) {
            Ok(a) => Ok(PollState::Done(a)),
            Err(e) => Ok(PollState::Failed(e.to_string())),
        },
        "failed" | "canceled" | "cancelled" | "unknown" => Ok(PollState::Failed(
            v.get("message").and_then(Value::as_str).map(str::to_string).unwrap_or(status),
        )),
        _ => Ok(PollState::Running(Some(status))),
    }
}

async fn ds_json(resp: Response) -> Result<Value> {
    let status = resp.status().as_u16();
    let text = resp.text().await?;
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if status >= 400 {
        let message = v
            .get("message")
            .or_else(|| v.get("code"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| error_text(&v))
            .unwrap_or(text);
        return Err(GenError::Upstream { vendor: "百炼", status, message });
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ds_body_orders_refs_first_and_omits_n1() {
        let p = GenParams { prompt: "hi".into(), n: 1, size: Some("1328*1328".into()), ..Default::default() };
        let b = ds_body("m", &p).unwrap();
        assert_eq!(b["input"]["messages"][0]["content"][0]["text"], "hi");
        assert!(b["parameters"].get("n").is_none());
        assert_eq!(b["parameters"]["size"], "1328*1328");
    }

    #[test]
    fn ds_empty_choices_is_failure() {
        let v = json!({"output": {"choices": []}, "code": "DataInspectionFailed"});
        let e = ds_artifacts(&v).unwrap_err().to_string();
        assert!(e.contains("DataInspectionFailed"));
    }
}
