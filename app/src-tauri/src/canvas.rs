//! 画布的本地文件操作：读图给画布显示、导出 PNG、保存和打开设计文件。
//! 所有文件都在用户的保存文件夹下：`画布设计/` 放设计文件，`画布导出/日期/` 放导出的图片。

use std::path::{Path, PathBuf};

use base64::Engine;
use serde::Serialize;

pub const DESIGN_DIR: &str = "画布设计";
pub const EXPORT_DIR: &str = "画布导出";
const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

/// 文件名里不允许的字符换成下划线，空名字用“未命名”。
pub fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c })
        .take(80)
        .collect();
    let cleaned = cleaned.trim_matches(|c| c == '.' || c == ' ').to_string();
    if cleaned.is_empty() {
        "未命名".into()
    } else {
        cleaned
    }
}

fn image_mime(p: &Path) -> Option<&'static str> {
    match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "bmp" => Some("image/bmp"),
        _ => None,
    }
}

/// 把本地图片读成 data URL。画布用 data URL 显示图片，导出 PNG 时不会因为跨域被浏览器拦下。
pub fn read_image_data_url(path: &Path) -> Result<String, String> {
    let mime = image_mime(path).ok_or("只支持 png、jpg、webp、gif、bmp 图片")?;
    let meta = std::fs::metadata(path).map_err(|e| format!("读不到图片：{e}"))?;
    if meta.len() > MAX_IMAGE_BYTES {
        return Err("图片超过 64 MB，无法放进画布".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(format!("data:{mime};base64,{}", b64().encode(bytes)))
}

fn decode_png_data_url(data_url: &str) -> Result<Vec<u8>, String> {
    let b = data_url.strip_prefix("data:image/png;base64,").ok_or("导出数据不是 PNG")?;
    b64().decode(b).map_err(|e| format!("导出数据无法解码：{e}"))
}

/// 导出为 `保存文件夹/画布导出/日期/名称_时分秒.png`。
pub fn export_png(save_root: &Path, name: &str, data_url: &str) -> Result<PathBuf, String> {
    let bytes = decode_png_data_url(data_url)?;
    let now = chrono_like_now();
    let dir = save_root.join(EXPORT_DIR).join(&now.0);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}_{}.png", sanitize(name), now.1));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

#[derive(Serialize)]
pub struct DesignEntry {
    pub name: String,
    pub path: PathBuf,
    pub modified_ms: u128,
}

fn design_dir(save_root: &Path) -> PathBuf {
    save_root.join(DESIGN_DIR)
}

pub fn save_design(save_root: &Path, name: &str, json: &str) -> Result<PathBuf, String> {
    serde_json::from_str::<serde_json::Value>(json).map_err(|e| format!("设计数据格式错误：{e}"))?;
    let dir = design_dir(save_root);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}.json", sanitize(name)));
    let tmp = path.with_extension("json.part");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn list_designs(save_root: &Path) -> Vec<DesignEntry> {
    let Ok(rd) = std::fs::read_dir(design_dir(save_root)) else { return vec![] };
    let mut out: Vec<DesignEntry> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .map(|e| {
            let modified_ms = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis())
                .unwrap_or(0);
            DesignEntry {
                name: e.path().file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                path: e.path(),
                modified_ms,
            }
        })
        .collect();
    out.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms));
    out
}

/// 只允许打开设计文件夹里的文件。
pub fn load_design(save_root: &Path, name: &str) -> Result<String, String> {
    let path = design_dir(save_root).join(format!("{}.json", sanitize(name)));
    std::fs::read_to_string(&path).map_err(|e| format!("打不开设计“{name}”：{e}"))
}

/// (日期, 时分秒)，用本地时间。
fn chrono_like_now() -> (String, String) {
    let now = studio_core::local_now();
    (now.format("%Y-%m-%d").to_string(), now.format("%H%M%S").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_names() {
        assert_eq!(sanitize("  a/b:c*?  "), "a_b_c__");
        assert_eq!(sanitize(".."), "未命名");
        assert_eq!(sanitize("海报 v2"), "海报 v2");
    }

    #[test]
    fn design_roundtrip_and_export() {
        let d = tempfile::tempdir().unwrap();
        let p = save_design(d.path(), "海报/1", r#"{"v":1}"#).unwrap();
        assert!(p.ends_with("画布设计/海报_1.json"));
        assert_eq!(load_design(d.path(), "海报/1").unwrap(), r#"{"v":1}"#);
        assert_eq!(list_designs(d.path()).len(), 1);
        assert!(save_design(d.path(), "x", "not json").is_err());

        let png = format!("data:image/png;base64,{}", b64().encode(b"\x89PNGxx"));
        let out = export_png(d.path(), "海报", &png).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"\x89PNGxx");
        let url = read_image_data_url(&out).unwrap();
        assert!(url.starts_with("data:image/png;base64,"));
        assert!(read_image_data_url(&d.path().join("a.txt")).is_err());
    }
}
