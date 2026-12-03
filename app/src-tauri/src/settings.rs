//! 设置：普通选项存在 <配置目录>/settings.json，密钥存在系统凭据管理器（Windows 凭据管理器 / macOS 钥匙串），
//! 不以明文写进任何文件。studio 只用自己的目录，不读写御的配置。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use studio_core::{Catalog, Endpoint, Endpoints};

const KEYRING_SERVICE: &str = "zeve-studio";
pub const KEY_NAMES: [&str; 3] = ["relay", "ark", "dashscope"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// 用中转站的一把密钥调用所有模型。
    Relay,
    /// 直接填方舟、百炼的密钥。
    Direct,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub mode: Mode,
    pub relay_base_url: String,
    pub save_dir: PathBuf,
}

impl Settings {
    pub fn default_with(save_dir: PathBuf) -> Self {
        Self { mode: Mode::Relay, relay_base_url: String::new(), save_dir }
    }

    pub fn load(path: &Path, default_save: PathBuf) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_else(|| Self::default_with(default_save))
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(self).unwrap())
    }
}

fn entry(name: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, name)
}

pub fn get_key(name: &str) -> Option<String> {
    entry(name).ok()?.get_password().ok().filter(|s| !s.is_empty())
}

pub fn set_key(name: &str, value: Option<&str>) -> Result<(), String> {
    if !KEY_NAMES.contains(&name) {
        return Err(format!("未知的密钥名：{name}"));
    }
    let e = entry(name).map_err(|e| e.to_string())?;
    match value.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) => e.set_password(v).map_err(|e| format!("无法写入系统凭据管理器：{e}")),
        None => match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        },
    }
}

/// 按当前设置和已保存的密钥，算出每条线路的地址和密钥。没有密钥的线路不出现。
pub fn endpoints(settings: &Settings, catalog: &Catalog) -> Endpoints {
    let mut out = Endpoints::new();
    match settings.mode {
        Mode::Relay => {
            let base = settings.relay_base_url.trim().trim_end_matches('/');
            let Some(key) = get_key("relay") else { return out };
            if base.is_empty() {
                return out;
            }
            for (name, route) in &catalog.generators {
                if let Some(p) = &route.relay_path {
                    out.insert(name.clone(), Endpoint { base_url: format!("{base}{p}"), api_key: key.clone() });
                }
            }
        }
        Mode::Direct => {
            for (name, route) in &catalog.generators {
                if let Some(key) = get_key(name) {
                    out.insert(name.clone(), Endpoint { base_url: route.base_url.clone(), api_key: key });
                }
            }
        }
    }
    out
}
