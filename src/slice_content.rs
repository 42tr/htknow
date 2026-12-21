use std::{collections::HashMap, path::PathBuf};

use anyhow::Context;
use once_cell::sync::Lazy;
use tokio::sync::Mutex;

use crate::config;

/// 按 `file_id` 分片的写锁。
///
/// `upsert_many` 是「读整个 JSON → 合并 → 原子替换」的读-改-写：同一文件的两批切片并发写入时，
/// 后完成的一方会用自己读到的旧快照覆盖掉对方刚写的内容，切片正文就此丢失。
/// 用固定分片而不是按 file_id 建锁表，锁数量不随文件数增长。
const WRITE_SHARDS: usize = 64;

static WRITE_LOCKS: Lazy<Vec<Mutex<()>>> =
    Lazy::new(|| (0..WRITE_SHARDS).map(|_| Mutex::new(())).collect());

fn shard(file_id: i64) -> usize {
    (file_id.unsigned_abs() as usize) % WRITE_SHARDS
}

pub(crate) async fn lock(file_id: i64) -> tokio::sync::MutexGuard<'static, ()> {
    WRITE_LOCKS[shard(file_id)].lock().await
}

pub(crate) fn content_path(file_id: i64) -> PathBuf {
    PathBuf::from(&config::get().storage.slice_contents_path).join(format!("{}.json", file_id))
}

/// 一个源文件的全部切片正文。正文不再放入 SQLite，以减少 WAL 和主库体积。
pub async fn read_all(file_id: i64) -> anyhow::Result<HashMap<i64, String>> {
    let path = content_path(file_id);
    match tokio::fs::read(&path).await {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).with_context(|| format!("invalid slice content file {}", path.display()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
        Err(e) => Err(e).with_context(|| format!("failed to read slice content file {}", path.display())),
    }
}

pub async fn upsert_many(file_id: i64, rows: &[(i64, String)]) -> anyhow::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let _guard = lock(file_id).await;
    let mut contents = read_all(file_id).await?;
    for (id, content) in rows {
        contents.insert(*id, content.clone());
    }
    write_all_locked(file_id, &contents).await
}

pub async fn write_all(file_id: i64, contents: &HashMap<i64, String>) -> anyhow::Result<()> {
    let _guard = lock(file_id).await;
    write_all_locked(file_id, contents).await
}

/// 调用方必须已持有该 `file_id` 的分片锁。
async fn write_all_locked(file_id: i64, contents: &HashMap<i64, String>) -> anyhow::Result<()> {
    if contents.is_empty() {
        return delete_locked(file_id).await;
    }
    crate::content_store::StagedContent::new(content_path(file_id), &serde_json::to_vec(contents)?).await?.publish()
}

pub async fn delete(file_id: i64) -> anyhow::Result<()> {
    let _guard = lock(file_id).await;
    delete_locked(file_id).await
}

/// 调用方必须已持有该 `file_id` 的分片锁。
async fn delete_locked(file_id: i64) -> anyhow::Result<()> {
    crate::content_store::delete(content_path(file_id), "slice content").await
}
