//! 模型目录。内置一份，用户可以用同样格式的 models.json 覆盖或追加（与御的 ~/.yu/models.json 同一思路，
//! 但 studio 只读自己的配置目录，不碰御的文件）。

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{GenError, Result};

const BUILTIN: &str = include_str!("../catalog.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelKind {
    Image,
    Video,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelEntry {
    pub id: String,
    pub kind: ModelKind,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub sizes: Vec<String>,
    #[serde(default)]
    pub max_n: Option<u32>,
}

/// 一条线路：一种协议、一个默认地址、一组模型。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Route {
    /// 协议类型："ark" 或 "dashscope_image"。
    #[serde(rename = "type")]
    pub route_type: String,
    #[serde(default)]
    pub label: Option<String>,
    /// 直连厂商时的默认地址。
    pub base_url: String,
    /// 走中转站时，接在中转站地址后面的路径。
    #[serde(default)]
    pub relay_path: Option<String>,
    #[serde(default)]
    pub models: Vec<ModelEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(default)]
    pub version: u32,
    pub generators: BTreeMap<String, Route>,
}

/// 按模型 ID 找到的线路。
#[derive(Clone, Debug)]
pub struct Resolved {
    pub route_name: String,
    pub route: Route,
    pub model: ModelEntry,
}

impl Catalog {
    pub fn builtin() -> Self {
        serde_json::from_str(BUILTIN).expect("内置 catalog.json 格式错误")
    }

    /// 内置目录 + 用户覆盖。用户文件里同名线路的字段覆盖内置值；同 ID 的模型覆盖，新 ID 追加。
    pub fn load(user_file: Option<&Path>) -> Result<Self> {
        let mut cat = Self::builtin();
        if let Some(path) = user_file {
            if path.exists() {
                let text = std::fs::read_to_string(path)?;
                let user: Catalog = serde_json::from_str(&text)
                    .map_err(|e| GenError::Config(format!("{} 格式错误：{e}", path.display())))?;
                cat.merge(user);
            }
        }
        Ok(cat)
    }

    fn merge(&mut self, other: Catalog) {
        for (name, route) in other.generators {
            match self.generators.get_mut(&name) {
                None => {
                    self.generators.insert(name, route);
                }
                Some(base) => {
                    base.route_type = route.route_type;
                    base.base_url = route.base_url;
                    if route.label.is_some() {
                        base.label = route.label;
                    }
                    if route.relay_path.is_some() {
                        base.relay_path = route.relay_path;
                    }
                    for m in route.models {
                        match base.models.iter_mut().find(|x| x.id == m.id) {
                            Some(slot) => *slot = m,
                            None => base.models.push(m),
                        }
                    }
                }
            }
        }
    }

    pub fn resolve(&self, model: &str) -> Result<Resolved> {
        for (name, route) in &self.generators {
            if let Some(entry) = route.models.iter().find(|m| m.id == model) {
                return Ok(Resolved { route_name: name.clone(), route: route.clone(), model: entry.clone() });
            }
        }
        Err(GenError::UnknownModel(model.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_parses_and_resolves() {
        let c = Catalog::builtin();
        let r = c.resolve("doubao-seedance-2-0").unwrap();
        assert_eq!(r.route_name, "ark");
        assert_eq!(r.model.kind, ModelKind::Video);
        assert!(c.resolve("nope").is_err());
    }

    #[test]
    fn user_file_overrides_and_appends() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("models.json");
        std::fs::write(
            &p,
            r#"{"generators":{"ark":{"type":"ark","base_url":"http://x","models":[
                {"id":"doubao-seedream-4-5-251128","kind":"image","label":"改名"},
                {"id":"new-model","kind":"video"}]}}}"#,
        )
        .unwrap();
        let c = Catalog::load(Some(&p)).unwrap();
        let ark = &c.generators["ark"];
        assert_eq!(ark.base_url, "http://x");
        assert_eq!(ark.relay_path.as_deref(), Some("/ark/api/v3"));
        assert_eq!(c.resolve("doubao-seedream-4-5-251128").unwrap().model.label.as_deref(), Some("改名"));
        assert!(c.resolve("new-model").is_ok());
        assert!(c.resolve("doubao-seedance-2-0").is_ok());
    }
}
