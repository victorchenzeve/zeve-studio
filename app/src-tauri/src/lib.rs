mod canvas;
mod settings;

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use serde::Serialize;
use studio_core::{relay, Catalog, GenParams, Job, JobManager, ModelKind, Store};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

use settings::{Mode, Settings};

struct AppState {
    jobs: JobManager,
    settings: RwLock<Settings>,
    settings_path: PathBuf,
    user_catalog: PathBuf,
}

type Res<T> = Result<T, String>;

fn err<E: ToString>(e: E) -> String {
    e.to_string()
}

#[derive(Serialize)]
struct SettingsView {
    mode: Mode,
    relay_base_url: String,
    save_dir: PathBuf,
    /// 只告诉界面“填没填”，密钥本身不回传。
    keys: std::collections::BTreeMap<&'static str, bool>,
    config_dir: PathBuf,
}

#[derive(Serialize)]
struct ModelView {
    id: String,
    label: String,
    kind: ModelKind,
    route: String,
    route_label: String,
    sizes: Vec<String>,
    max_n: u32,
    note: Option<String>,
    /// 这条线路有没有可用的密钥。
    available: bool,
}

fn apply(app: &AppHandle, state: &AppState) {
    let s = state.settings.read().unwrap().clone();
    let cat = Catalog::load(Some(&state.user_catalog)).unwrap_or_else(|e| {
        eprintln!("{e}");
        Catalog::builtin()
    });
    state.jobs.set_endpoints(settings::endpoints(&s, &cat));
    state.jobs.set_catalog(cat);
    state.jobs.set_save_root(s.save_dir.clone());
    let _ = std::fs::create_dir_all(&s.save_dir);
    // 允许界面通过 asset 协议显示保存目录里的作品。
    let _ = app.asset_protocol_scope().allow_directory(&s.save_dir, true);
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> SettingsView {
    let s = state.settings.read().unwrap().clone();
    SettingsView {
        mode: s.mode,
        relay_base_url: s.relay_base_url,
        save_dir: s.save_dir,
        keys: settings::KEY_NAMES.iter().map(|k| (*k, settings::get_key(k).is_some())).collect(),
        config_dir: state.settings_path.parent().map(PathBuf::from).unwrap_or_default(),
    }
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<AppState>, mode: Mode, relay_base_url: String, save_dir: PathBuf) -> Res<()> {
    if save_dir.as_os_str().is_empty() {
        return Err("请选择保存文件夹".into());
    }
    let s = Settings { mode, relay_base_url: relay_base_url.trim().to_string(), save_dir };
    s.save(&state.settings_path).map_err(err)?;
    *state.settings.write().unwrap() = s;
    apply(&app, &state);
    Ok(())
}

#[tauri::command]
fn set_key(app: AppHandle, state: State<AppState>, name: String, value: Option<String>) -> Res<()> {
    settings::set_key(&name, value.as_deref())?;
    apply(&app, &state);
    Ok(())
}

#[tauri::command]
async fn test_connection(state: State<'_, AppState>) -> Res<String> {
    let s = state.settings.read().unwrap().clone();
    match s.mode {
        Mode::Relay => {
            if s.relay_base_url.trim().is_empty() {
                return Err("请先填写中转站地址".into());
            }
            let key = settings::get_key("relay").ok_or("请先填写中转站密钥")?;
            let b = relay::balance(state.jobs.http(), &s.relay_base_url, &key).await.map_err(err)?;
            let yuan = b.balance as f64 / 100.0;
            Ok(format!("连接成功，余额 {yuan:.2} 元"))
        }
        Mode::Direct => {
            let n = state.jobs.endpoints().len();
            if n == 0 {
                Err("还没有填写任何厂商密钥".into())
            } else {
                Ok(format!("已配置 {n} 条线路。直连模式下首次生成时才会真正校验密钥。"))
            }
        }
    }
}

#[tauri::command]
fn list_models(state: State<AppState>) -> Vec<ModelView> {
    let cat = state.jobs.catalog();
    let eps = state.jobs.endpoints();
    let mut out = Vec::new();
    for (name, route) in &cat.generators {
        for m in &route.models {
            out.push(ModelView {
                id: m.id.clone(),
                label: m.label.clone().unwrap_or_else(|| m.id.clone()),
                kind: m.kind,
                route: name.clone(),
                route_label: route.label.clone().unwrap_or_else(|| name.clone()),
                sizes: m.sizes.clone(),
                max_n: m.max_n.unwrap_or(1),
                note: m.note.clone(),
                available: eps.contains_key(name),
            });
        }
    }
    out
}

// 这两个命令写成 async：后台任务要在 Tauri 的 tokio 运行时里启动。
#[tauri::command]
async fn submit_job(state: State<'_, AppState>, model: String, params: GenParams) -> Res<Job> {
    state.jobs.submit(&model, params).map_err(err)
}

#[tauri::command]
fn list_jobs(state: State<AppState>, limit: Option<u32>, offset: Option<u32>, only_succeeded: Option<bool>) -> Res<Vec<Job>> {
    state
        .jobs
        .store()
        .list(limit.unwrap_or(100), offset.unwrap_or(0), only_succeeded.unwrap_or(false))
        .map_err(err)
}

#[tauri::command]
async fn retry_job(state: State<'_, AppState>, id: String) -> Res<Job> {
    state.jobs.retry(&id).map_err(err)
}

#[tauri::command]
async fn cancel_job(state: State<'_, AppState>, id: String) -> Res<()> {
    state.jobs.cancel(&id).await.map_err(err)
}

/// 只删记录，不删本地文件。
#[tauri::command]
fn delete_job(state: State<AppState>, id: String) -> Res<()> {
    if state.jobs.is_running(&id) {
        return Err("任务还在进行，请先取消".into());
    }
    state.jobs.store().delete(&id).map_err(err)
}

#[tauri::command]
fn open_path(app: AppHandle, path: PathBuf) -> Res<()> {
    app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(err)
}

#[tauri::command]
fn reveal_path(app: AppHandle, path: PathBuf) -> Res<()> {
    app.opener().reveal_item_in_dir(path).map_err(err)
}

#[tauri::command]
fn open_save_dir(app: AppHandle, state: State<AppState>) -> Res<()> {
    let dir = state.settings.read().unwrap().save_dir.clone();
    std::fs::create_dir_all(&dir).map_err(err)?;
    app.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(err)
}

fn save_root(state: &AppState) -> PathBuf {
    state.settings.read().unwrap().save_dir.clone()
}

#[tauri::command]
fn canvas_read_image(path: PathBuf) -> Res<String> {
    canvas::read_image_data_url(&path)
}

#[tauri::command]
fn canvas_export_png(state: State<AppState>, name: String, data_url: String) -> Res<PathBuf> {
    canvas::export_png(&save_root(&state), &name, &data_url)
}

#[tauri::command]
fn canvas_save_design(state: State<AppState>, name: String, json: String) -> Res<PathBuf> {
    canvas::save_design(&save_root(&state), &name, &json)
}

#[tauri::command]
fn canvas_list_designs(state: State<AppState>) -> Vec<canvas::DesignEntry> {
    canvas::list_designs(&save_root(&state))
}

#[tauri::command]
fn canvas_load_design(state: State<AppState>, name: String) -> Res<String> {
    canvas::load_design(&save_root(&state), &name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let data_dir = app.path().app_data_dir()?;
            let default_save = app
                .path()
                .picture_dir()
                .or_else(|_| app.path().home_dir())
                .map(|p| p.join("zeve-studio"))?;
            let settings_path = config_dir.join("settings.json");
            let settings = Settings::load(&settings_path, default_save);
            let store = Arc::new(Store::open(&data_dir.join("studio.db")).map_err(|e| e.to_string())?);
            let handle = app.handle().clone();
            let jobs = JobManager::new(
                store,
                Catalog::builtin(),
                settings.save_dir.clone(),
                Arc::new(move |job: &Job| {
                    let _ = handle.emit("job", job);
                }),
            );
            let state = AppState {
                jobs,
                settings: RwLock::new(settings),
                settings_path,
                user_catalog: config_dir.join("models.json"),
            };
            apply(app.handle(), &state);
            let resume = state.jobs.clone();
            app.manage(state);
            tauri::async_runtime::spawn(async move {
                if let Err(e) = resume.resume_unfinished() {
                    eprintln!("恢复未完成任务失败：{e}");
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            set_key,
            test_connection,
            list_models,
            submit_job,
            list_jobs,
            retry_job,
            cancel_job,
            delete_job,
            open_path,
            reveal_path,
            open_save_dir,
            canvas_read_image,
            canvas_export_png,
            canvas_save_design,
            canvas_list_designs,
            canvas_load_design,
        ])
        .build(tauri::generate_context!())
        .expect("启动失败")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<AppState>().jobs.shutdown();
            }
        });
}
