//! 对着真实运行的中转站跑一遍：cargo run -p studio-core --example relay_e2e -- <中转站地址> <sk-密钥> <保存目录>
//! 中转站可以接 mock_upstream.py，这样不需要任何真实厂商密钥。

use std::sync::Arc;
use std::time::Duration;

use studio_core::{relay, Catalog, Endpoint, Endpoints, GenParams, Job, JobManager, JobStatus, Store};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (base, key, dir) = (&args[1], &args[2], std::path::PathBuf::from(&args[3]));
    let cat = Catalog::builtin();
    let mut eps = Endpoints::new();
    for (name, r) in &cat.generators {
        eps.insert(name.clone(), Endpoint { base_url: format!("{base}{}", r.relay_path.as_deref().unwrap()), api_key: key.clone() });
    }
    let store = Arc::new(Store::open(&dir.join("studio.db")).unwrap());
    let m = JobManager::new(store.clone(), cat, dir.clone(), Arc::new(|j: &Job| {
        println!("  [{}] {:?} {}", &j.id[..8], j.status, j.progress.clone().unwrap_or_default());
    }));
    m.set_endpoints(eps);
    m.set_poll_interval(Some(Duration::from_millis(300)));

    let before = relay::balance(m.http(), base, key).await.unwrap();
    println!("余额（前）：{} 分", before.balance);

    let cases = [
        ("doubao-seedream-5-0-260128", "雪山湖泊日落", 2, true),
        ("doubao-seedance-2-0", "一只猫弹钢琴", 1, true),
        ("qwen-image-3.0-pro", "水墨山水", 1, true),
        ("doubao-seedream-4-5-251128", "refuse this", 1, false),
    ];
    let mut ok = true;
    for (model, prompt, n, expect_ok) in cases {
        println!("== {model}");
        let job = m.submit(model, GenParams { prompt: prompt.into(), n, ..Default::default() }).unwrap();
        let job = loop {
            let j = store.get(&job.id).unwrap().unwrap();
            if j.status.is_finished() && !m.is_running(&j.id) { break j; }
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        let pass = (job.status == JobStatus::Succeeded) == expect_ok;
        ok &= pass;
        println!("  => {} {:?} files={:?} error={:?}", if pass { "PASS" } else { "FAIL" }, job.status, job.files, job.error);
    }
    let after = relay::balance(m.http(), base, key).await.unwrap();
    println!("余额（后）：{} 分，花费 {} 分", after.balance, before.balance - after.balance);
    std::process::exit(if ok { 0 } else { 1 });
}
