mod common;
use std::{
    collections::BTreeSet, fs, sync::{Mutex, MutexGuard}, time::{Duration, Instant}
};

use axum::{Router, body::Bytes, http::StatusCode};
use common::*;
use futures::{StreamExt, stream};

#[derive(Debug, Clone)]
struct RequestResult {
    status: StatusCode,
    duration: Duration,
    is_read: bool,
    body: Bytes,
}

#[derive(Debug)]
struct ConcurrencyMetrics {
    total: usize,
    success: usize,
    failed: usize,
    mean_ms: f64,
    p50_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
    rps: f64,
    total_duration_ms: f64,
}

impl std::fmt::Display for ConcurrencyMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "total={} success={} failed={} rps={:.1} mean={:.1}ms p50={:.1}ms p95={:.1}ms p99={:.1}ms total_time={:.1}ms",
            self.total,
            self.success,
            self.failed,
            self.rps,
            self.mean_ms,
            self.p50_ms,
            self.p95_ms,
            self.p99_ms,
            self.total_duration_ms
        )
    }
}

/// 延迟门禁阈值。
///
/// 这些断言只在「安静机器 + release 构建」下才有意义：debug 构建没有优化，
/// 而且 `cargo test` 会把本文件里的四个压测用例并行跑，互相争抢 CPU 与 SQLite 写锁，
/// 原阈值必然偶发失败。因此 debug 下放宽 5 倍；需要严格把关时（CI 上跑 release）
/// 设 `HTKNOW_STRICT_PERF=1` 用原始阈值。成功率断言不受影响，任何构建下都生效。
fn threshold(ms: f64) -> f64 {
    if std::env::var("HTKNOW_STRICT_PERF").is_ok_and(|value| value == "1") {
        return ms;
    }
    if cfg!(debug_assertions) { ms * 5.0 } else { ms }
}

/// 压测用例之间的串行闸门。
///
/// 这四个用例共享同一个 app 和 SQLite 连接池，而 `cargo test` 默认在同一进程里多线程执行，
/// 于是「用例内部刻意制造的并发」会和「用例之间的互相排队」叠加，p95 完全变成噪声
/// （实测同一个用例能从 500ms 抖到 6s）。闸门只隔离用例之间，不影响单个用例内部的并发测量。
static PERF_GATE: Mutex<()> = Mutex::new(());

fn perf_gate() -> MutexGuard<'static, ()> {
    PERF_GATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 与接口响应里的 ID 对照，同时清理本用例的数据，避免下一个 admin 请求读到其它用例留下的库。
async fn cleanup_perf_kbs(user_id_prefix: &str) -> BTreeSet<i64> {
    sqlx::query_scalar("DELETE FROM knowledge_bases WHERE user_id LIKE ? RETURNING id")
        .bind(format!("{user_id_prefix}%"))
        .fetch_all(&get_pool().await)
        .await
        .unwrap()
        .into_iter()
        .collect()
}

async fn seed_kbs(app: &Router, user: &TestUser, count: usize) -> BTreeSet<i64> {
    let mut ids = BTreeSet::new();
    for _ in 0..count {
        let body = kb_create_body(&format!("Seed KB {}", next_seq()));
        let req = authed_json_request("POST", "/api/v1/knowledge/knowledge_base/", user, body);
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert!(ids.insert(response_json(res).await["id"].as_i64().unwrap()));
    }
    ids
}

/// 限制在途请求数。读取完整响应计入耗时，JSON 校验放在压测和清理之后。
async fn run_load(
    app: Router, count: usize, concurrency: usize, request: impl Fn(usize) -> Request<Body>,
) -> (Vec<RequestResult>, ConcurrencyMetrics) {
    let start = Instant::now();
    let results: Vec<_> = stream::iter(0..count)
        .map(|i| {
            let app = app.clone();
            let req = request(i);
            async move {
                let is_read = req.method() == "GET";
                let started = Instant::now();
                let res = app.oneshot(req).await.unwrap();
                let status = res.status();
                let body = res.into_body().collect().await.unwrap().to_bytes();
                RequestResult { status, duration: started.elapsed(), is_read, body }
            }
        })
        .buffer_unordered(concurrency)
        .collect()
        .await;
    let metrics = compute_metrics(&results, start.elapsed());
    (results, metrics)
}

fn check_responses(results: &[RequestResult], seed_ids: &BTreeSet<i64>, final_ids: &BTreeSet<i64>) {
    let mut created = seed_ids.clone();
    for result in results.iter().filter(|r| r.status.is_success()) {
        let body: Value = serde_json::from_slice(&result.body).expect("JSON response");
        if result.is_read {
            let items = body["items"].as_array().expect("list items");
            let ids: BTreeSet<_> = items.iter().map(|item| item["id"].as_i64().unwrap()).collect();
            assert_eq!(body["total"], items.len());
            assert_eq!(ids.len(), items.len(), "duplicate list entries");
            // 混合读写过程中可见的集合随提交变化，但不能丢掉种子数据或读到其它用例的记录。
            assert!(seed_ids.is_subset(&ids) && ids.is_subset(final_ids), "unexpected list IDs {ids:?}");
        } else {
            assert!(created.insert(body["id"].as_i64().expect("created KB id")), "duplicate create response");
        }
    }
    assert_eq!(&created, final_ids, "created IDs must match persisted records");
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p) as usize;
    sorted[idx]
}

fn compute_metrics(results: &[RequestResult], total_duration: Duration) -> ConcurrencyMetrics {
    let total = results.len();
    let success = results.iter().filter(|r| r.status.is_success()).count();
    let failed = total.saturating_sub(success);

    let mut durations: Vec<f64> = results.iter().map(|r| r.duration.as_secs_f64() * 1000.0).collect();
    durations.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let mean_ms = durations.iter().sum::<f64>() / total.max(1) as f64;
    let p50_ms = percentile(&durations, 0.5);
    let p95_ms = percentile(&durations, 0.95);
    let p99_ms = percentile(&durations, 0.99);
    let total_duration_ms = total_duration.as_secs_f64() * 1000.0;
    let rps = total as f64 / total_duration.as_secs_f64().max(f64::EPSILON);

    ConcurrencyMetrics { total, success, failed, mean_ms, p50_ms, p95_ms, p99_ms, rps, total_duration_ms }
}

fn kb_create_body(name: &str) -> Value {
    serde_json::json!({
        "name": name,
        "description": "perf test knowledge base",
        "kb_type": "analysis",
        "parent_id": null,
        "is_public": false
    })
}

#[tokio::test]
async fn concurrent_kb_list_read_perf() {
    let _gate = perf_gate();
    let app = app().await;
    let user = TestUser::new("perf-kb-list");

    let seed_ids = seed_kbs(&app, &user, 5).await;

    const REQUEST_COUNT: usize = 200;
    const CONCURRENCY: usize = 50;

    let (results, metrics) = run_load(app, REQUEST_COUNT, CONCURRENCY, |i| {
        let user = TestUser::new(&format!("perf-kb-list-user-{i}"));
        authed_empty_request("GET", "/api/v1/knowledge/knowledge_base/", &user)
    })
    .await;
    println!("concurrent_kb_list_read_perf ({} requests, concurrency={}): {}", REQUEST_COUNT, CONCURRENCY, metrics);

    let persisted = cleanup_perf_kbs(&user.id).await;
    assert_eq!(metrics.total, REQUEST_COUNT);
    check_responses(&results, &seed_ids, &persisted);
    assert_eq!(metrics.success, metrics.total, "all KB list requests should succeed");
    let limit = threshold(500.0);
    assert!(metrics.p95_ms < limit, "p95 latency should be below {limit:.0}ms, got {:.1}ms", metrics.p95_ms);
}

#[tokio::test]
async fn concurrent_kb_create_write_perf() {
    let _gate = perf_gate();
    let app = app().await;

    const REQUEST_COUNT: usize = 100;
    const CONCURRENCY: usize = 20;

    let (results, metrics) = run_load(app, REQUEST_COUNT, CONCURRENCY, |i| {
        let user = TestUser::new(&format!("perf-kb-create-user-{i}"));
        authed_json_request("POST", "/api/v1/knowledge/knowledge_base/", &user, kb_create_body(&format!("Perf KB {i}")))
    })
    .await;
    println!("concurrent_kb_create_write_perf ({} requests, concurrency={}): {}", REQUEST_COUNT, CONCURRENCY, metrics);
    let persisted = cleanup_perf_kbs("perf-kb-create-user-").await;
    assert_eq!(metrics.total, REQUEST_COUNT);
    check_responses(&results, &BTreeSet::new(), &persisted);

    assert_eq!(metrics.success, metrics.total, "all KB create requests should succeed");
    let limit = threshold(1000.0);
    assert!(metrics.p95_ms < limit, "p95 latency should be below {limit:.0}ms, got {:.1}ms", metrics.p95_ms);
}

#[tokio::test]
async fn concurrent_file_list_read_perf() {
    let _gate = perf_gate();
    let app = app().await;
    let pool = get_pool().await;
    let env = setup_env();
    let user = TestUser::new("perf-file-list");

    let kb_id = insert_kb(&pool, &user, "Perf File KB", "analysis", None, false).await;

    // Seed a few files so the file list endpoint has real work to do.
    let file_dir = tempfile::tempdir_in(&env.data_dir).unwrap();
    let mut seed_ids = BTreeSet::new();
    for _ in 0..5 {
        let path = file_dir.path().join(format!("perf-file-{}.txt", next_seq()));
        fs::write(&path, b"perf test content").unwrap();
        let id = insert_file(&pool, &user, "perf.txt", &path, Some(kb_id), vec!["perf".to_string()], false).await;
        assert!(seed_ids.insert(id));
    }

    const REQUEST_COUNT: usize = 150;
    const CONCURRENCY: usize = 30;

    let (results, metrics) = run_load(app, REQUEST_COUNT, CONCURRENCY, |i| {
        let user = TestUser::new(&format!("perf-file-list-user-{i}"));
        authed_empty_request("GET", "/api/v1/knowledge/files/", &user)
    })
    .await;
    println!("concurrent_file_list_read_perf ({} requests, concurrency={}): {}", REQUEST_COUNT, CONCURRENCY, metrics);

    let removed = sqlx::query("DELETE FROM files WHERE kb_id = ?").bind(kb_id).execute(&pool).await.unwrap();
    let persisted = cleanup_perf_kbs(&user.id).await;
    assert_eq!(persisted, BTreeSet::from([kb_id]));
    assert_eq!(removed.rows_affected() as usize, seed_ids.len());
    assert_eq!(metrics.total, REQUEST_COUNT);
    check_responses(&results, &seed_ids, &seed_ids);
    assert_eq!(metrics.success, metrics.total, "all file list requests should succeed");
    let limit = threshold(500.0);
    assert!(metrics.p95_ms < limit, "p95 latency should be below {limit:.0}ms, got {:.1}ms", metrics.p95_ms);
}

#[tokio::test]
async fn concurrent_mixed_read_write_perf() {
    let _gate = perf_gate();
    let app = app().await;
    let user = TestUser::new("perf-mixed");

    let seed_ids = seed_kbs(&app, &user, 3).await;

    const REQUEST_COUNT: usize = 200;
    const CONCURRENCY: usize = 40;
    // 70% read, 30% write.
    const READ_TENTHS: usize = 7;

    let (results, metrics) = run_load(app, REQUEST_COUNT, CONCURRENCY, |i| {
        let user = TestUser::new(&format!("perf-mixed-user-{i}"));
        if i % 10 < READ_TENTHS {
            authed_empty_request("GET", "/api/v1/knowledge/knowledge_base/", &user)
        } else {
            let body = kb_create_body(&format!("Mixed Perf KB {i}"));
            authed_json_request("POST", "/api/v1/knowledge/knowledge_base/", &user, body)
        }
    })
    .await;
    println!(
        "concurrent_mixed_read_write_perf ({} requests, concurrency={}, 70% read / 30% write): {}",
        REQUEST_COUNT, CONCURRENCY, metrics
    );
    let persisted = cleanup_perf_kbs("perf-mixed-").await;
    assert_eq!(metrics.total, REQUEST_COUNT);
    assert_eq!(results.iter().filter(|r| r.is_read).count(), REQUEST_COUNT * READ_TENTHS / 10);
    check_responses(&results, &seed_ids, &persisted);

    assert!(metrics.success >= metrics.total * 99 / 100, "success rate should be >= 99%");
    let limit = threshold(1000.0);
    assert!(metrics.p95_ms < limit, "p95 latency should be below {limit:.0}ms, got {:.1}ms", metrics.p95_ms);
}
