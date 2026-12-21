use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, anyhow};
use futures::StreamExt;
use log::{debug, info, warn};
use once_cell::sync::Lazy;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sqlx::{QueryBuilder, Sqlite, SqlitePool};
use tantivy::{Index, IndexReader, ReloadPolicy, schema::Schema};
use tokio::sync::Mutex;

use crate::config;

mod chinese_tokenizer;
pub mod embedding;
mod lancedb;
pub mod tantivy_engine;
pub mod wiki_index;
mod wiki_vector;

pub use lancedb::schedule_startup_index_maintenance;
pub use tantivy_engine::SearchResultItem;

const MAX_QUERY_TERMS_FOR_SYNONYM_LOOKUP: usize = 100;
const DEFAULT_REBUILD_BATCH_SIZE: i64 = 100;
static RERANK_HTTP_CLIENT: Lazy<Client> = Lazy::new(Client::new);

/// 为外部服务请求附加 `Authorization: Bearer <key>`；未配置或为空时原样返回。
pub(crate) fn with_api_key(builder: reqwest::RequestBuilder, key: Option<&str>) -> reqwest::RequestBuilder {
    match key.map(str::trim).filter(|key| !key.is_empty()) {
        Some(key) => builder.header("Authorization", format!("Bearer {key}")),
        None => builder,
    }
}

/// /v1/rerank 格式的请求体
#[derive(Debug, Serialize)]
struct RerankRequest {
    model: String,
    query: String,
    documents: Vec<String>,
}

/// /v1/rerank 格式的响应体
#[derive(Debug, Deserialize)]
struct RerankResponse {
    results: Vec<RerankResult>,
}

#[derive(Debug, Deserialize)]
struct RerankResult {
    index: usize,
    relevance_score: f32,
}

/// /rerank 格式的请求体
#[derive(Debug, Serialize)]
struct SimpleRerankRequest {
    query: String,
    texts: Vec<String>,
}

/// /rerank 格式的响应体（数组）
#[derive(Debug, Deserialize)]
struct SimpleRerankResult {
    index: usize,
    score: f32,
}

#[derive(Debug, sqlx::FromRow)]
struct SynonymRow {
    term: String,
    synonym: String,
    weight: f32,
    bidirectional: i64,
}

/// 同义词表 TTL 缓存：避免每次查询都扫库。变更会在 TTL 窗口内生效。
const SYNONYM_CACHE_TTL: Duration = Duration::from_secs(60);

struct SynonymCache {
    loaded_at: Instant,
    rows: Vec<SynonymRow>,
    /// row.term -> rows 下标
    by_term: HashMap<String, Vec<usize>>,
    /// row.synonym -> rows 下标
    by_synonym: HashMap<String, Vec<usize>>,
}

impl SynonymCache {
    fn build(rows: Vec<SynonymRow>) -> Self {
        let mut by_term: HashMap<String, Vec<usize>> = HashMap::new();
        let mut by_synonym: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, row) in rows.iter().enumerate() {
            by_term.entry(row.term.clone()).or_default().push(idx);
            by_synonym.entry(row.synonym.clone()).or_default().push(idx);
        }
        Self { loaded_at: Instant::now(), rows, by_term, by_synonym }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct LexiconRow {
    term: String,
    freq: Option<i64>,
    tag: Option<String>,
}

/// 切片在搜索索引中的一条投影。
///
/// 共享解析产物时，同一个切片（`id`，归属 `source_file_id`）会以每个引用该产物的文件
/// （`file_id`，含源文件本身）各写一份索引文档。所有「从 SQLite 重建索引」的路径都必须
/// 使用这一口径，否则复用文件的切片会从检索中消失。
#[derive(Debug, sqlx::FromRow)]
struct SliceProjectionRow {
    id: i64,
    source_file_id: i64,
    file_id: i64,
    kb_id: Option<i64>,
    is_image: i64,
    filename: String,
    path: String,
}

const SLICE_PROJECTION_COLUMNS: &str = "s.id, s.file_id AS source_file_id, COALESCE(ref.id, source.id) AS file_id, \
     COALESCE(ref.kb_id, source.kb_id) AS kb_id, s.is_image, \
     COALESCE(ref.filename, source.filename) AS filename, COALESCE(ref.path, source.path) AS path";

const SLICE_PROJECTION_JOINS: &str = "JOIN files source ON source.id = s.file_id \
     LEFT JOIN parse_artifacts pa ON pa.source_file_id = source.id \
     LEFT JOIN files ref ON ref.artifact_id = pa.id";

/// 有效投影总数（与索引文档数可直接比较）。
async fn count_slice_projections(pool: &SqlitePool) -> anyhow::Result<i64> {
    let sql = format!(
        "SELECT COUNT(*) FROM (SELECT DISTINCT s.id, COALESCE(ref.id, source.id) FROM slices s {SLICE_PROJECTION_JOINS})"
    );
    Ok(sqlx::query_scalar(&sql).fetch_one(pool).await?)
}

/// 按 (source_file_id, id) 键集分页读取一页切片的全部投影。
///
/// 先在子查询里对**切片**分页，再展开投影，保证同一切片的多份投影不会被 LIMIT 截断在两页之间。
async fn fetch_slice_projection_page(
    pool: &SqlitePool, after: (i64, i64), limit: i64,
) -> anyhow::Result<Vec<SliceProjectionRow>> {
    let sql = format!(
        "SELECT DISTINCT {SLICE_PROJECTION_COLUMNS} \
         FROM (SELECT id FROM slices WHERE (file_id, id) > (?, ?) ORDER BY file_id, id LIMIT ?) page \
         JOIN slices s ON s.id = page.id {SLICE_PROJECTION_JOINS} \
         ORDER BY s.file_id, s.id"
    );
    Ok(sqlx::query_as(&sql).bind(after.0).bind(after.1).bind(limit).fetch_all(pool).await?)
}

async fn fetch_slice_projections_by_ids(
    pool: &SqlitePool, slice_ids: &[i64],
) -> anyhow::Result<Vec<SliceProjectionRow>> {
    if slice_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut query_builder: QueryBuilder<'_, Sqlite> = QueryBuilder::new(format!(
        "SELECT DISTINCT {SLICE_PROJECTION_COLUMNS} FROM slices s {SLICE_PROJECTION_JOINS} WHERE s.id IN ("
    ));
    let mut separated = query_builder.separated(", ");
    for slice_id in slice_ids {
        separated.push_bind(slice_id);
    }
    separated.push_unseparated(") ORDER BY s.file_id, s.id");
    Ok(query_builder.build_query_as().fetch_all(pool).await?)
}

/// 切片正文按源文件整体存放；按源文件顺序遍历时只缓存当前文件，避免把整个语料库载入内存，
/// 也避免同一文件在多个批次里被反复读取、反序列化。
#[derive(Default)]
struct SliceContentCache {
    file_id: Option<i64>,
    contents: HashMap<i64, String>,
}

impl SliceContentCache {
    async fn get(&mut self, source_file_id: i64, slice_id: i64) -> anyhow::Result<String> {
        if self.file_id != Some(source_file_id) {
            self.contents = crate::slice_content::read_all(source_file_id).await?;
            self.file_id = Some(source_file_id);
        }
        Ok(self.contents.get(&slice_id).cloned().unwrap_or_default())
    }
}

#[derive(Debug, Clone)]
pub struct RebuildProgress {
    pub phase: String,
    pub total_docs: i64,
    pub processed_docs: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SummarySearchResultItem {
    pub file_id: i64,
    pub kb_id: Option<i64>,
    pub summary: String,
    pub score: f32,
}

/// 根据文件名后缀判断是否为图片文件。
pub fn is_image_file(filename: &str) -> bool {
    let lower = filename.to_lowercase();
    lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".png")
        || lower.ends_with(".gif")
        || lower.ends_with(".bmp")
        || lower.ends_with(".webp")
        || lower.ends_with(".tiff")
        || lower.ends_with(".tif")
        || lower.ends_with(".svg")
        || lower.ends_with(".ico")
        || lower.ends_with(".heic")
        || lower.ends_with(".heif")
}

/// 根据切片内容判断是否包含图片引用。
pub fn content_looks_like_image_reference(content: &str) -> bool {
    content.contains("![") && content.contains("](/api/v1/knowledge/files/")
}

#[derive(Clone)]
pub struct SearchEngine {
    wiki_index: Arc<wiki_index::WikiIndex>,
    schema: Schema,
    index_reader: IndexReader,
    index_write_lock: Arc<Mutex<()>>,
    index_writer: Arc<tantivy_engine::IndexWriterHandle>,
    rebuild_lock: Arc<Mutex<()>>,
    pool: Option<SqlitePool>,
    synonym_cache: Arc<tokio::sync::RwLock<Option<SynonymCache>>>,
    /// LanceDB 在本次启动时是否被新建或从损坏中恢复，true 表示需要从 SQLite 回填向量。
    lancedb_recreated: bool,
}

/// RRF（Reciprocal Rank Fusion）的平滑常数，取业界常用的 60。
const RRF_K: f32 = 60.0;

/// 用 RRF 融合多路召回结果。
///
/// BM25 与余弦相似度的分数量纲不可比：BM25 常见 5~40，而 `distance_to_score` 归一化后
/// 落在 (0, 1]。逐条取 max 会让**纯向量召回**的结果永远沉底，rerank 服务不可用时
/// 语义检索等于失效。RRF 只用名次不用分值，天然无量纲，也与 `merge_wiki_results`
/// 的 1/(1+rank) 口径一致；同时出现在多路里的文档会累加得分，得到应有的提升。
fn fuse_by_rrf(lists: Vec<Vec<SearchResultItem>>) -> Vec<SearchResultItem> {
    // 以 (切片 id, file_id) 为键：共享解析产物下同一切片会以多个文件的投影出现，只按 id 去重
    // 可能留下调用方无权访问的那份，后续权限过滤会把整条结果丢掉。
    let mut fused: HashMap<(i64, i64), (SearchResultItem, f32)> = HashMap::new();
    for list in lists {
        // 先过滤空内容再编号，保证名次是连续的。
        let candidates = list.into_iter().filter(|item| !item.content.trim().is_empty());
        for (rank, result) in candidates.enumerate() {
            let contribution = 1.0 / (RRF_K + rank as f32 + 1.0);
            fused.entry((result.id, result.file_id)).and_modify(|(_, score)| *score += contribution).or_insert((result, contribution));
        }
    }
    let mut merged: Vec<SearchResultItem> =
        fused.into_values().map(|(mut item, score)| { item.score = score; item }).collect();
    merged.sort_by(|a, b| b.score.total_cmp(&a.score));
    merged
}

impl SearchEngine {
    pub async fn init() -> Self {
        let t0 = Instant::now();
        let lancedb_recreated = lancedb::init().await.expect("init lancedb failed");
        info!("Search init substep: lancedb::init() took {}ms", t0.elapsed().as_millis());

        let t1 = Instant::now();
        let (schema, index) = tantivy_engine::init().unwrap();
        info!("Search init substep: tantivy_engine::init() took {}ms", t1.elapsed().as_millis());

        let t3 = Instant::now();
        let index_reader = build_reader(&index, "index");
        info!("Search init substep: build_reader(index) took {}ms", t3.elapsed().as_millis());

        let t5 = Instant::now();
        let index_writer = tantivy_engine::IndexWriterHandle::open(index, schema.clone(), "index".to_string())
            .await
            .expect("open tantivy index writer failed");
        info!("Search init substep: open index writer took {}ms", t5.elapsed().as_millis());

        let wiki_index = Arc::new(
            wiki_index::WikiIndex::open(&format!("{}_wiki", config::get().search.tantivy_index_path))
                .await
                .expect("open wiki index"),
        );
        Self {
            wiki_index,
            schema,
            index_reader,
            index_write_lock: Arc::new(Mutex::new(())),
            index_writer,
            rebuild_lock: Arc::new(Mutex::new(())),
            pool: None,
            synonym_cache: Arc::new(tokio::sync::RwLock::new(None)),
            lancedb_recreated,
        }
    }

    pub fn with_pool(mut self, pool: SqlitePool) -> Self {
        self.pool = Some(pool);
        self
    }

    /// 检查 SQLite 的切片数量与 LanceDB 有效文档数是否一致，不一致则增量补齐缺失的切片。
    /// 图片文件会重新调用图片 embedding 服务恢复 image_vector。
    pub async fn maybe_rebuild_lancedb_from_db(&self) -> anyhow::Result<()> {
        let Some(pool) = &self.pool else {
            return Err(anyhow!("search engine db pool not set"));
        };

        // 只统计仍有对应 file 的有效 slice；孤儿切片会在后续被清理出 LanceDB。
        let total_slices: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM slices s WHERE EXISTS (SELECT 1 FROM files f WHERE f.id = s.file_id)",
        )
        .fetch_one(pool)
        .await?;
        info!("Checking LanceDB document ids against {} valid SQLite slices...", total_slices);
        let t_load_ids = Instant::now();
        let mut unmatched_lancedb_ids = if self.lancedb_recreated {
            HashSet::new()
        } else {
            lancedb::load_existing_ids(total_slices as u64).await?
        };
        info!("LanceDB rebuild substep: load_existing_ids() took {}ms", t_load_ids.elapsed().as_millis());
        let lancedb_count = unmatched_lancedb_ids.len();

        if total_slices == 0 {
            if lancedb_count > 0 {
                warn!("SQLite has no valid slices but LanceDB has {} documents; clearing LanceDB", lancedb_count);
                lancedb::clear_all_documents().await?;
            }
            self.sync_lancedb_summaries_from_db().await?;
            return Ok(());
        }

        // 加载所有 slice id 并分离出孤儿切片，确保 LanceDB 不保留无效向量。
        // 按源文件排序，后续回填时同一文件的切片正文只需读取一次。
        let all_slice_rows: Vec<(i64, i64)> =
            sqlx::query_as("SELECT s.id, s.file_id FROM slices s ORDER BY s.file_id, s.id").fetch_all(pool).await?;
        let valid_file_ids: HashSet<i64> =
            sqlx::query_scalar("SELECT id FROM files").fetch_all(pool).await?.into_iter().collect();
        let mut sqlite_ids = Vec::with_capacity(all_slice_rows.len());
        let mut orphan_ids = Vec::new();
        for (slice_id, file_id) in all_slice_rows {
            if valid_file_ids.contains(&file_id) {
                sqlite_ids.push(slice_id);
            } else {
                orphan_ids.push(slice_id);
            }
        }

        let mut missing_ids = Vec::with_capacity(total_slices.saturating_sub(lancedb_count as i64).max(0) as usize);
        for id in sqlite_ids {
            if !unmatched_lancedb_ids.remove(&id) {
                missing_ids.push(id);
            }
        }
        // LanceDB 中多出的 id 包括：历史遗留向量、以及本次识别出的孤儿切片向量。
        let mut extra_ids: Vec<i64> = unmatched_lancedb_ids.into_iter().collect();
        extra_ids.sort_unstable();
        info!(
            "LanceDB comparison completed: sqlite_valid={} lancedb={} missing={} extra={} orphan={}",
            total_slices,
            lancedb_count,
            missing_ids.len(),
            extra_ids.len(),
            orphan_ids.len()
        );

        let cfg = config::get();
        let batch_size = cfg.search.lancedb_rebuild_batch_size.max(1);
        let rebuild_started_at = Instant::now();

        // 先把孤儿切片向量标记为删除，避免它们继续占用索引并干扰后续比较。
        let mut orphan_removed = 0usize;
        for id_batch in orphan_ids.chunks(batch_size) {
            lancedb::delete_by_slices_for_rebuild(id_batch).await?;
            orphan_removed += id_batch.len();
            info!(
                "LanceDB orphan cleanup progress: removed={}/{} total={}s",
                orphan_removed,
                orphan_ids.len(),
                rebuild_started_at.elapsed().as_secs()
            );
        }

        if missing_ids.is_empty() && extra_ids.is_empty() && orphan_ids.is_empty() {
            self.sync_lancedb_summaries_from_db().await?;
            return Ok(());
        }

        if self.lancedb_recreated {
            info!("LanceDB was recreated; rebuilding vectors from SQLite slices...");
        } else {
            warn!(
                "LanceDB differs from SQLite; restoring {} missing slices and removing {} extra slices...",
                missing_ids.len(),
                extra_ids.len()
            );
        }

        let cfg = config::get();
        let batch_size = cfg.search.lancedb_rebuild_batch_size.max(1);
        let rebuild_started_at = Instant::now();

        let mut removed = 0usize;
        for id_batch in extra_ids.chunks(batch_size) {
            lancedb::delete_by_slices_for_rebuild(id_batch).await?;
            removed += id_batch.len();
            info!(
                "LanceDB cleanup progress: removed={}/{} total={}s",
                removed,
                extra_ids.len(),
                rebuild_started_at.elapsed().as_secs()
            );
        }

        // 只为缺失切片所属的图片文件重建 image_embedding。
        let mut image_embeddings: HashMap<i64, Arc<Vec<f32>>> = HashMap::new();
        let mut attempted_image_embeddings = HashSet::new();
        let mut processed = 0usize;
        let mut content_cache = SliceContentCache::default();

        for id_batch in missing_ids.chunks(batch_size) {
            let t_fetch = Instant::now();
            let rows = fetch_slice_projections_by_ids(pool, id_batch).await?;
            info!(
                "LanceDB rebuild substep: fetch_slice_projections_by_ids(ids={}-{}) took {}ms",
                id_batch.first().copied().unwrap_or_default(),
                id_batch.last().copied().unwrap_or_default(),
                t_fetch.elapsed().as_millis()
            );
            // 一个切片可能对应多份投影（共享解析产物），按切片 id 去重后再核对是否全部读到。
            let loaded_slices = rows.iter().map(|row| row.id).collect::<HashSet<_>>().len();
            if loaded_slices != id_batch.len() {
                return Err(anyhow!(
                    "Failed to load all missing SQLite slices: requested={}, loaded={}, ids={}-{}",
                    id_batch.len(),
                    loaded_slices,
                    id_batch.first().copied().unwrap_or_default(),
                    id_batch.last().copied().unwrap_or_default()
                ));
            }
            let batch_first_id = id_batch.first().copied().unwrap_or_default();
            let batch_last_id = id_batch.last().copied().unwrap_or_default();
            let batch_started_at = Instant::now();

            for row in &rows {
                if embedding::image_embedding_enabled()
                    && attempted_image_embeddings.insert(row.file_id)
                    && is_image_file(&row.filename)
                {
                    match embedding::get_image_embedding_from_path(&row.path, Some(&row.filename)).await {
                        Ok(image_embedding) => {
                            image_embeddings.insert(row.file_id, Arc::new(image_embedding));
                        }
                        Err(err) => {
                            warn!(
                                "Failed to rebuild image embedding for file {} ({} at {}): {}",
                                row.file_id, row.filename, row.path, err
                            );
                        }
                    }
                }
            }

            let mut docs: Vec<lancedb::Document> = Vec::with_capacity(rows.len());
            for row in rows {
                let content = content_cache.get(row.source_file_id, row.id).await?;
                let mut doc = lancedb::Document::new(row.id, row.file_id, row.kb_id, content);
                let is_image = row.is_image != 0
                    || content_looks_like_image_reference(&doc.content)
                    || is_image_file(&row.filename);
                doc = doc.with_is_image(is_image);
                if let Some(image_embedding) = image_embeddings.get(&row.file_id) {
                    doc = doc.with_image_embedding(image_embedding.clone());
                }
                docs.push(doc);
            }
            let restored = docs.len();
            lancedb::write_documents_batch_for_rebuild(docs).await?;
            processed += restored;
            info!(
                "LanceDB rebuild progress: restored={}/{} ids={}-{} batch={}ms total={}s",
                processed,
                missing_ids.len(),
                batch_first_id,
                batch_last_id,
                batch_started_at.elapsed().as_millis(),
                rebuild_started_at.elapsed().as_secs()
            );
        }

        // 全部批次写完后只触发一次索引刷新。
        lancedb::schedule_optimize_after_rebuild();
        info!(
            "LanceDB reconciliation completed: restored={} removed={} elapsed={}s",
            processed,
            removed,
            rebuild_started_at.elapsed().as_secs()
        );
        self.sync_lancedb_summaries_from_db().await?;
        Ok(())
    }

    async fn sync_lancedb_summaries_from_db(&self) -> anyhow::Result<()> {
        let Some(pool) = &self.pool else {
            return Err(anyhow!("search engine db pool not set"));
        };

        #[derive(Debug, sqlx::FromRow)]
        struct SummaryRow {
            id: i64,
            kb_id: Option<i64>,
            summary: String,
        }

        let sqlite_rows: Vec<SummaryRow> = sqlx::query_as(
            "SELECT id, kb_id, summary FROM files \
             WHERE status = 1 AND summary IS NOT NULL AND trim(summary) != '' \
             ORDER BY id ASC",
        )
        .fetch_all(pool)
        .await?;
        let mut sqlite_by_file_id = HashMap::with_capacity(sqlite_rows.len());
        for row in sqlite_rows {
            let summary = row.summary.trim();
            if !summary.is_empty() {
                sqlite_by_file_id.insert(row.id, lancedb::SummaryDocument::new(row.id, row.kb_id, summary.to_string()));
            }
        }

        let existing_summaries = lancedb::load_existing_summaries(sqlite_by_file_id.len() as u64).await?;
        let mut existing_counts: HashMap<i64, usize> = HashMap::with_capacity(existing_summaries.len());
        let mut replace_file_ids: HashSet<i64> = HashSet::new();
        let mut delete_file_ids: HashSet<i64> = HashSet::new();

        for existing in existing_summaries {
            *existing_counts.entry(existing.file_id).or_insert(0) += 1;
            match sqlite_by_file_id.get(&existing.file_id) {
                Some(expected) if expected.kb_id == existing.kb_id && expected.summary == existing.summary.trim() => {}
                Some(_) => {
                    replace_file_ids.insert(existing.file_id);
                }
                None => {
                    delete_file_ids.insert(existing.file_id);
                }
            }
        }

        for (&file_id, &count) in &existing_counts {
            if count > 1 {
                if sqlite_by_file_id.contains_key(&file_id) {
                    replace_file_ids.insert(file_id);
                } else {
                    delete_file_ids.insert(file_id);
                }
            }
        }

        for &file_id in sqlite_by_file_id.keys() {
            if !existing_counts.contains_key(&file_id) {
                replace_file_ids.insert(file_id);
            }
        }

        for file_id in &replace_file_ids {
            delete_file_ids.remove(file_id);
        }

        if replace_file_ids.is_empty() && delete_file_ids.is_empty() {
            info!("LanceDB file summary vectors are consistent with SQLite: {} summaries", sqlite_by_file_id.len());
            return Ok(());
        }

        let cfg = config::get();
        let batch_size = cfg.search.lancedb_rebuild_batch_size.max(1);
        let started_at = Instant::now();
        let replace_docs: Vec<lancedb::SummaryDocument> =
            replace_file_ids.iter().filter_map(|id| sqlite_by_file_id.get(id).cloned()).collect();
        let mut replaced = 0usize;
        for docs in replace_docs.chunks(batch_size) {
            lancedb::replace_summaries_batch_for_rebuild(docs.to_vec()).await?;
            replaced += docs.len();
        }

        let delete_ids: Vec<i64> = delete_file_ids.into_iter().collect();
        let mut deleted = 0usize;
        for ids in delete_ids.chunks(batch_size) {
            lancedb::delete_summaries_by_files_for_rebuild(ids).await?;
            deleted += ids.len();
        }

        lancedb::schedule_optimize_after_rebuild();
        info!(
            "LanceDB file summary vectors synced from SQLite: total={} replaced={} deleted={} elapsed={}s",
            sqlite_by_file_id.len(),
            replaced,
            deleted,
            started_at.elapsed().as_secs()
        );
        Ok(())
    }

    /// 检查 SQLite 切片数量与 Tantivy 默认索引文档数是否一致，不一致则从 SQLite 重建默认索引。
    /// 用于 schema 变更（新增 is_image 字段）或索引损坏后的自动恢复。
    pub async fn maybe_rebuild_tantivy_from_db(&self) -> anyhow::Result<()> {
        let Some(pool) = &self.pool else {
            return Err(anyhow!("search engine db pool not set"));
        };

        // 按投影口径计数：共享解析产物下一个切片对应多份索引文档，只数切片会永远对不上。
        let total_projections = count_slice_projections(pool).await?;
        let index_docs = self.index_reader.searcher().num_docs() as i64;
        if total_projections == index_docs {
            info!("Tantivy default index is consistent with SQLite: {} valid docs", total_projections);
            return Ok(());
        }

        info!(
            "Tantivy default index mismatch: sqlite_projections={} index_docs={}, rebuilding...",
            total_projections, index_docs
        );

        let cfg = config::get();
        let batch_size = i64::try_from(cfg.search.tantivy_rebuild_batch_size)
            .ok()
            .filter(|value| *value > 0)
            .unwrap_or(DEFAULT_REBUILD_BATCH_SIZE);

        let _guard = self.index_write_lock.lock().await;
        // 整体清空再写回，孤儿文档也一并清掉，避免下次启动再次判定不一致。
        self.index_writer.delete_all().await?;

        let mut content_cache = SliceContentCache::default();
        let mut after = (0_i64, 0_i64);
        let mut written = 0_usize;
        loop {
            let rows = fetch_slice_projection_page(pool, after, batch_size).await?;
            let Some(last) = rows.last() else {
                break;
            };
            after = (last.source_file_id, last.id);
            let mut docs = Vec::with_capacity(rows.len());
            for row in rows {
                let content = content_cache.get(row.source_file_id, row.id).await?;
                let is_image = row.is_image != 0 || content_looks_like_image_reference(&content);
                docs.push(tantivy_engine::Document::new(row.id, row.file_id, row.kb_id, content).with_is_image(is_image));
            }
            written += docs.len();
            self.index_writer.write_batch(docs).await?;
        }
        reload_reader(&self.index_reader, "index")?;

        info!("Tantivy default index rebuilt from SQLite: {} docs", written);
        Ok(())
    }

    pub async fn reload_lexicon(&self) -> anyhow::Result<usize> {
        let Some(pool) = &self.pool else {
            return Ok(0);
        };

        let rows: Vec<LexiconRow> =
            sqlx::query_as("SELECT term, freq, tag FROM search_lexicon WHERE enabled = 1 ORDER BY id")
                .fetch_all(pool)
                .await?;

        let entries: Vec<chinese_tokenizer::LexiconEntry> = rows
            .into_iter()
            .map(|row| chinese_tokenizer::LexiconEntry {
                term: row.term,
                freq: row.freq.and_then(|value| usize::try_from(value).ok()).filter(|value| *value > 0),
                tag: row.tag,
            })
            .collect();

        chinese_tokenizer::reload_custom_words(&entries)
    }

    pub async fn rebuild_tantivy_indexes<F, Fut>(&self, job_tag: &str, mut on_progress: F) -> anyhow::Result<()>
    where
        F: FnMut(RebuildProgress) -> Fut + Send,
        Fut: std::future::Future<Output = ()> + Send,
    {
        let Some(pool) = &self.pool else {
            return Err(anyhow!("search engine db pool not set"));
        };
        let _rebuild_guard = self.rebuild_lock.lock().await;

        // 在读取数据库快照之前开始记录增量写操作；换目录后回放，重建窗口内的写入/删除不会丢失。
        self.index_writer.start_journal();
        let result = self.rebuild_tantivy_indexes_inner(pool, job_tag, &mut on_progress).await;
        // 无论成功与否都停止记录；失败时旧索引仍在使用且已收到全部写入，丢弃即可。
        let journal = self.index_writer.take_journal();
        if result.is_err() && !journal.is_empty() {
            debug!("Discarding {} journaled tantivy ops after failed rebuild", journal.len());
        }
        result?;
        self.wiki_index.rebuild(pool).await
    }

    async fn rebuild_tantivy_indexes_inner<F, Fut>(
        &self, pool: &SqlitePool, job_tag: &str, on_progress: &mut F,
    ) -> anyhow::Result<()>
    where
        F: FnMut(RebuildProgress) -> Fut + Send,
        Fut: std::future::Future<Output = ()> + Send,
    {
        let total_docs = count_slice_projections(pool).await?;
        let mut processed_docs = 0_i64;
        on_progress(RebuildProgress { phase: "prepare".to_string(), total_docs, processed_docs }).await;

        let cfg = config::get();
        let rebuild_batch_size = i64::try_from(cfg.search.tantivy_rebuild_batch_size)
            .ok()
            .filter(|value| *value > 0)
            .unwrap_or(DEFAULT_REBUILD_BATCH_SIZE);
        let tag = sanitize_job_tag(job_tag);
        let slice_live_path = cfg.search.tantivy_index_path.clone();
        let slice_temp_path = format!("{}.rebuild.{}", slice_live_path, tag);
        let slice_backup_path = format!("{}.backup.{}", slice_live_path, tag);

        cleanup_dir_if_exists(&slice_temp_path)?;
        cleanup_dir_if_exists(&slice_backup_path)?;

        let rebuild_result: anyhow::Result<()> = async {
            let (slice_schema, slice_temp_index) = tantivy_engine::init_with_path(&slice_temp_path)
                .with_context(|| format!("init temp slice index failed: {}", slice_temp_path))?;
            let mut slice_writer = tantivy_engine::create_rebuild_writer(&slice_temp_index, "rebuild_slice")
                .await
                .context("create temp slice writer failed")?;
            let mut total_slice_docs = 0_usize;

            on_progress(RebuildProgress { phase: "build_slice".to_string(), total_docs, processed_docs }).await;
            let mut content_cache = SliceContentCache::default();
            let mut after = (0_i64, 0_i64);
            loop {
                let rows = fetch_slice_projection_page(pool, after, rebuild_batch_size).await?;
                let Some(last) = rows.last() else {
                    break;
                };
                after = (last.source_file_id, last.id);
                let batch_size = rows.len() as i64;
                let mut docs = Vec::with_capacity(rows.len());
                for row in rows {
                    let content = content_cache.get(row.source_file_id, row.id).await?;
                    let is_image = row.is_image != 0 || content_looks_like_image_reference(&content);
                    docs.push(
                        tantivy_engine::Document::new(row.id, row.file_id, row.kb_id, content).with_is_image(is_image),
                    );
                }
                total_slice_docs += tantivy_engine::add_documents(&mut slice_writer, &slice_schema, docs)?;
                processed_docs += batch_size;
                on_progress(RebuildProgress { phase: "build_slice".to_string(), total_docs, processed_docs }).await;
            }
            tantivy_engine::commit_writer(&mut slice_writer, "rebuild_slice", total_slice_docs)
                .context("commit temp slice writer failed")?;

            drop(slice_writer);

            drop(slice_temp_index);

            let _slice_write_guard = self.index_write_lock.lock().await;
            on_progress(RebuildProgress { phase: "swap".to_string(), total_docs, processed_docs }).await;

            // 先让常驻 writer 等完后台 merge 并释放，防止它在换目录后继续往该路径写 meta.json。
            let swapped = match self.index_writer.release().await {
                Ok(()) => swap_index_dir(&slice_live_path, &slice_temp_path, &slice_backup_path),
                Err(err) => Err(err),
            };
            if let Err(err) = swapped {
                // swap_index_dir 失败时已把旧目录还原，重新挂回旧索引。
                if let Ok(index) = tantivy_engine::open_existing(&slice_live_path) {
                    if let Err(reopen_err) = self.index_writer.reopen(index).await {
                        log::error!("Failed to reopen tantivy writer on original index: {reopen_err:#}");
                    }
                }
                return Err(err.context("swap slice index failed"));
            }

            // 常驻 writer 仍持有旧索引的 segment 列表，必须切到新目录，否则下一次 commit 会把
            // 旧 segment 写进新目录的 meta.json 并损坏索引。随后回放重建窗口内的增量写操作。
            let switched: anyhow::Result<()> = async {
                let new_index = tantivy_engine::open_existing(&slice_live_path).context("open rebuilt slice index")?;
                self.index_writer.reopen(new_index).await?;
                let journal = self.index_writer.take_journal();
                if !journal.is_empty() {
                    info!("Replaying {} tantivy ops journaled during rebuild", journal.len());
                }
                self.index_writer.replay(journal).await?;
                reload_reader(&self.index_reader, "index")?;
                Ok(())
            }
            .await;
            if let Err(err) = switched {
                // 回滚到旧索引。旧索引在重建期间一直接收写入，无需回放。
                let _ = restore_backup_dir(&slice_live_path, &slice_backup_path);
                match tantivy_engine::open_existing(&slice_live_path) {
                    Ok(index) => {
                        if let Err(reopen_err) = self.index_writer.reopen(index).await {
                            log::error!("Failed to reopen tantivy writer on restored index: {reopen_err:#}");
                        }
                    }
                    Err(open_err) => log::error!("Failed to open restored tantivy index: {open_err:#}"),
                }
                let _ = reload_reader(&self.index_reader, "index");
                return Err(err).context("switch to rebuilt slice index failed");
            }
            cleanup_dir_if_exists(&slice_backup_path)?;
            processed_docs = total_docs;
            on_progress(RebuildProgress { phase: "completed".to_string(), total_docs, processed_docs }).await;
            Ok(())
        }
        .await;

        if rebuild_result.is_err() {
            // 清理临时重建目录（重建过程中的中间产物）
            let _ = cleanup_dir_if_exists(&slice_temp_path);
            // 保留 backup 目录不删除——如果 swap 后 reload 失败且 restore 也失败，
            // backup 是恢复到上一次可用索引的唯一手段。
            // 这些 backup 会在下次成功重建后被覆盖，或通过手动清理。
        }

        rebuild_result
    }

    pub async fn write(
        &self, doc: tantivy_engine::Document, image_embedding: Option<Arc<Vec<f32>>>,
    ) -> anyhow::Result<()> {
        self.append_slices(vec![doc], vec![image_embedding], true).await
    }

    /// 批量写入切片到默认索引与 LanceDB。
    ///
    /// 注意：写入后不会自动 reload reader，调用方需在完成全部写入后调用 [`reload_readers`]，
    /// 避免批量处理时每次写入都重建 reader。
    pub async fn write_batch(
        &self, docs: Vec<tantivy_engine::Document>, image_embeddings: Vec<Option<Arc<Vec<f32>>>>,
    ) -> anyhow::Result<()> {
        self.append_slices(docs, image_embeddings, false).await
    }

    async fn append_slices(
        &self, docs: Vec<tantivy_engine::Document>, image_embeddings: Vec<Option<Arc<Vec<f32>>>>, reload: bool,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(docs.len() == image_embeddings.len(), "Expected one image embedding slot per slice");
        if docs.is_empty() {
            return Ok(());
        }

        {
            let _guard = self.index_write_lock.lock().await;
            self.index_writer.write_batch(docs.clone()).await?;
            if reload {
                reload_reader(&self.index_reader, "index")?;
            }
        }

        let lancedb_docs: Vec<lancedb::Document> = docs
            .into_iter()
            .zip(image_embeddings)
            .map(|(doc, image_embedding)| {
                let mut lancedb_doc = lancedb::Document::new(doc.id, doc.file_id, doc.kb_id, doc.content);
                lancedb_doc = lancedb_doc.with_is_image(doc.is_image);
                if let Some(embedding) = image_embedding {
                    lancedb_doc = lancedb_doc.with_image_embedding(embedding);
                }
                lancedb_doc
            })
            .collect();

        lancedb::write_documents_batch(lancedb_docs).await
    }

    pub async fn write_summary(&self, file_id: i64, kb_id: Option<i64>, summary: String) -> anyhow::Result<()> {
        lancedb::write_summary(lancedb::SummaryDocument::new(file_id, kb_id, summary)).await
    }

    pub async fn delete_summary_by_file(&self, file_id: i64) -> anyhow::Result<()> {
        lancedb::delete_summary_by_file(file_id).await
    }

    /// 更新指定切片在默认索引与 LanceDB 中的内容。
    ///
    /// 内部会先删除旧 slice 文档/向量，再写入新内容，并 reload 默认索引 reader。
    /// LanceDB 采用软删除，旧向量记录会被标记为 `is_deleted=true`，查询时不可见。
    pub async fn update_slices(
        &self, file_id: i64, kb_id: Option<i64>, updates: Vec<(i64, String)>,
    ) -> anyhow::Result<()> {
        if updates.is_empty() {
            return Ok(());
        }

        let slice_ids: Vec<i64> = updates.iter().map(|(id, _)| *id).collect();
        // 按切片 ID 删除会清除全部投影。与重建保持一致，恢复所有引用该源文件的文档。
        let refs: Vec<(i64, Option<i64>)> = if let Some(pool) = &self.pool {
            sqlx::query_as(
                "SELECT DISTINCT f.id, f.kb_id FROM files f JOIN parse_artifacts a ON f.artifact_id = a.id
                 WHERE a.source_file_id = ? AND f.id <> ?",
            )
            .bind(file_id)
            .bind(file_id)
            .fetch_all(pool)
            .await?
        } else {
            Vec::new()
        };
        let mut docs = Vec::with_capacity(updates.len() * (1 + refs.len()));
        for (id, content) in updates {
            let is_image = content_looks_like_image_reference(&content);
            for &(target, kb) in &refs {
                docs.push(tantivy_engine::Document::new(id, target, kb, content.clone()).with_is_image(is_image));
            }
            docs.push(tantivy_engine::Document::new(id, file_id, kb_id, content).with_is_image(is_image));
        }

        // 1. 默认索引：删除旧 slice 文档并写入新文档，随后 reload reader
        {
            let _guard = self.index_write_lock.lock().await;
            self.index_writer.delete_by_field("id", &slice_ids).await?;
            self.index_writer.write_batch(docs.clone()).await?;
            reload_reader(&self.index_reader, "index")?;
        }

        // 2. LanceDB：软删除旧向量并写入新向量（LanceDB 会自动为 content 生成 embedding）
        lancedb::delete_by_slices(&slice_ids).await?;
        let lancedb_docs: Vec<lancedb::Document> = docs
            .into_iter()
            .map(|doc| lancedb::Document::new(doc.id, doc.file_id, doc.kb_id, doc.content).with_is_image(doc.is_image))
            .collect();
        lancedb::write_documents_batch(lancedb_docs).await?;

        Ok(())
    }

    pub fn reload_readers(&self) -> anyhow::Result<()> {
        reload_reader(&self.index_reader, "index")?;
        Ok(())
    }

    pub async fn delete(&self, file_id: Option<i64>, kb_id: Option<i64>) -> anyhow::Result<()> {
        let file_buf = file_id.map(|id| [id]);
        let kb_buf = kb_id.map(|id| [id]);
        self.delete_batch(file_buf.as_ref().map(|ids| &ids[..]), kb_buf.as_ref().map(|ids| &ids[..])).await
    }

    pub async fn delete_batch(&self, file_ids: Option<&[i64]>, kb_ids: Option<&[i64]>) -> anyhow::Result<()> {
        let overall_start = Instant::now();
        if let Some(file_ids) = file_ids.filter(|ids| !ids.is_empty()) {
            let tantivy_delete = async {
                let lock_wait_start = Instant::now();
                {
                    let _guard = self.index_write_lock.lock().await;
                    let locked_at = Instant::now();
                    debug!(
                        "search_delete file_count={} tantivy_lock_wait_ms={}",
                        file_ids.len(),
                        lock_wait_start.elapsed().as_millis()
                    );
                    self.index_writer.delete_by_field("file_id", file_ids).await?;
                    debug!(
                        "search_delete file_count={} tantivy_inner_ms={}",
                        file_ids.len(),
                        locked_at.elapsed().as_millis()
                    );
                }
                reload_reader(&self.index_reader, "index")?;
                debug!(
                    "search_delete file_count={} tantivy {}ms",
                    file_ids.len(),
                    lock_wait_start.elapsed().as_millis()
                );
                anyhow::Ok(())
            };

            let lancedb_delete = async {
                let step_start = Instant::now();
                if file_ids.len() == 1 {
                    lancedb::delete_by_file(file_ids[0]).await?;
                } else {
                    lancedb::delete_by_files(file_ids).await?;
                }
                lancedb::delete_summaries_by_files(file_ids).await?;
                debug!("search_delete file_count={} lancedb {}ms", file_ids.len(), step_start.elapsed().as_millis());
                anyhow::Ok(())
            };

            let (tantivy_result, lancedb_result) = tokio::join!(tantivy_delete, lancedb_delete);
            tantivy_result?;
            lancedb_result?;
        }
        if let Some(kb_ids) = kb_ids.filter(|ids| !ids.is_empty()) {
            let tantivy_delete = async {
                let lock_wait_start = Instant::now();
                {
                    let _guard = self.index_write_lock.lock().await;
                    let locked_at = Instant::now();
                    debug!(
                        "search_delete kb_count={} tantivy_lock_wait_ms={}",
                        kb_ids.len(),
                        lock_wait_start.elapsed().as_millis()
                    );
                    self.index_writer.delete_by_field("kb_id", kb_ids).await?;
                    debug!(
                        "search_delete kb_count={} tantivy_inner_ms={}",
                        kb_ids.len(),
                        locked_at.elapsed().as_millis()
                    );
                }
                reload_reader(&self.index_reader, "index")?;
                debug!("search_delete kb_count={} tantivy {}ms", kb_ids.len(), lock_wait_start.elapsed().as_millis());
                anyhow::Ok(())
            };

            let lancedb_delete = async {
                let step_start = Instant::now();
                if kb_ids.len() == 1 {
                    lancedb::delete_by_kb(kb_ids[0]).await?;
                } else {
                    lancedb::delete_by_kbs(kb_ids).await?;
                }
                lancedb::delete_summaries_by_kbs(kb_ids).await?;
                debug!("search_delete kb_count={} lancedb {}ms", kb_ids.len(), step_start.elapsed().as_millis());
                anyhow::Ok(())
            };

            let (tantivy_result, lancedb_result) = tokio::join!(tantivy_delete, lancedb_delete);
            tantivy_result?;
            lancedb_result?;
        }
        debug!(
            "search_delete total {}ms file_count={:?} kb_count={:?}",
            overall_start.elapsed().as_millis(),
            file_ids.map(|ids| ids.len()),
            kb_ids.map(|ids| ids.len())
        );
        Ok(())
    }

    pub async fn search(
        &self, query: &str, file_ids: Option<&Vec<i64>>, kb_ids: Option<&Vec<i64>>,
    ) -> anyhow::Result<Vec<SearchResultItem>> {
        self.search_with_embedding(query, file_ids, kb_ids, None).await
    }

    pub async fn search_with_embedding(
        &self, query: &str, file_ids: Option<&Vec<i64>>, kb_ids: Option<&Vec<i64>>, query_embedding: Option<Vec<f32>>,
    ) -> anyhow::Result<Vec<SearchResultItem>> {
        let candidates = self.search_candidates(query, file_ids, kb_ids, query_embedding).await?;
        if candidates.is_empty() {
            return Ok(candidates);
        }
        let mut results = self.rerank(query, candidates).await;
        results.truncate(config::get().search.limit.max(1));
        Ok(results)
    }

    async fn search_candidates(
        &self, query: &str, file_ids: Option<&Vec<i64>>, kb_ids: Option<&Vec<i64>>, query_embedding: Option<Vec<f32>>,
    ) -> anyhow::Result<Vec<SearchResultItem>> {
        let total_start = Instant::now();
        debug!("Searching for query: {}", query);

        let synonym_start = Instant::now();
        let synonym_map = match self.load_query_synonyms(query).await {
            Ok(map) => map,
            Err(e) => {
                warn!("Failed to load query synonyms for '{}': {}", query, e);
                HashMap::new()
            }
        };
        debug!(
            "Search synonym lookup {}ms count={}",
            synonym_start.elapsed().as_millis(),
            synonym_map.values().map(Vec::len).sum::<usize>()
        );

        let index_reader = self.index_reader.clone();
        let schema = self.schema.clone();
        let tantivy_query = query.to_string();
        let tantivy_file_ids = file_ids.cloned();
        let tantivy_kb_ids = kb_ids.cloned();
        let tantivy_synonym_map = synonym_map.clone();
        let tantivy_started = Instant::now();
        let tantivy_task = tokio::task::spawn_blocking(move || {
            let synonym_ref = if tantivy_synonym_map.is_empty() { None } else { Some(&tantivy_synonym_map) };
            let results = tantivy_engine::search_sync(
                &index_reader,
                &schema,
                &tantivy_query,
                tantivy_file_ids.as_ref(),
                tantivy_kb_ids.as_ref(),
                None,
                synonym_ref,
            )?;
            debug!("Tantivy branch total {}ms", tantivy_started.elapsed().as_millis());
            anyhow::Ok(results)
        });

        let lancedb_started = Instant::now();
        let lancedb_result = match query_embedding.as_deref() {
            Some(vector) => lancedb::search_with_vector(query, file_ids, kb_ids, vector).await,
            None => lancedb::search(query, file_ids, kb_ids).await,
        };
        debug!("LanceDB branch total {}ms", lancedb_started.elapsed().as_millis());
        let tantivy_result = tantivy_task.await.map_err(|err| anyhow!("Tantivy search task failed: {}", err))?;

        // 使用 tantivy 搜索
        let tantivy_results = tantivy_result?;
        debug!("Tantivy results count: {}", tantivy_results.len());

        // 使用 lancedb 搜索
        let lancedb_results = match lancedb_result {
            Ok(results) => {
                debug!("LanceDB results count: {}", results.len());
                results
            }
            Err(err) => {
                warn!("Vector search failed for query {:?}, falling back to Tantivy-only results: {}", query, err);
                Vec::new()
            }
        };

        // 融合两路召回（去掉空内容），分数统一为 RRF 名次分。
        let merged_results = fuse_by_rrf(vec![tantivy_results, lancedb_results]);

        info!("Merged results count: {}", merged_results.len());

        // 如果结果为空，直接返回
        if merged_results.is_empty() {
            return Ok(merged_results);
        }

        debug!("Search candidates total {}ms", total_start.elapsed().as_millis());
        Ok(merged_results)
    }

    pub async fn search_summary(
        &self, query: &str, file_ids: Option<&Vec<i64>>, kb_ids: Option<&Vec<i64>>,
    ) -> anyhow::Result<Vec<SummarySearchResultItem>> {
        let total_start = Instant::now();
        let vector_results = lancedb::search_summary(query, file_ids, kb_ids).await?;
        debug!("Summary vector search returned {} candidates", vector_results.len());
        if vector_results.is_empty() {
            return Ok(vector_results);
        }

        let mut final_results = self.rerank_summaries(query, vector_results).await;
        let limit = config::get().search.limit.max(1);
        if final_results.len() > limit {
            final_results.truncate(limit);
        }

        debug!("Summary search total {}ms", total_start.elapsed().as_millis());
        Ok(final_results)
    }

    pub async fn search_image_by_text(
        &self, query: &str, file_ids: Option<&Vec<i64>>, kb_ids: Option<&Vec<i64>>,
    ) -> anyhow::Result<Vec<SearchResultItem>> {
        let total_start = Instant::now();
        debug!("Searching images by text for query: {}", query);

        let synonym_start = Instant::now();
        let synonym_map = match self.load_query_synonyms(query).await {
            Ok(map) => map,
            Err(e) => {
                warn!("Failed to load query synonyms for '{}': {}", query, e);
                HashMap::new()
            }
        };
        debug!(
            "Image-by-text synonym lookup {}ms count={}",
            synonym_start.elapsed().as_millis(),
            synonym_map.values().map(Vec::len).sum::<usize>()
        );

        let index_reader = self.index_reader.clone();
        let schema = self.schema.clone();
        let tantivy_query = query.to_string();
        let tantivy_file_ids = file_ids.cloned();
        let tantivy_kb_ids = kb_ids.cloned();
        let tantivy_synonym_map = synonym_map.clone();
        let tantivy_started = Instant::now();
        let tantivy_task = tokio::task::spawn_blocking(move || {
            let synonym_ref = if tantivy_synonym_map.is_empty() { None } else { Some(&tantivy_synonym_map) };
            let results = tantivy_engine::search_sync(
                &index_reader,
                &schema,
                &tantivy_query,
                tantivy_file_ids.as_ref(),
                tantivy_kb_ids.as_ref(),
                Some(true),
                synonym_ref,
            )?;
            debug!("Tantivy image-by-text branch total {}ms", tantivy_started.elapsed().as_millis());
            anyhow::Ok(results)
        });

        let lancedb_started = Instant::now();
        let lancedb_result = lancedb::search_image_by_text(query, file_ids, kb_ids).await;
        debug!("LanceDB image-by-text branch total {}ms", lancedb_started.elapsed().as_millis());
        let tantivy_result =
            tantivy_task.await.map_err(|err| anyhow!("Tantivy image-by-text search task failed: {}", err))?;

        let tantivy_results = tantivy_result?;
        debug!("Tantivy image-by-text results count: {}", tantivy_results.len());

        let lancedb_results = match lancedb_result {
            Ok(results) => {
                debug!("LanceDB image-by-text results count: {}", results.len());
                results
            }
            Err(err) => {
                warn!(
                    "Vector image-by-text search failed for query {:?}, falling back to Tantivy-only: {}",
                    query, err
                );
                Vec::new()
            }
        };

        let merged_results = fuse_by_rrf(vec![tantivy_results, lancedb_results]);
        info!("Image-by-text merged results count: {}", merged_results.len());

        if merged_results.is_empty() {
            return Ok(merged_results);
        }

        let mut final_results = self.rerank(query, merged_results).await;
        let limit = config::get().search.limit.max(1);
        if final_results.len() > limit {
            final_results.truncate(limit);
        }

        debug!("Image-by-text search total {}ms", total_start.elapsed().as_millis());
        Ok(final_results)
    }

    pub async fn search_image(
        &self, image_embedding: Vec<f32>, file_ids: Option<&Vec<i64>>, kb_ids: Option<&Vec<i64>>,
    ) -> anyhow::Result<Vec<SearchResultItem>> {
        lancedb::search_image(image_embedding, file_ids, kb_ids).await
    }

    /// 计算每个结果（按输入顺序对齐）的 rerank 分数。
    /// 仅借用 results，失败时不消耗它，使调用方可零拷贝回退。
    async fn compute_rerank_scores(
        &self, query: &str, results: &[SearchResultItem],
    ) -> anyhow::Result<Vec<Option<f32>>> {
        let documents: Vec<String> = results.iter().map(|result| result.content.clone()).collect();
        self.compute_rerank_scores_for_texts(query, &documents).await
    }

    pub(crate) async fn compute_rerank_scores_for_texts(
        &self, query: &str, source_documents: &[String],
    ) -> anyhow::Result<Vec<Option<f32>>> {
        let cfg = config::get();
        // 提取所有文档内容用于重排序，并做去重（按内容借用，去重映射只需单次 clone 进 documents）
        let mut documents: Vec<String> = Vec::new();
        let mut document_index_map: Vec<usize> = Vec::with_capacity(source_documents.len());
        let mut document_index_by_content: HashMap<&str, usize> = HashMap::new();
        for document in source_documents.iter() {
            if let Some(&idx) = document_index_by_content.get(document.as_str()) {
                document_index_map.push(idx);
                continue;
            }
            let idx = documents.len();
            documents.push(document.clone());
            document_index_by_content.insert(document.as_str(), idx);
            document_index_map.push(idx);
        }
        if documents.is_empty() {
            return Ok(Vec::new());
        }

        // 根据 URL 后缀判断使用哪种 rerank 接口格式
        let rerank_url = Some(config::get().services.rerank_url.clone())
            .filter(|url| !url.trim().is_empty())
            .ok_or_else(|| anyhow!("services.rerank_url is not configured"))?;
        let use_v1_format = rerank_url.ends_with("/v1/rerank");

        // 调用 BGE-Rerank API
        let rerank_http_start = Instant::now();
        let response = if use_v1_format {
            let rerank_request = RerankRequest {
                model: cfg.ai.rerank_model.clone(),
                query: query.to_string(),
                documents: documents.clone(),
            };
            with_api_key(RERANK_HTTP_CLIENT.post(&rerank_url), cfg.services.rerank_key.as_deref())
                .timeout(Duration::from_secs(cfg.search.rerank_timeout_secs))
                .json(&rerank_request)
                .send()
                .await?
        } else {
            let rerank_request = SimpleRerankRequest { query: query.to_string(), texts: documents.clone() };
            with_api_key(RERANK_HTTP_CLIENT.post(&rerank_url), cfg.services.rerank_key.as_deref())
                .timeout(Duration::from_secs(cfg.search.rerank_timeout_secs))
                .json(&rerank_request)
                .send()
                .await?
        };
        debug!("Rerank HTTP request {}ms", rerank_http_start.elapsed().as_millis());

        if !response.status().is_success() {
            let status = response.status();
            let error_text = response.text().await.unwrap_or_default();
            anyhow::bail!("Rerank API failed with status {}: {}; documents={}", status, error_text, documents.len());
        }

        // 先获取响应文本用于调试
        let rerank_read_start = Instant::now();
        let response_text = response.text().await?;
        debug!("Rerank response read {}ms", rerank_read_start.elapsed().as_millis());

        // 解析 JSON 响应
        let rerank_parse_start = Instant::now();
        let mut rerank_scores: Vec<Option<f32>> = vec![None; documents.len()];
        if use_v1_format {
            let rerank_response: RerankResponse = serde_json::from_str(&response_text)?;
            debug!("Rerank response parse {}ms", rerank_parse_start.elapsed().as_millis());
            if rerank_response.results.len() != documents.len() {
                anyhow::bail!(
                    "Rerank results count mismatch: expected {}, got {}",
                    documents.len(),
                    rerank_response.results.len()
                );
            }
            for rerank_result in &rerank_response.results {
                if let Some(score) = rerank_scores.get_mut(rerank_result.index) {
                    *score = Some(rerank_result.relevance_score);
                }
            }
        } else {
            let simple_results: Vec<SimpleRerankResult> = serde_json::from_str(&response_text)?;
            debug!("Rerank response parse {}ms", rerank_parse_start.elapsed().as_millis());
            if simple_results.len() != documents.len() {
                anyhow::bail!(
                    "Rerank results count mismatch: expected {}, got {}",
                    documents.len(),
                    simple_results.len()
                );
            }
            for result in &simple_results {
                if let Some(score) = rerank_scores.get_mut(result.index) {
                    *score = Some(result.score);
                }
            }
        }

        // 将去重后的分数映射回每个结果（按输入顺序）
        let per_result: Vec<Option<f32>> =
            document_index_map.iter().map(|&doc_idx| rerank_scores.get(doc_idx).copied().flatten()).collect();
        Ok(per_result)
    }

    async fn rerank(&self, query: &str, results: Vec<SearchResultItem>) -> Vec<SearchResultItem> {
        let rerank_total_start = Instant::now();
        let cfg = config::get();

        // 计算分数；失败则原样返回（无需 clone 回退）
        let scores = match self.compute_rerank_scores(query, &results).await {
            Ok(scores) => scores,
            Err(err) => {
                warn!("Rerank failed for query {:?}, returning merged search results without rerank: {}", query, err);
                return results;
            }
        };

        // 使用重排序分数更新结果
        let mut reranked_results: Vec<SearchResultItem> = results
            .into_iter()
            .enumerate()
            .map(|(i, mut result)| {
                if let Some(Some(score)) = scores.get(i) {
                    result.score = *score;
                }
                result
            })
            .collect();

        // 按新分数降序排序
        reranked_results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        let threshold = cfg.ai.rerank_threshold;
        let filter_results: Vec<SearchResultItem> =
            reranked_results.into_iter().filter(|f| f.score >= threshold).collect();
        info!("Reranked results count: {}", filter_results.len());
        debug!("Rerank total {}ms", rerank_total_start.elapsed().as_millis());
        filter_results
    }

    async fn rerank_summaries(
        &self, query: &str, results: Vec<SummarySearchResultItem>,
    ) -> Vec<SummarySearchResultItem> {
        let rerank_total_start = Instant::now();
        let cfg = config::get();
        let summaries: Vec<String> = results.iter().map(|result| result.summary.clone()).collect();

        let scores = match self.compute_rerank_scores_for_texts(query, &summaries).await {
            Ok(scores) => scores,
            Err(err) => {
                warn!(
                    "Summary rerank failed for query {:?}, returning vector summary results without rerank: {}",
                    query, err
                );
                return results;
            }
        };

        let mut reranked_results: Vec<SummarySearchResultItem> = results
            .into_iter()
            .enumerate()
            .map(|(i, mut result)| {
                if let Some(Some(score)) = scores.get(i) {
                    result.score = *score;
                }
                result
            })
            .collect();

        reranked_results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        let threshold = cfg.ai.rerank_threshold;
        let filter_results: Vec<SummarySearchResultItem> =
            reranked_results.into_iter().filter(|result| result.score >= threshold).collect();
        info!("Reranked summary results count: {}", filter_results.len());
        debug!("Summary rerank total {}ms", rerank_total_start.elapsed().as_millis());
        filter_results
    }

    /// 使用知识图谱扩展查询
    /// 从查询中识别实体，并查找相关实体来扩展查询
    pub async fn expand_query_with_graph(&self, query: &str, kb_ids: Option<&Vec<i64>>) -> anyhow::Result<Vec<String>> {
        self.expand_query_with_graph_scope(query, kb_ids, None).await
    }

    async fn expand_query_with_graph_scope(
        &self, query: &str, kb_ids: Option<&Vec<i64>>, file_ids: Option<&Vec<i64>>,
    ) -> anyhow::Result<Vec<String>> {
        let Some(pool) = &self.pool else {
            return Ok(vec![query.to_owned()]);
        };
        crate::graph::query::expand(pool, query, kb_ids.map(Vec::as_slice), file_ids.map(Vec::as_slice)).await
    }

    /// 清理 LanceDB 已删除的记录，释放空间
    pub async fn compact_lancedb(&self) -> anyhow::Result<lancedb::CompactStats> {
        lancedb::compact().await
    }

    /// 强制合并 Tantivy segment，减少碎片与已删除文档 tombstone。
    pub async fn force_merge_tantivy_indexes(&self) -> anyhow::Result<tantivy_engine::ForceMergeStats> {
        let _rebuild_guard = self.rebuild_lock.lock().await;
        let _write_guard = self.index_write_lock.lock().await;
        let stats = self.index_writer.force_merge().await?;
        reload_reader(&self.index_reader, "index")?;
        Ok(stats)
    }

    /// 确保同义词缓存新鲜（TTL 内复用，过期则重载全部 enabled 行）。
    async fn ensure_synonym_cache(&self, pool: &SqlitePool) -> anyhow::Result<()> {
        {
            let guard = self.synonym_cache.read().await;
            if let Some(cache) = guard.as_ref()
                && cache.loaded_at.elapsed() < SYNONYM_CACHE_TTL
            {
                return Ok(());
            }
        }
        let mut guard = self.synonym_cache.write().await;
        // 双检：可能已有其他任务在等待写锁期间刷新过。
        if let Some(cache) = guard.as_ref()
            && cache.loaded_at.elapsed() < SYNONYM_CACHE_TTL
        {
            return Ok(());
        }
        let rows: Vec<SynonymRow> =
            sqlx::query_as("SELECT term, synonym, weight, bidirectional FROM search_synonyms WHERE enabled = 1")
                .fetch_all(pool)
                .await?;
        *guard = Some(SynonymCache::build(rows));
        Ok(())
    }

    /// 主动失效同义词缓存（同义词增删改后调用，使变更立即生效）。
    pub async fn invalidate_synonym_cache(&self) {
        *self.synonym_cache.write().await = None;
    }

    async fn load_query_synonyms(&self, query: &str) -> anyhow::Result<tantivy_engine::SynonymMap> {
        let cfg = config::get();
        if !cfg.search.synonym_enabled {
            return Ok(HashMap::new());
        }
        let Some(pool) = &self.pool else {
            return Ok(HashMap::new());
        };

        let terms = extract_query_terms(query);
        if terms.is_empty() {
            return Ok(HashMap::new());
        }

        self.ensure_synonym_cache(pool).await?;
        let cache_guard = self.synonym_cache.read().await;
        let Some(cache) = cache_guard.as_ref() else {
            return Ok(HashMap::new());
        };
        if cache.rows.is_empty() {
            return Ok(HashMap::new());
        }

        // 收集与查询词相关的候选行下标（命中 term 或 synonym 列）。
        let mut candidate_idx: HashSet<usize> = HashSet::new();
        for term in &terms {
            if let Some(idxs) = cache.by_term.get(term) {
                candidate_idx.extend(idxs.iter().copied());
            }
            if let Some(idxs) = cache.by_synonym.get(term) {
                candidate_idx.extend(idxs.iter().copied());
            }
        }
        if candidate_idx.is_empty() {
            return Ok(HashMap::new());
        }

        let input_terms: HashSet<&str> = terms.iter().map(String::as_str).collect();
        let mut synonym_map: tantivy_engine::SynonymMap = HashMap::new();
        let max_per_term = cfg.search.max_synonyms_per_term.max(1);
        let max_total = cfg.search.max_total_synonyms.max(1);
        let boost_factor = cfg.search.synonym_boost.max(0.0);
        let mut total_inserted = 0usize;

        for idx in candidate_idx {
            let row = &cache.rows[idx];
            let boost = row.weight.max(0.0) * boost_factor;
            if boost <= 0.0 {
                continue;
            }

            if input_terms.contains(row.term.as_str())
                && insert_synonym(&mut synonym_map, row.term.as_str(), row.synonym.as_str(), boost, max_per_term)
            {
                total_inserted += 1;
                if total_inserted >= max_total {
                    break;
                }
            }

            if row.bidirectional != 0
                && input_terms.contains(row.synonym.as_str())
                && insert_synonym(&mut synonym_map, row.synonym.as_str(), row.term.as_str(), boost, max_per_term)
            {
                total_inserted += 1;
                if total_inserted >= max_total {
                    break;
                }
            }
        }

        Ok(synonym_map)
    }

    /// 使用图谱增强的搜索
    /// 先扩展查询，然后对每个扩展查询进行搜索，最后合并去重结果
    pub async fn search_with_graph_expansion(
        &self, query: &str, file_ids: Option<&Vec<i64>>, kb_ids: Option<&Vec<i64>>,
    ) -> anyhow::Result<Vec<SearchResultItem>> {
        if kb_ids.is_some_and(|ids| ids.is_empty()) || file_ids.is_some_and(|ids| ids.is_empty()) {
            return Ok(vec![]);
        }
        // 1. 扩展查询
        let expanded_queries = self.expand_query_with_graph_scope(query, kb_ids, file_ids).await?;

        // Bound external embedding concurrency and rerank only once against the original question.
        let searches = futures::stream::iter(expanded_queries.clone().into_iter().enumerate())
            .map(|(index, term)| async move { (index, self.search_candidates(&term, file_ids, kb_ids, None).await) })
            .buffered(4);
        let per_query: Vec<_> = searches.collect().await;
        let mut all_results: HashMap<i64, SearchResultItem> = HashMap::new();
        for (index, results) in per_query {
            let results = match results {
                Ok(results) => results,
                Err(error) if index != 0 => {
                    warn!("Graph expansion search failed: {}", error);
                    continue;
                }
                Err(error) => return Err(error),
            };
            for (rank, mut result) in results.into_iter().enumerate() {
                // Reciprocal-rank fusion avoids comparing scores from different questions.
                result.score = (if index == 0 { 1.0 } else { 0.7 }) / (61.0 + rank as f32);
                all_results.entry(result.id).and_modify(|old| old.score += result.score).or_insert(result);
            }
        }
        if let Some(pool) = &self.pool {
            match crate::graph::query::evidence(
                pool,
                &expanded_queries,
                kb_ids.map(Vec::as_slice),
                file_ids.map(Vec::as_slice),
            )
            .await
            {
                Ok(evidence) => {
                    for item in evidence {
                        all_results.entry(item.slice_id).or_insert(SearchResultItem {
                            id: item.slice_id,
                            file_id: item.file_id,
                            kb_id: item.kb_id,
                            content: item.context,
                            score: 1.0 / 61.0,
                        });
                    }
                }
                Err(error) => warn!("Graph evidence retrieval failed: {}", error),
            }
        }
        let mut candidates: Vec<_> = all_results.into_values().collect();
        candidates.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.id.cmp(&b.id)));
        candidates.truncate(200);
        if candidates.is_empty() {
            return Ok(candidates);
        }
        let mut results = self.rerank(query, candidates).await;
        results.truncate(config::get().search.limit.max(1));
        Ok(results)
    }
}

fn sanitize_job_tag(input: &str) -> String {
    let trimmed = input.trim();
    if !trimmed.is_empty() {
        let sanitized: String = trimmed
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' { ch } else { '_' })
            .collect();
        if !sanitized.is_empty() {
            return sanitized;
        }
    }
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or_default();
    now_ms.to_string()
}

fn cleanup_dir_if_exists(path: &str) -> anyhow::Result<()> {
    let path_ref = Path::new(path);
    if !path_ref.exists() {
        return Ok(());
    }
    fs::remove_dir_all(path_ref).with_context(|| format!("remove dir failed: {}", path))?;
    Ok(())
}

fn swap_index_dir(active_path: &str, staged_path: &str, backup_path: &str) -> anyhow::Result<()> {
    let active = Path::new(active_path);
    let staged = Path::new(staged_path);
    let backup = Path::new(backup_path);
    if !staged.exists() {
        return Err(anyhow!("staged index path not found: {}", staged_path));
    }

    if let Some(parent) = active.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create parent dir failed: {}", parent.display()))?;
    }

    if backup.exists() {
        fs::remove_dir_all(backup).with_context(|| format!("remove backup dir failed: {}", backup.display()))?;
    }

    let moved_old = if active.exists() {
        fs::rename(active, backup)
            .with_context(|| format!("rename active->backup failed: {} -> {}", active_path, backup_path))?;
        true
    } else {
        false
    };

    if let Err(err) = fs::rename(staged, active) {
        if moved_old && backup.exists() {
            let _ = fs::rename(backup, active);
        }
        return Err(err).with_context(|| format!("rename staged->active failed: {} -> {}", staged_path, active_path));
    }

    Ok(())
}

fn restore_backup_dir(active_path: &str, backup_path: &str) -> anyhow::Result<()> {
    let active = Path::new(active_path);
    let backup = Path::new(backup_path);
    if !backup.exists() {
        return Ok(());
    }
    if active.exists() {
        fs::remove_dir_all(active).with_context(|| format!("remove active dir failed: {}", active_path))?;
    }
    fs::rename(backup, active).with_context(|| format!("restore backup failed: {} -> {}", backup_path, active_path))?;
    Ok(())
}

fn build_reader(index: &Index, label: &str) -> IndexReader {
    let start = Instant::now();
    let reader = index
        .reader_builder()
        .reload_policy(ReloadPolicy::Manual)
        .try_into()
        .unwrap_or_else(|e| panic!("failed to create tantivy {} reader: {}", label, e));
    debug!("Tantivy {} index.reader init {}ms", label, start.elapsed().as_millis());
    reader
}

fn extract_query_terms(query: &str) -> Vec<String> {
    let mut terms =
        chinese_tokenizer::FastChineseTokenizer::new(chinese_tokenizer::SegmentationMode::Search).segment(query);
    terms.push(query.trim().to_string());
    terms.retain(|t| !t.trim().is_empty());
    terms.sort();
    terms.dedup();
    if terms.len() > MAX_QUERY_TERMS_FOR_SYNONYM_LOOKUP {
        terms.truncate(MAX_QUERY_TERMS_FOR_SYNONYM_LOOKUP);
    }
    terms
}

fn insert_synonym(
    synonym_map: &mut tantivy_engine::SynonymMap, source_term: &str, synonym_term: &str, boost: f32,
    max_per_term: usize,
) -> bool {
    let source = source_term.trim();
    let synonym = synonym_term.trim();
    if source.is_empty() || synonym.is_empty() || source == synonym {
        return false;
    }

    let entry = synonym_map.entry(source.to_string()).or_default();
    if entry.iter().any(|candidate| candidate.term == synonym) {
        return false;
    }
    if entry.len() >= max_per_term {
        return false;
    }

    entry.push(tantivy_engine::SynonymTerm { term: synonym.to_string(), boost });
    true
}

fn reload_reader(reader: &IndexReader, label: &str) -> tantivy::Result<()> {
    let start = Instant::now();
    reader.reload()?;
    debug!("Tantivy {} reader reload {}ms", label, start.elapsed().as_millis());
    Ok(())
}
