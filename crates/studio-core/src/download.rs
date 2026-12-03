//! 把结果落到本地：`保存目录/YYYY-MM-DD/<任务号前8位>_<序号>.<扩展名>`，旁边写一份同名 .json 记录参数。
//! 先写 .part 再改名，下载到一半断掉不会留下看起来完整的坏文件。

use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use reqwest::Client;
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::error::{GenError, Result};
use crate::generation::RemoteArtifact;
use crate::store::Job;

/// 单个任务所有文件合计的上限，与御相同（512 MB）。
pub const MAX_JOB_BYTES: u64 = 512 * 1024 * 1024;

pub fn ext_for_mime(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or("").trim() {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        m if m.starts_with("video/") => "mp4",
        _ => "png",
    }
}

pub fn job_dir(save_root: &Path, job: &Job) -> PathBuf {
    let day = job.created_at.get(..10).unwrap_or("unknown");
    save_root.join(day)
}

pub async fn save_all(http: &Client, save_root: &Path, job: &Job, artifacts: &[RemoteArtifact]) -> Result<Vec<PathBuf>> {
    let dir = job_dir(save_root, job);
    tokio::fs::create_dir_all(&dir).await?;
    let stem = job.id.chars().filter(|c| *c != '-').take(8).collect::<String>();
    let mut budget = MAX_JOB_BYTES;
    let mut paths = Vec::new();
    for (i, a) in artifacts.iter().enumerate() {
        let (bytes_mime, final_path) = save_one(http, &dir, &format!("{stem}_{}", i + 1), a, &mut budget).await?;
        let _ = bytes_mime;
        paths.push(final_path);
    }
    let record = json!({
        "job_id": job.id,
        "created_at": job.created_at,
        "model": job.model,
        "route": job.route,
        "task_id": job.task_id,
        "params": job.params,
        "files": paths.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).collect::<Vec<_>>(),
    });
    let json_path = dir.join(format!("{stem}.json"));
    tokio::fs::write(&json_path, serde_json::to_vec_pretty(&record)?).await?;
    Ok(paths)
}

async fn save_one(
    http: &Client,
    dir: &Path,
    stem: &str,
    a: &RemoteArtifact,
    budget: &mut u64,
) -> Result<(String, PathBuf)> {
    if let Some(data) = &a.data {
        spend(budget, data.len() as u64)?;
        let path = dir.join(format!("{stem}.{}", ext_for_mime(&a.mime)));
        let part = path.with_extension("part");
        tokio::fs::write(&part, data).await?;
        tokio::fs::rename(&part, &path).await?;
        return Ok((a.mime.clone(), path));
    }
    let url = a.url.as_deref().ok_or_else(|| GenError::Other("结果既没有链接也没有数据".into()))?;
    let resp = http.get(url).send().await?;
    if !resp.status().is_success() {
        return Err(GenError::Network(format!("下载结果失败：HTTP {}（链接可能已过期）", resp.status())));
    }
    // 以厂商实际返回的类型为准：请求的是 mp4，回来的也可能是别的。
    let served = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or("").trim().to_string())
        .filter(|s| s.starts_with("image/") || s.starts_with("video/"))
        .unwrap_or_else(|| a.mime.clone());
    let path = dir.join(format!("{stem}.{}", ext_for_mime(&served)));
    let part = path.with_extension("part");
    let mut file = tokio::fs::File::create(&part).await?;
    let mut stream = resp.bytes_stream();
    let result: Result<()> = async {
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            spend(budget, chunk.len() as u64)?;
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        Ok(())
    }
    .await;
    drop(file);
    if let Err(e) = result {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(e);
    }
    tokio::fs::rename(&part, &path).await?;
    Ok((served, path))
}

fn spend(budget: &mut u64, n: u64) -> Result<()> {
    if n > *budget {
        return Err(GenError::Other(format!("结果文件合计超过 {} MB 上限", MAX_JOB_BYTES / 1024 / 1024)));
    }
    *budget -= n;
    Ok(())
}
