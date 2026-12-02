//! 用 wiremock 模拟方舟和百炼，跑完整的 提交 → 轮询 → 下载落盘 流程。不需要任何真实密钥。

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use studio_core::{Catalog, Endpoint, Endpoints, GenParams, Job, JobManager, JobStatus, Store};
use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfake";

fn manager(server: &MockServer, dir: &std::path::Path, store: Arc<Store>) -> JobManager {
    let m = JobManager::new(store, Catalog::builtin(), dir.to_path_buf(), Arc::new(|_: &Job| {}));
    let mut eps = Endpoints::new();
    eps.insert("ark".into(), Endpoint { base_url: format!("{}/ark/api/v3", server.uri()), api_key: "sk-test".into() });
    eps.insert(
        "dashscope".into(),
        Endpoint { base_url: format!("{}/dashscope/api/v1", server.uri()), api_key: "sk-test".into() },
    );
    m.set_endpoints(eps);
    m.set_poll_interval(Some(Duration::from_millis(20)));
    m
}

async fn wait_done(m: &JobManager, id: &str) -> Job {
    for _ in 0..300 {
        let j = m.store().get(id).unwrap().unwrap();
        if j.status.is_finished() && !m.is_running(id) {
            return j;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("任务没有在时限内结束");
}

async fn files_mock(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/files/a.png"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG).insert_header("content-type", "image/png"))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/files/v.mp4"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"mp4".to_vec()).insert_header("content-type", "video/mp4"))
        .mount(server)
        .await;
}

#[tokio::test]
async fn ark_image_saves_files_and_record() {
    let server = MockServer::start().await;
    files_mock(&server).await;
    Mock::given(method("POST"))
        .and(path("/ark/api/v3/images/generations"))
        .and(header("authorization", "Bearer sk-test"))
        .and(body_partial_json(json!({"model": "doubao-seedream-5-0-260128", "n": 2, "size": "2K"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{"url": format!("{}/files/a.png", server.uri())}, {"url": format!("{}/files/a.png", server.uri())}]
        })))
        .expect(1)
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let m = manager(&server, dir.path(), Arc::new(Store::open_in_memory().unwrap()));
    let p = GenParams { prompt: "雪山".into(), n: 2, size: Some("2K".into()), ..Default::default() };
    let job = m.submit("doubao-seedream-5-0-260128", p).unwrap();
    let job = wait_done(&m, &job.id).await;
    assert_eq!(job.status, JobStatus::Succeeded, "{:?}", job.error);
    assert_eq!(job.files.len(), 2);
    for f in &job.files {
        assert_eq!(std::fs::read(f).unwrap(), PNG);
        assert_eq!(f.extension().unwrap(), "png");
    }
    let record = job.files[0].with_file_name(format!("{}.json", &job.id.replace('-', "")[..8]));
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(record).unwrap()).unwrap();
    assert_eq!(v["params"]["prompt"], "雪山");
}

#[tokio::test]
async fn ark_video_polls_then_downloads() {
    let server = MockServer::start().await;
    files_mock(&server).await;
    Mock::given(method("POST"))
        .and(path("/ark/api/v3/contents/generations/tasks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "cgt-1"})))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ark/api/v3/contents/generations/tasks/cgt-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "cgt-1", "status": "running"})))
        .up_to_n_times(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ark/api/v3/contents/generations/tasks/cgt-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "cgt-1", "status": "succeeded", "content": {"video_url": format!("{}/files/v.mp4", server.uri())}
        })))
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let m = manager(&server, dir.path(), Arc::new(Store::open_in_memory().unwrap()));
    let job = m.submit("doubao-seedance-2-0", GenParams { prompt: "猫弹钢琴".into(), n: 1, ..Default::default() }).unwrap();
    let job = wait_done(&m, &job.id).await;
    assert_eq!(job.status, JobStatus::Succeeded, "{:?}", job.error);
    assert_eq!(job.task_id.as_deref(), Some("cgt-1"));
    assert_eq!(job.files[0].extension().unwrap(), "mp4");
}

#[tokio::test]
async fn upstream_refusal_is_shown_verbatim() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/ark/api/v3/images/generations"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": {"code": "InputTextSensitiveContentDetected", "message": "refused"}
        })))
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let m = manager(&server, dir.path(), Arc::new(Store::open_in_memory().unwrap()));
    let job = m.submit("doubao-seedream-4-5-251128", GenParams { prompt: "x".into(), n: 1, ..Default::default() }).unwrap();
    let job = wait_done(&m, &job.id).await;
    assert_eq!(job.status, JobStatus::Failed);
    assert!(job.error.unwrap().contains("InputTextSensitiveContentDetected"));
}

#[tokio::test]
async fn dashscope_empty_result_fails() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/dashscope/api/v1/services/aigc/multimodal-generation/generation"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"output": {"choices": []}, "code": "DataInspectionFailed"})))
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let m = manager(&server, dir.path(), Arc::new(Store::open_in_memory().unwrap()));
    let job = m.submit("qwen-image-3.0-pro", GenParams { prompt: "x".into(), n: 1, ..Default::default() }).unwrap();
    let job = wait_done(&m, &job.id).await;
    assert_eq!(job.status, JobStatus::Failed);
    assert!(job.error.unwrap().contains("DataInspectionFailed"));
}

#[tokio::test]
async fn dashscope_image_succeeds() {
    let server = MockServer::start().await;
    files_mock(&server).await;
    Mock::given(method("POST"))
        .and(path("/dashscope/api/v1/services/aigc/multimodal-generation/generation"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"output": {"choices": [
            {"message": {"content": [{"image": format!("{}/files/a.png", server.uri())}]}}
        ]}})))
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let m = manager(&server, dir.path(), Arc::new(Store::open_in_memory().unwrap()));
    let job = m.submit("qwen-image-3.0-pro", GenParams { prompt: "x".into(), n: 1, ..Default::default() }).unwrap();
    let job = wait_done(&m, &job.id).await;
    assert_eq!(job.status, JobStatus::Succeeded, "{:?}", job.error);
}

/// 关掉应用再打开：有任务号的视频只继续查询，不会再次提交。
#[tokio::test]
async fn restart_resumes_polling_without_resubmitting() {
    let server = MockServer::start().await;
    files_mock(&server).await;
    Mock::given(method("POST"))
        .and(path("/ark/api/v3/contents/generations/tasks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "cgt-2"})))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ark/api/v3/contents/generations/tasks/cgt-2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "cgt-2", "status": "running"})))
        .up_to_n_times(3)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ark/api/v3/contents/generations/tasks/cgt-2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "succeeded", "content": {"video_url": format!("{}/files/v.mp4", server.uri())}
        })))
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("studio.db");

    // 第一次运行：拿到任务号后“关闭应用”。
    let id = {
        let store = Arc::new(Store::open(&db).unwrap());
        let m = manager(&server, dir.path(), store.clone());
        m.set_poll_interval(Some(Duration::from_secs(60)));
        let job = m.submit("doubao-seedance-2-0", GenParams { prompt: "x".into(), n: 1, ..Default::default() }).unwrap();
        for _ in 0..100 {
            if store.get(&job.id).unwrap().unwrap().task_id.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        m.shutdown();
        job.id
    };

    // 第二次运行。
    let store = Arc::new(Store::open(&db).unwrap());
    let m = manager(&server, dir.path(), store);
    assert_eq!(m.resume_unfinished().unwrap(), 1);
    let job = wait_done(&m, &id).await;
    assert_eq!(job.status, JobStatus::Succeeded, "{:?}", job.error);
    // expect(1) 在 server drop 时校验 POST 只发生一次。
}

#[tokio::test]
async fn missing_key_is_refused_up_front() {
    let dir = tempfile::tempdir().unwrap();
    let m = JobManager::new(
        Arc::new(Store::open_in_memory().unwrap()),
        Catalog::builtin(),
        dir.path().to_path_buf(),
        Arc::new(|_: &Job| {}),
    );
    let e = m.submit("qwen-image-3.0-pro", GenParams { prompt: "x".into(), n: 1, ..Default::default() }).unwrap_err();
    assert!(e.to_string().contains("密钥"));
}
