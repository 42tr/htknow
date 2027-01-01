use std::{
    collections::{HashMap, HashSet},
    future::Future,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use aho_corasick::{AhoCorasick, MatchKind};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures::stream::StreamExt;
use log::{debug, error, info, warn};
use lopdf::Document;
use once_cell::sync::Lazy;
use reqwest::multipart;
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::{QueryBuilder, Sqlite, SqlitePool};
use tokio::{
    fs,
    io::AsyncReadExt,
    time,
};

use crate::{
    api::{
        FILE_COLS_NO_CONTENT, File, collect_image_paths_for_files, collect_image_raw_paths_for_files,
        effective_parse_file_id, find_reusable_parsed_file, remove_image_files, resolve_image_storage_path,
        update_file_custom_image_meta,
    },
    archive, config,
    graph::{graph_manager::KnowledgeGraph, llm_extractor::LLMGraphExtractor},
    image_description, image_parse,
    search::{self, SearchEngine, content_looks_like_image_reference, tantivy_engine},
};

/// 将本地文件构造为流式 multipart Part，避免大文件全量读入内存。
async fn stream_file_part(path: &str, filename: &str, mime_type: &str) -> anyhow::Result<reqwest::multipart::Part> {
    let file = fs::File::open(path).await?;
    let len = file.metadata().await?.len();
    Ok(reqwest::multipart::Part::stream_with_length(file, len).file_name(filename.to_string()).mime_str(mime_type)?)
}

/// 将 HTTP 响应体流式写入文件，并返回写入的字节数。
async fn stream_response_to_file(response: &mut reqwest::Response, path: &std::path::Path) -> anyhow::Result<u64> {
    let mut file = fs::File::create(path).await?;
    let mut total: u64 = 0;
    while let Some(chunk) = response.chunk().await? {
        total += chunk.len() as u64;
        tokio::io::AsyncWriteExt::write_all(&mut file, &chunk).await?;
    }
    Ok(total)
}

/// 判断文件是否以指定字节开头。
async fn file_starts_with(path: &std::path::Path, prefix: &[u8]) -> bool {
    let mut file = match fs::File::open(path).await {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut buf = vec![0u8; prefix.len()];
    match file.read(&mut buf).await {
        Ok(n) if n == prefix.len() => buf == prefix,
        _ => false,
    }
}

/// 读取文件开头若干字节并转换为文本摘要，用于错误日志。
async fn summarize_file_start(path: &std::path::Path) -> String {
    match fs::read(path).await {
        Ok(bytes) => summarize_http_body(&bytes),
        Err(e) => format!("<read failed: {}>", e),
    }
}

/// 复用的外部服务 HTTP client（连接池），超时取自启动时配置。
static SERVICES_HTTP_CLIENT: Lazy<reqwest::Client> = Lazy::new(|| {
    let timeout = Duration::from_secs(config::get().services.request_timeout_secs);
    reqwest::Client::builder().timeout(timeout).build().expect("build services http client")
});

#[derive(Debug, Deserialize, Serialize)]
struct Result {
    #[serde(default)]
    content_list: String,
    #[serde(default)]
    images: HashMap<String, String>,
}

#[allow(clippy::type_complexity)]
type RawImageJobs = (Vec<(String, String)>, HashMap<String, String>, Vec<String>);

/// 并发调用外部图片文本化接口，保存结果并返回 filename -> description 映射。
async fn parse_images_to_descriptions(
    pool: &SqlitePool, file_id: i64, images: &HashMap<String, String>, source: &str,
) -> anyhow::Result<HashMap<String, String>> {
    if config::get().services.image_parse_mode == "none" {
        return Ok(HashMap::new());
    }
    if images.is_empty() {
        return Ok(HashMap::new());
    }
    let concurrency = config::get().services.image_parse_concurrency.max(1);

    let jobs: Vec<(String, String)> = images.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut stream = futures::stream::iter(jobs.into_iter().map(|(filename, base64)| {
        let source = source.to_string();
        let pool = pool.clone();
        async move {
            match image_parse::parse_image_base64(&filename, &base64, None).await {
                Ok(resp) => {
                    if let Err(err) = image_description::save(
                        &pool,
                        file_id,
                        &filename,
                        &resp.description,
                        &resp.raw_response,
                        &source,
                    )
                    .await
                    {
                        warn!("Failed to save image description for {}: {}", filename, err);
                    }
                    Some((filename, resp.description))
                }
                Err(err) => {
                    warn!("Image parse failed for {}: {}", filename, err);
                    None
                }
            }
        }
    }))
    .buffer_unordered(concurrency);

    let mut map = HashMap::new();
    while let Some(result) = stream.next().await {
        if let Some((filename, description)) = result {
            map.insert(filename, description);
        }
    }
    Ok(map)
}

/// 从数据库加载图片描述；对未命中的图片尝试从已保存的文件补全。
async fn load_or_parse_image_descriptions(
    pool: &SqlitePool, file_id: i64, image_names: &[String], source: &str,
) -> anyhow::Result<HashMap<String, String>> {
    if config::get().services.image_parse_mode == "none" {
        return Ok(HashMap::new());
    }
    let mut desc_map = image_description::list_by_file(pool, file_id).await?;

    for name in image_names {
        if desc_map.contains_key(name) {
            continue;
        }
        let Some(path_str) = resolve_image_storage_path(name) else { continue };
        let path = Path::new(&path_str);
        if !path.exists() {
            continue;
        }
        match image_parse::parse_image_file(path, name, None).await {
            Ok(resp) => {
                if let Err(err) =
                    image_description::save(pool, file_id, name, &resp.description, &resp.raw_response, source).await
                {
                    warn!("Failed to save image description for {}: {}", name, err);
                }
                desc_map.insert(name.clone(), resp.description);
            }
            Err(err) => warn!("Failed to parse image {} from disk: {}", name, err),
        }
    }
    Ok(desc_map)
}

async fn claim_pending_file_by_id(pool: &SqlitePool, file_id: i64) -> anyhow::Result<Option<File>> {
    let sql = format!(
        "UPDATE files
         SET status = 2, parse_run_id = lower(hex(randomblob(16))), updated_at = strftime('%s','now')
         WHERE id = ? AND status = 0
         RETURNING {FILE_COLS_NO_CONTENT}"
    );
    Ok(sqlx::query_as::<_, File>(&sql).bind(file_id).fetch_optional(pool).await?)
}

/// MinerU API 返回的结果结构
#[derive(Debug, Deserialize)]
struct MinerUResponse {
    results: MinerUResults,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum MinerUResults {
    Map(HashMap<String, Result>),
    List(Vec<MinerUResultItem>),
}

#[derive(Debug, Deserialize)]
struct MinerUResultItem {
    #[serde(default)]
    status: String,
    #[serde(default)]
    error: String,
    #[serde(default)]
    filename: String,
    #[serde(default)]
    content_list: String,
    #[serde(default)]
    images: HashMap<String, String>,
}

/// 解析 /file_parse 线协议响应体。
///
/// 兼容两种 results 形态（map / list）。list 形态下任何非空且非 success 的 status
/// （如 OpenDataLoader 兼容服务在解析失败时返回的 failed）都视为失败并透传上游 error，
/// 避免把空的 content_list 继续解析成 JSON 而报出「EOF while parsing a value」。
fn mineru_result_from_body(body_bytes: &[u8]) -> anyhow::Result<Result> {
    let mineru_response: MinerUResponse = serde_json::from_slice(body_bytes).map_err(|e| {
        let body_text = String::from_utf8_lossy(body_bytes);
        anyhow::anyhow!("MinerU API response decode failed: {} - {}", e, body_text)
    })?;
    match mineru_response.results {
        MinerUResults::Map(results) => {
            results.into_values().next().ok_or_else(|| anyhow::anyhow!("MinerU API returned empty results"))
        }
        MinerUResults::List(results) => {
            if let Some(item) = results.iter().find(|item| !item.status.is_empty() && item.status != "success") {
                let mut error_msg = item.error.clone();
                if error_msg.is_empty() {
                    error_msg = format!("MinerU API returned status {:?}", item.status);
                }
                if !item.filename.is_empty() {
                    error_msg = format!("{} (file: {})", error_msg, item.filename);
                }
                return Err(anyhow::anyhow!("MinerU API failed: {}", error_msg));
            }
            let first =
                results.into_iter().next().ok_or_else(|| anyhow::anyhow!("MinerU API returned empty results"))?;
            Ok(Result { content_list: first.content_list, images: first.images })
        }
    }
}

#[derive(Debug, Deserialize)]
struct AnalyzePdfResponse {
    code: i32,
    #[serde(default)]
    message: String,
    data: Option<AnalyzePdfData>,
}

#[derive(Debug, Deserialize)]
struct AnalyzePdfData {
    #[serde(default)]
    content_list: Vec<ContentItem>,
}

#[derive(Debug, Deserialize, Serialize)]
struct AudioTranscriptionResponse {
    #[serde(default)]
    text: String,
    #[serde(default)]
    language: String,
}

#[derive(Debug, Deserialize)]
struct CustomParseResponse {
    #[serde(default)]
    code: i32,
    #[serde(default)]
    message: String,
    data: Option<CustomParseData>,
}

#[derive(Debug, Deserialize)]
struct CustomParseData {
    #[serde(default)]
    slices: Vec<CustomSlice>,
    #[serde(default)]
    full_content: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    images: Option<HashMap<String, String>>,
    #[serde(default)]
    content_list: Option<Vec<ContentItem>>,
}

#[derive(Debug)]
struct NormalizedCustomParseData {
    slices: Vec<CustomSlice>,
    full_content: Option<String>,
    summary: Option<String>,
    images: HashMap<String, String>,
    content_list: Option<Vec<ContentItem>>,
    image_paths: Vec<String>,
}

#[derive(Debug, Serialize)]
struct CustomParseReuseRequest<'a> {
    pdf_contents: &'a [PdfContentRow],
}

#[derive(Debug, Deserialize)]
struct CustomSlice {
    content: String,
    #[serde(default, deserialize_with = "deserialize_slice_positions")]
    positions: Vec<SlicePosition>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct ContentItem {
    #[serde(default, rename = "type")]
    pub(crate) typ: String,
    /// 解析服务给的是浮点坐标（PDF 点或归一化值），用整型接会让整份响应反序列化失败。
    #[serde(default)]
    pub(crate) bbox: Vec<f32>,
    #[serde(default)]
    pub(crate) page_idx: i32,
    #[serde(default)]
    pub(crate) text: Option<String>,
    #[serde(default)]
    pub(crate) text_level: Option<i32>,
    #[serde(default)]
    pub(crate) text_format: Option<String>, // latex
    #[serde(default)]
    pub(crate) img_path: Option<String>,
    /// MinerU v2 官方 content_list.json 使用 img_caption 字段名
    #[serde(default, alias = "img_caption")]
    pub(crate) image_caption: Option<Vec<String>>,
    #[serde(default)]
    pub(crate) table_body: Option<String>,
    #[serde(default)]
    pub(crate) table_caption: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SlicePosition {
    page_idx: i32,
    /// 浮点坐标：既支持绝对 PDF 点，也支持解析服务给出的归一化小数。
    bbox: [f32; 4],
    #[serde(default)]
    sheet_name: Option<String>,
    #[serde(default)]
    row_num: Option<i32>,
}

// f32 没有 Eq/Hash，但 `positions_for_range` 要用 HashSet 去重同一批位置。
// 按位模式比较：这些值都来自同一次解析结果，位相同即语义相同。
impl PartialEq for SlicePosition {
    fn eq(&self, other: &Self) -> bool {
        self.page_idx == other.page_idx
            && self.sheet_name == other.sheet_name
            && self.row_num == other.row_num
            && self.bbox.iter().zip(other.bbox.iter()).all(|(a, b)| a.to_bits() == b.to_bits())
    }
}

impl Eq for SlicePosition {}

impl std::hash::Hash for SlicePosition {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.page_idx.hash(state);
        for value in &self.bbox {
            value.to_bits().hash(state);
        }
        self.sheet_name.hash(state);
        self.row_num.hash(state);
    }
}

#[derive(Debug, Deserialize)]
struct RawSlicePosition {
    page_idx: i32,
    #[serde(default)]
    bbox: Vec<f32>,
    #[serde(default)]
    sheet_name: Option<String>,
    #[serde(default)]
    row_num: Option<i32>,
}

fn deserialize_slice_positions<'de, D>(deserializer: D) -> std::result::Result<Vec<SlicePosition>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw_positions: Option<Vec<RawSlicePosition>> = Option::deserialize(deserializer)?;
    let mut positions = Vec::new();
    if let Some(raw_positions) = raw_positions {
        for raw in raw_positions {
            if raw.bbox.len() == 4 {
                positions.push(SlicePosition {
                    page_idx: raw.page_idx,
                    bbox: [raw.bbox[0], raw.bbox[1], raw.bbox[2], raw.bbox[3]],
                    sheet_name: raw.sheet_name,
                    row_num: raw.row_num,
                });
            } else {
                debug!("Dropping custom slice position on page {} due to invalid bbox {:?}", raw.page_idx, raw.bbox);
            }
        }
    }
    Ok(positions)
}

#[derive(Debug, Clone)]
struct SliceWithPositions {
    content: String,
    positions: Vec<SlicePosition>,
    is_image: bool,
}

#[derive(Debug, Clone)]
struct Segment {
    start: usize,
    end: usize,
    positions: Vec<SlicePosition>,
}

type PdfContentRow = crate::pdf_content::PdfContent;

#[derive(Debug, Clone, sqlx::FromRow)]
struct SliceRow {
    id: i64,
    content: String,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct SlicePositionRecord {
    slice_id: i64,
    page_idx: i32,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    sheet_name: Option<String>,
    row_num: Option<i32>,
}

#[derive(Debug, Clone)]
struct ClonedSlice {
    old_id: i64,
    new_id: i64,
    content: String,
}

/// 文件处理器：定时从数据库读取未处理的文件并处理
pub struct FileProcessor {
    pool: SqlitePool,
    search_engine: search::SearchEngine,
    interval: Duration,
}

static PARSE_PAUSED: AtomicBool = AtomicBool::new(false);
static PARSE_TIMING_RUN_SEQ: AtomicU64 = AtomicU64::new(1);

struct ParseTimingCtx {
    file_id: i64,
    filename: String,
    run_id: String,
    pipeline: &'static str,
    run_started: Instant,
    step_seq: u32,
}

impl ParseTimingCtx {
    fn new(file: &File, pipeline: &'static str) -> Self {
        let seq = PARSE_TIMING_RUN_SEQ.fetch_add(1, Ordering::Relaxed);
        let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or_default();
        let run_id = format!("f{}-{}-{}", file.id, now_ms, seq);
        let ctx = Self {
            file_id: file.id,
            filename: file.filename.clone(),
            run_id,
            pipeline,
            run_started: Instant::now(),
            step_seq: 0,
        };
        debug!(
            target: "parse_timing",
            "[parse_timing] event=run_start file_id={} filename={:?} run_id={} pipeline={}",
            ctx.file_id,
            ctx.filename,
            ctx.run_id,
            ctx.pipeline
        );
        ctx
    }

    fn set_pipeline(&mut self, pipeline: &'static str) {
        if self.pipeline == pipeline {
            return;
        }
        self.pipeline = pipeline;
        debug!(
            target: "parse_timing",
            "[parse_timing] event=pipeline_switch file_id={} run_id={} pipeline={}",
            self.file_id,
            self.run_id,
            self.pipeline
        );
    }

    fn step_start(&mut self, step: &'static str) -> (u32, Instant) {
        self.step_seq += 1;
        let seq = self.step_seq;
        debug!(
            target: "parse_timing",
            "[parse_timing] event=step_start file_id={} run_id={} pipeline={} seq={} step={}",
            self.file_id,
            self.run_id,
            self.pipeline,
            seq,
            step
        );
        (seq, Instant::now())
    }

    fn step_ok(&self, step: &'static str, seq: u32, started_at: Instant) {
        debug!(
            target: "parse_timing",
            "[parse_timing] event=step_end file_id={} run_id={} pipeline={} seq={} step={} status=ok duration_ms={}",
            self.file_id,
            self.run_id,
            self.pipeline,
            seq,
            step,
            started_at.elapsed().as_millis()
        );
    }

    fn step_err(&self, step: &'static str, seq: u32, started_at: Instant, err: &anyhow::Error) {
        let err_detail = format!("{:#}", err);
        debug!(
            target: "parse_timing",
            "[parse_timing] event=step_end file_id={} run_id={} pipeline={} seq={} step={} status=err duration_ms={} err={:?}",
            self.file_id,
            self.run_id,
            self.pipeline,
            seq,
            step,
            started_at.elapsed().as_millis(),
            err_detail
        );
    }

    fn finish(&self, result: &anyhow::Result<()>) {
        match result {
            Ok(_) => {
                debug!(
                    target: "parse_timing",
                    "[parse_timing] event=run_end file_id={} filename={:?} run_id={} pipeline={} status=ok total_duration_ms={} steps={}",
                    self.file_id,
                    self.filename,
                    self.run_id,
                    self.pipeline,
                    self.run_started.elapsed().as_millis(),
                    self.step_seq
                );
            }
            Err(err) => {
                let err_detail = format!("{:#}", err);
                debug!(
                    target: "parse_timing",
                    "[parse_timing] event=run_end file_id={} filename={:?} run_id={} pipeline={} status=err total_duration_ms={} steps={} err={:?}",
                    self.file_id,
                    self.filename,
                    self.run_id,
                    self.pipeline,
                    self.run_started.elapsed().as_millis(),
                    self.step_seq,
                    err_detail
                );
            }
        }
    }

    async fn step<T, Fut>(&mut self, step: &'static str, fut: Fut) -> anyhow::Result<T>
    where
        Fut: Future<Output = anyhow::Result<T>>,
    {
        let (seq, started_at) = self.step_start(step);
        match fut.await {
            Ok(value) => {
                self.step_ok(step, seq, started_at);
                Ok(value)
            }
            Err(err) => {
                self.step_err(step, seq, started_at, &err);
                Err(err)
            }
        }
    }
}

async fn timed_step_opt<T, Fut>(timing: Option<&mut ParseTimingCtx>, step: &'static str, fut: Fut) -> anyhow::Result<T>
where
    Fut: Future<Output = anyhow::Result<T>>,
{
    match timing {
        Some(ctx) => ctx.step(step, fut).await,
        None => fut.await,
    }
}

fn summarize_http_body(body_bytes: &[u8]) -> String {
    if body_bytes.is_empty() {
        return "<empty response body>".to_string();
    }

    let raw = String::from_utf8_lossy(body_bytes).trim().to_string();
    if raw.is_empty() {
        return "<blank response body>".to_string();
    }

    const MAX_CHARS: usize = 800;
    if raw.chars().count() > MAX_CHARS {
        let preview: String = raw.chars().take(MAX_CHARS).collect();
        format!("{}...(truncated, {} bytes)", preview, body_bytes.len())
    } else {
        raw
    }
}

pub fn set_parse_paused(paused: bool) {
    PARSE_PAUSED.store(paused, Ordering::SeqCst);
    if paused {
        warn!("File parsing has been paused for index maintenance");
    } else {
        info!("File parsing resumed");
    }
}

pub fn is_parse_paused() -> bool {
    PARSE_PAUSED.load(Ordering::SeqCst)
}

impl FileProcessor {
    fn artifact_key(file: &File) -> String {
        let cfg = config::get();
        format!(
            "{}:{}:builtin-v1:{}:{}",
            file.hash, file.slice_type, cfg.slice.smart_slice_max_chars, cfg.slice.fixed_slice_overlap_chars
        )
    }

    async fn ensure_parse_artifact(
        &self, file: &File, full_content: &str, summary: Option<&str>, reuse_target: Option<&File>,
    ) -> anyhow::Result<i64> {
        // 发布解析结果与挂接复用文件必须和删除串行，不能把删除前读到的来源重新写回。
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let key = Self::artifact_key(file);
        let cfg = config::get();
        let config_hash = format!("{}:{}", cfg.slice.smart_slice_max_chars, cfg.slice.fixed_slice_overlap_chars);
        sqlx::query(
            "INSERT OR IGNORE INTO parse_artifacts
             (artifact_key, content_hash, slice_type, parser_version, config_hash, source_file_id, full_content, summary)
             VALUES (?, ?, ?, 'builtin-v1', ?, ?, ?, ?)",
        )
        .bind(&key)
        .bind(&file.hash)
        .bind(&file.slice_type)
        .bind(config_hash)
        .bind(file.id)
        .bind(full_content)
        .bind(summary)
        .execute(&mut *tx)
        .await?;
        let artifact_id: i64 = sqlx::query_scalar("SELECT id FROM parse_artifacts WHERE artifact_key = ?")
            .bind(key)
            .fetch_one(&mut *tx)
            .await?;
        let updated_source_summary = sqlx::query(
            "UPDATE parse_artifacts
             SET summary = ?, updated_at = strftime('%s','now')
             WHERE id = ? AND source_file_id = ?",
        )
        .bind(summary)
        .bind(artifact_id)
        .bind(file.id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if updated_source_summary == 0 && summary.is_some() {
            sqlx::query(
                "UPDATE parse_artifacts
             SET summary = COALESCE(NULLIF(summary, ''), ?), updated_at = strftime('%s','now')
             WHERE id = ? AND (summary IS NULL OR summary = '')",
            )
            .bind(summary)
            .bind(artifact_id)
            .execute(&mut *tx)
            .await?;
        }
        let linked = sqlx::query(
            "UPDATE files SET artifact_id = ? WHERE id = ? AND hash = ? AND slice_type = ?
             AND (? = 0 OR status = 1)",
        )
        .bind(artifact_id)
        .bind(file.id)
        .bind(&file.hash)
        .bind(&file.slice_type)
        .bind(reuse_target.is_some())
        .execute(&mut *tx)
        .await?;
        anyhow::ensure!(linked.rows_affected() == 1, "Parse source deleted or changed");
        if let Some(target) = reuse_target {
            let claimed = sqlx::query(
                "UPDATE files SET artifact_id = ?, log = ?, updated_at = strftime('%s','now')
                 WHERE id = ? AND status = 2 AND parse_run_id IS ?",
            )
            .bind(artifact_id)
            .bind(format!("Reusing shared parse artifact {}", artifact_id))
            .bind(target.id)
            .bind(&target.parse_run_id)
            .execute(&mut *tx)
            .await?;
            anyhow::ensure!(claimed.rows_affected() == 1, "Reuse target deleted or changed");
        }
        tx.commit().await?;
        Ok(artifact_id)
    }

    async fn adopt_existing_artifact_if_needed(
        &self, file: &File, artifact_id: i64, full_content: &str, summary: Option<&str>,
    ) -> anyhow::Result<()> {
        let source_file_id: i64 = sqlx::query_scalar("SELECT source_file_id FROM parse_artifacts WHERE id = ?")
            .bind(artifact_id)
            .fetch_one(&self.pool)
            .await?;
        if source_file_id == file.id {
            return Ok(());
        }

        // 两个相同内容的文件并发完成时，artifact 唯一键只允许一个源文件。
        // 丢弃当前批次的重复持久化数据，并把搜索投影切换到共享源切片。
        self.cleanup_processing_file_data_with_retry(file.id, 3).await?;
        let rows = self.fetch_slice_rows(source_file_id).await?;
        let shared: Vec<ClonedSlice> =
            rows.into_iter().map(|row| ClonedSlice { old_id: row.id, new_id: row.id, content: row.content }).collect();
        let mut source = file.clone();
        source.id = source_file_id;
        source.content = Some(full_content.to_string());
        source.summary = summary.map(str::to_string);
        self.reindex_cloned_slices(file, &shared, &source).await?;
        Ok(())
    }
    /// 创建新的文件处理器
    ///
    /// # Arguments
    /// * `pool` - 数据库连接池
    /// * `search_engine` - 搜索引擎实例
    /// * `interval_secs` - 处理间隔（秒）
    pub fn new(pool: SqlitePool, search_engine: search::SearchEngine, interval_secs: u64) -> Self {
        Self { pool, search_engine, interval: Duration::from_secs(interval_secs) }
    }

    fn services_http_client(&self) -> anyhow::Result<reqwest::Client> {
        // 复用全局 client，避免每次请求重建连接池（reqwest::Client 内部 Arc，clone 廉价）
        Ok(SERVICES_HTTP_CLIENT.clone())
    }

    /// 启动后台处理任务
    pub fn start(self) {
        let processor = Arc::new(self);
        tokio::spawn(async move {
            info!("File processor started with interval: {:?}", processor.interval);

            if let Err(e) = processor.reset_processing_files().await {
                error!("Failed to reset in-progress files: {}", e);
            }

            // 自适应轮询：队列空闲时逐步拉长检查间隔，有任务到达后立即回到基础间隔，
            // 避免长期无文件时仍以固定频率空转查询数据库。上限取基础间隔的 3 倍，
            // 兼顾空闲负载与新文件的响应延迟。
            let base_interval = processor.interval;
            let max_idle_interval = base_interval * 3;
            let mut idle_interval = base_interval;

            loop {
                if is_parse_paused() {
                    debug!("File processor paused, sleeping for {:?}", base_interval);
                    time::sleep(base_interval).await;
                    continue;
                }
                // 持续处理直到没有待处理的文件
                let mut did_work = false;
                loop {
                    if is_parse_paused() {
                        debug!("File processor paused while processing queue");
                        break;
                    }
                    match processor.process_pending_files().await {
                        Ok(has_more) => {
                            if !has_more {
                                // 没有更多文件需要处理，退出内循环
                                debug!("No more pending files, waiting for next check");
                                break;
                            }
                            // 有更多文件，继续处理
                            did_work = true;
                            debug!("More files pending, continuing processing");
                        }
                        Err(e) => {
                            error!("Error processing files: {}", e);
                            break;
                        }
                    }
                }

                // 根据是否处理过文件调整下次检查的等待时间
                if did_work {
                    idle_interval = base_interval;
                } else {
                    idle_interval = (idle_interval * 2).min(max_idle_interval);
                }
                time::sleep(idle_interval).await;
            }
        });
    }

    /// 重置异常退出时处于“处理中”的文件状态
    async fn reset_processing_files(&self) -> anyhow::Result<()> {
        let file_ids: Vec<i64> =
            sqlx::query_scalar("SELECT id FROM files WHERE status = 2").fetch_all(&self.pool).await?;

        if file_ids.is_empty() {
            return Ok(());
        }

        info!("Found {} in-progress files from previous run, resetting", file_ids.len());

        for file_id in file_ids {
            if let Err(e) = self.reset_processing_file_data(file_id).await {
                error!("Failed to reset processing file {}: {}", file_id, e);
            }
        }

        Ok(())
    }

    async fn reset_processing_file_data(&self, file_id: i64) -> anyhow::Result<()> {
        let image_paths = collect_image_paths_for_files(&self.pool, std::slice::from_ref(&file_id)).await?;
        let mut tx = self.pool.begin().await?;

        self.delete_processing_file_data(&mut tx, file_id).await?;
        sqlx::query(
            "UPDATE files SET status = 0, parse_run_id = NULL, log = '', updated_at = strftime('%s','now') WHERE id = ?",
        )
            .bind(file_id)
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;

        self.delete_processing_file_content(file_id).await;
        remove_image_files(image_paths).await;

        if let Err(e) = self.search_engine.delete(Some(file_id), None).await {
            warn!("Failed to delete search index for file {}: {}", file_id, e);
        }

        Ok(())
    }

    async fn cleanup_processing_file_data(&self, file_id: i64) -> anyhow::Result<()> {
        let image_paths = collect_image_paths_for_files(&self.pool, std::slice::from_ref(&file_id)).await?;
        let mut tx = self.pool.begin().await?;
        self.delete_processing_file_data(&mut tx, file_id).await?;
        tx.commit().await?;

        self.delete_processing_file_content(file_id).await;
        remove_image_files(image_paths).await;

        if let Err(e) = self.search_engine.delete(Some(file_id), None).await {
            warn!("Failed to delete search index for file {}: {}", file_id, e);
        }

        Ok(())
    }

    async fn cleanup_processing_file_data_with_retry(&self, file_id: i64, max_attempts: usize) -> anyhow::Result<()> {
        let max_attempts = max_attempts.max(1);
        let mut attempt = 1usize;

        loop {
            match self.cleanup_processing_file_data(file_id).await {
                Ok(()) => return Ok(()),
                Err(err) => {
                    if attempt >= max_attempts || !Self::is_pool_timeout_error(&err) {
                        return Err(err);
                    }

                    let retry_in_ms = (attempt as u64) * 200;
                    warn!(
                        "Cleanup for file {} failed due to DB pool timeout (attempt {}/{}), retrying in {}ms",
                        file_id, attempt, max_attempts, retry_in_ms
                    );
                    time::sleep(Duration::from_millis(retry_in_ms)).await;
                    attempt += 1;
                }
            }
        }
    }

    fn is_pool_timeout_error(err: &anyhow::Error) -> bool {
        err.chain().any(|cause| {
            cause.downcast_ref::<sqlx::Error>().is_some_and(|sqlx_err| matches!(sqlx_err, sqlx::Error::PoolTimedOut))
        })
    }

    async fn delete_processing_file_data(
        &self, tx: &mut sqlx::Transaction<'_, Sqlite>, file_id: i64,
    ) -> anyhow::Result<()> {
        crate::graph::graph_manager::clear_file(&mut **tx, file_id).await?;
        sqlx::query("DELETE FROM entity_mentions WHERE slice_id IN (SELECT id FROM slices WHERE file_id = ?)")
            .bind(file_id)
            .execute(&mut **tx)
            .await?;
        sqlx::query("DELETE FROM slice_positions WHERE slice_id IN (SELECT id FROM slices WHERE file_id = ?)")
            .bind(file_id)
            .execute(&mut **tx)
            .await?;
        sqlx::query("DELETE FROM slices WHERE file_id = ?").bind(file_id).execute(&mut **tx).await?;
        sqlx::query("UPDATE files SET summary = NULL WHERE id = ?").bind(file_id).execute(&mut **tx).await?;
        Ok(())
    }

    // Keep filesystem cleanup outside the SQLite transaction so disk I/O cannot hold the writer lock.
    async fn delete_processing_file_content(&self, file_id: i64) {
        if let Err(e) = crate::slice_content::delete(file_id).await {
            warn!("Failed to delete slice content file for processing cleanup of file {}: {}", file_id, e);
        }
        if let Err(e) = crate::pdf_content::delete(file_id).await {
            warn!("Failed to delete PDF content file for processing cleanup of file {}: {}", file_id, e);
        }
        if let Err(e) = crate::file_content::delete(file_id).await {
            warn!("Failed to delete content file for processing cleanup of file {}: {}", file_id, e);
        }
    }

    async fn persist_file_summary(
        &self, file_id: i64, kb_id: Option<i64>, summary: Option<&str>,
    ) -> anyhow::Result<()> {
        let summary = summary.and_then(|value| {
            let trimmed = value.trim();
            if trimmed.is_empty() { None } else { Some(trimmed.to_string()) }
        });
        if let Some(summary) = summary {
            self.search_engine.write_summary(file_id, kb_id, summary).await?;
        } else {
            self.search_engine.delete_summary_by_file(file_id).await?;
        }
        Ok(())
    }

    /// 处理所有待处理的文件
    /// 返回是否还有更多文件需要处理
    async fn process_pending_files(self: &Arc<Self>) -> anyhow::Result<bool> {
        if is_parse_paused() {
            return Ok(false);
        }

        let cfg = config::get();
        let configured_concurrency = cfg.server.process_concurrency.max(1);
        let db_safe_concurrency = (cfg.database.max_connections as usize).saturating_sub(2).max(1);
        let concurrency = configured_concurrency.min(db_safe_concurrency);
        if concurrency < configured_concurrency {
            warn!(
                "Reducing file processing concurrency from {} to {} to avoid DB pool exhaustion (max_connections={})",
                configured_concurrency, concurrency, cfg.database.max_connections
            );
        }
        info!("Processing pending queue with dynamic claiming (concurrency: {})", concurrency);

        let mut handles = Vec::with_capacity(concurrency);
        for worker_idx in 0..concurrency {
            let processor = Arc::clone(self);
            handles.push(tokio::spawn(async move { processor.run_pending_worker(worker_idx).await }));
        }

        let mut claimed_total = 0usize;
        let mut failures: Vec<String> = Vec::new();
        for handle in handles {
            // 必须把每个 worker 都 join 完：中途 `?` 返回会丢下仍在运行的 handle，
            // 它们继续领取文件却再也没人等待/汇报，下一轮又 spawn 一批，worker 数量无界增长。
            match handle.await {
                Ok(Ok(worker_claimed)) => claimed_total += worker_claimed,
                Ok(Err(error)) => failures.push(error.to_string()),
                Err(error) => failures.push(format!("pending worker join failed: {}", error)),
            }
        }
        anyhow::ensure!(failures.is_empty(), "{} pending worker(s) failed: {}", failures.len(), failures.join("; "));

        Ok(claimed_total > 0)
    }

    async fn run_pending_worker(self: Arc<Self>, worker_idx: usize) -> anyhow::Result<usize> {
        let mut claimed = 0usize;

        loop {
            if is_parse_paused() {
                break;
            }

            let Some(file) = self.claim_next_pending_file().await? else {
                break;
            };
            claimed += 1;

            info!("Pending worker {} claimed file {} (kb_id={:?})", worker_idx, file.id, file.kb_id);

            if let Err(e) = self.process_file_claimed(&file).await {
                error!("Failed to process file {}: {}", file.id, e);
                if self.owns_parse_run(&file).await? {
                    if let Err(cleanup_err) = self.cleanup_processing_file_data_with_retry(file.id, 3).await {
                        error!("Failed to cleanup processing data for file {}: {}", file.id, cleanup_err);
                    }
                    self.mark_file_failed(&file, &e.to_string()).await?;
                } else {
                    warn!("File {} was re-claimed or reset mid-parse; skipping stale failure cleanup", file.id);
                }
            } else {
                info!("Successfully processed file {}", file.id);
            }
        }

        Ok(claimed)
    }

    /// 原子领取一个待处理文件，按知识库解析优先级排序
    async fn claim_next_pending_file(&self) -> anyhow::Result<Option<File>> {
        let sql = format!(
            "UPDATE files
             SET status = 2, parse_run_id = lower(hex(randomblob(16))), updated_at = strftime('%s','now')
             WHERE id = (
                 SELECT id
                 FROM files
                 WHERE status = 0
                 ORDER BY parse_priority DESC, created_at ASC, id ASC
                 LIMIT 1
             )
             AND status = 0
             RETURNING {FILE_COLS_NO_CONTENT}"
        );
        let file = sqlx::query_as::<_, File>(&sql).fetch_optional(&self.pool).await?;
        Ok(file)
    }

    /// 所有指定文件的即时解析也必须经过同一个 compare-and-set 领取入口。
    /// 返回 `None` 表示该文件已经被后台 worker 或另一个请求领取。
    async fn claim_file_by_id(&self, file_id: i64) -> anyhow::Result<Option<File>> {
        claim_pending_file_by_id(&self.pool, file_id).await
    }

    async fn try_reuse_existing_data(&self, file: &File) -> anyhow::Result<bool> {
        if !config::get().server.reuse_duplicate_files {
            return Ok(false);
        }
        let Some(source_file) =
            find_reusable_parsed_file(&self.pool, &file.hash, &file.slice_type, Some(file.id)).await?
        else {
            return Ok(false);
        };

        info!("Found reusable parsed file {} for new file {} (hash={})", source_file.id, file.id, file.hash);

        match self.clone_file_data(&source_file, file).await {
            Ok(_) => Ok(true),
            Err(err) => {
                error!("Failed to reuse parsed data from file {} for file {}: {}", source_file.id, file.id, err);
                if let Err(clean_err) = self.cleanup_processing_file_data_with_retry(file.id, 3).await {
                    warn!("Failed to cleanup file {} after reuse error: {}", file.id, clean_err);
                }
                sqlx::query("UPDATE files SET log = ?, updated_at = strftime('%s','now') WHERE id = ? AND status = 2")
                    .bind(format!("Reuse failed: {}", err))
                    .bind(file.id)
                    .execute(&self.pool)
                    .await?;
                Ok(false)
            }
        }
    }

    async fn process_file_claimed(&self, file: &File) -> anyhow::Result<()> {
        self.process_file_inner(file, true, false).await
    }

    async fn process_file_claimed_skip_reuse(&self, file: &File) -> anyhow::Result<()> {
        self.process_file_inner(file, true, true).await
    }

    async fn process_file_inner(&self, file: &File, already_claimed: bool, skip_reuse: bool) -> anyhow::Result<()> {
        let mut timing = ParseTimingCtx::new(file, "dispatch");
        let result = async {
            if is_parse_paused() {
                anyhow::bail!("parse is paused for index maintenance");
            }
            info!("Processing file: {} ({})", file.filename, file.id);
            if !self.ensure_file_exists(file.id, "process start").await? {
                return Ok(());
            }

            let current_status: Option<i32> = timing
                .step("status_check", async {
                    Ok(sqlx::query_scalar("SELECT status FROM files WHERE id = ?")
                        .bind(file.id)
                        .fetch_optional(&self.pool)
                        .await?)
                })
                .await?;
            if let Some(status) = current_status {
                if !already_claimed && status != 0 {
                    info!("File {} status changed to {}, skipping processing", file.id, status);
                    return Ok(());
                }
                if already_claimed && status != 2 {
                    info!("Claimed file {} status changed to {}, skipping processing", file.id, status);
                    return Ok(());
                }
            }

            let is_storage = timing.step("storage_kb_check", self.is_storage_kb(file.kb_id)).await?;
            if is_storage {
                info!("Skipping parsing for storage knowledge base file {}", file.id);
                timing.step("mark_storage_skipped", self.mark_file_storage_skipped(file.id)).await?;
                return Ok(());
            }

            if !skip_reuse && timing.step("reuse_check", self.try_reuse_existing_data(file)).await? {
                timing.set_pipeline("reuse");
                info!("File {} reused existing parsed data, skipping processing pipeline", file.id);
                return Ok(());
            }

            timing
                .step("set_processing_status", async {
                    let sql = "UPDATE files SET status = 2, updated_at = strftime('%s','now') WHERE id = ?";
                    sqlx::query(sql).bind(file.id).execute(&self.pool).await?;
                    Ok(())
                })
                .await?;

            // 检查文件是否为 PDF 或图片
            let filename_lower = file.filename.to_lowercase();
            let is_pdf = filename_lower.ends_with(".pdf");
            let is_image = crate::search::is_image_file(&filename_lower);
            let is_audio = Self::is_audio_file(&filename_lower);

            // 检查文件是否为 Office 文档
            let is_word = filename_lower.ends_with(".doc") || filename_lower.ends_with(".docx");
            let is_presentation = filename_lower.ends_with(".ppt") || filename_lower.ends_with(".pptx");
            let is_excel = filename_lower.ends_with(".xls") || filename_lower.ends_with(".xlsx");

            let custom_url = config::get().services.custom_parse_url.clone();
            let custom_reuse_url = if custom_url.is_some() {
                config::get().services.custom_parse_reuse_url.clone()
            } else {
                None
            };

            if let Some(reuse_url) = custom_reuse_url {
                info!("Custom parse reuse enabled");
                match self.process_file_with_custom_reuse_parser(file, &reuse_url, Some(&mut timing)).await {
                    Ok(true) => {
                        timing.set_pipeline("custom_reuse");
                        info!(
                            "Custom parse reuse enabled, reused existing pdf_contents for file {} via {}",
                            file.id, reuse_url
                        );
                        return Ok(());
                    }
                    Ok(false) => {}
                    Err(err) => {
                        error!("Custom parse reuse failed for file {}: {}", file.id, err);
                    }
                }
            }

            if is_excel {
                timing.set_pipeline("excel");
                if !self.ensure_file_exists(file.id, "before excel processing").await? {
                    return Ok(());
                }
                info!("Detected Excel document, parsing directly: {}", file.filename);
                self.process_excel_file(file, Some(&mut timing)).await?;
                return Ok(());
            }

            if is_word || is_presentation {
                timing.set_pipeline("office_pdf");
                if !self.ensure_file_exists(file.id, "before office conversion").await? {
                    return Ok(());
                }
                info!("Detected Office document, converting to PDF: {}", file.filename);

                if let Some(custom_url) = custom_url {
                    let stored_pdf_path =
                        timing.step("convert_office_to_pdf", self.convert_office_to_pdf(file)).await?;
                    let mut temp_file = file.clone();
                    temp_file.path = stored_pdf_path.to_string_lossy().to_string();
                    temp_file.filename = format!("{}.pdf", file.id);

                    timing.set_pipeline("custom_parser");
                    info!("Custom parse enabled, routing converted PDF for file {} to {}", file.id, custom_url);
                    self.process_file_with_custom_parser(&temp_file, &custom_url, Some(&mut timing)).await?;
                    return Ok(());
                }

                self.convert_office_to_pdf_and_process(file, Some(&mut timing)).await?;
                return Ok(());
            }

            // 压缩文件：不解析，直接标记为跳过
            if archive::is_archive_file(&filename_lower) {
                timing.set_pipeline("archive");
                info!("Detected archive file, skipping parsing: {}", file.filename);
                timing
                    .step("mark_archive_skipped", async {
                        let sql =
                            "UPDATE files SET status = 3, parse_run_id = NULL, log = ?, updated_at = strftime('%s','now') WHERE id = ?";
                        sqlx::query(sql).bind("Archive file: not parsed").bind(file.id).execute(&self.pool).await?;
                        Ok(())
                    })
                    .await?;
                return Ok(());
            }

            if let Some(custom_url) = custom_url
                && is_pdf
            {
                timing.set_pipeline("custom_parser");
                info!("Custom parse enabled, routing file {} to {}", file.id, custom_url);
                self.process_file_with_custom_parser(file, &custom_url, Some(&mut timing)).await?;
                return Ok(());
            }

            if is_pdf {
                timing.set_pipeline("pdf");
                if !self.ensure_file_exists(file.id, "before pdf processing").await? {
                    return Ok(());
                }
                // 处理 PDF 或图片文件
                self.process_pdf_file(file, None, false, Some(&mut timing)).await?;
            } else if is_image {
                timing.set_pipeline("image");
                if !self.ensure_file_exists(file.id, "before image embedding").await? {
                    return Ok(());
                }
                let image_embedding = if search::embedding::image_embedding_enabled() {
                    Some(Arc::new(
                        timing
                            .step(
                                "get_image_embedding",
                                search::embedding::get_image_embedding_from_path(&file.path, Some(&file.filename)),
                            )
                            .await?,
                    ))
                } else {
                    info!("Image embedding URL not configured, skipping image embedding for file {}", file.id);
                    None
                };
                self.process_image_file(file, image_embedding, Some(&mut timing)).await?;
            } else if is_audio {
                timing.set_pipeline("audio");
                if !self.ensure_file_exists(file.id, "before audio processing").await? {
                    return Ok(());
                }
                self.process_audio_file(file, Some(&mut timing)).await?;
            } else {
                timing.set_pipeline("text");
                if !self.ensure_file_exists(file.id, "before text processing").await? {
                    return Ok(());
                }
                // 处理普通文本文件
                self.process_text_file(file, Some(&mut timing)).await?;
            }

            Ok(())
        }
        .await;
        timing.finish(&result);
        result
    }

    async fn process_file_with_custom_parser(
        &self, file: &File, custom_url: &str, mut timing: Option<&mut ParseTimingCtx>,
    ) -> anyhow::Result<()> {
        if !self.ensure_file_exists(file.id, "custom parse start").await? {
            return Ok(());
        }

        let parse_data =
            timed_step_opt(timing.as_deref_mut(), "custom_parse_api", self.call_custom_parse_api(file, custom_url))
                .await?;
        let normalized = Self::normalize_custom_parse_data(parse_data)?;

        if let Some(content_list) = normalized.content_list.as_ref() {
            self.insert_custom_pdf_contents(file.id, content_list, timing.as_deref_mut()).await?;
        } else {
            timed_step_opt(timing.as_deref_mut(), "custom_update_image_meta", async {
                update_file_custom_image_meta(&self.pool, file.id, &normalized.image_paths, "custom_parse_images")
                    .await?;
                Ok(())
            })
            .await?;
        }

        if !normalized.images.is_empty() {
            self.save_custom_images(&normalized.images, timing.as_deref_mut()).await?;
        }

        parse_images_to_descriptions(&self.pool, file.id, &normalized.images, "custom").await?;

        self.save_custom_slices(
            file,
            &normalized.slices,
            normalized.full_content.as_deref(),
            normalized.summary.as_deref(),
            timing,
        )
        .await?;

        Ok(())
    }

    async fn process_file_with_custom_reuse_parser(
        &self, file: &File, custom_reuse_url: &str, mut timing: Option<&mut ParseTimingCtx>,
    ) -> anyhow::Result<bool> {
        let pdf_rows =
            timed_step_opt(timing.as_deref_mut(), "fetch_pdf_content_rows", self.fetch_pdf_content_rows(file.id))
                .await?;
        if pdf_rows.is_empty() {
            debug!("Custom parse reuse skipped for file {} because pdf_contents are empty", file.id);
            return Ok(false);
        }

        let payload = CustomParseReuseRequest { pdf_contents: &pdf_rows };
        let client = self.services_http_client()?;
        let response = timed_step_opt(timing.as_deref_mut(), "custom_parse_reuse_api", async {
            Ok(client.post(custom_reuse_url).json(&payload).send().await?)
        })
        .await?;
        let response_url = response.url().to_string();
        let status = response.status();
        let request_id =
            response.headers().get("x-request-id").and_then(|v| v.to_str().ok()).unwrap_or("-").to_string();
        let body_bytes = response.bytes().await?;
        if !status.is_success() {
            return Err(anyhow::anyhow!(
                "Custom parse reuse API failed (status={}, url={}, request_id={}, body_len={}): {}",
                status.as_u16(),
                response_url,
                request_id,
                body_bytes.len(),
                summarize_http_body(&body_bytes)
            ));
        }

        let parsed: CustomParseResponse = serde_json::from_slice(&body_bytes).map_err(|e| {
            anyhow::anyhow!(
                "Custom parse reuse API response decode failed (status={}, url={}, body_len={}): {} - {}",
                status.as_u16(),
                response_url,
                body_bytes.len(),
                e,
                summarize_http_body(&body_bytes)
            )
        })?;

        if parsed.code != 200 {
            let msg = if parsed.message.is_empty() { "<empty message>" } else { parsed.message.as_str() };
            return Err(anyhow::anyhow!(
                "Custom parse reuse API returned error code={} message={} url={}",
                parsed.code,
                msg,
                response_url
            ));
        }

        let data = parsed.data.ok_or_else(|| anyhow::anyhow!("Custom parse reuse API returned empty data"))?;
        if data.slices.is_empty() && data.summary.as_deref().unwrap_or("").trim().is_empty() {
            return Err(anyhow::anyhow!("Custom parse reuse API returned empty slices and summary"));
        }

        self.save_custom_slices(file, &data.slices, data.full_content.as_deref(), data.summary.as_deref(), timing)
            .await?;

        Ok(true)
    }

    fn normalize_custom_parse_data(data: CustomParseData) -> anyhow::Result<NormalizedCustomParseData> {
        let mut image_mapping: HashMap<String, String> = HashMap::new();
        let mut images = data.images.unwrap_or_default();
        images.retain(|image_name, _| {
            let keep = !image_name.trim().is_empty();
            if !keep {
                warn!("Custom parse returned an image with an empty name; skipping it");
            }
            keep
        });

        for image_name in images.keys() {
            Self::ensure_safe_image_name(image_name)?;
            image_mapping.entry(image_name.clone()).or_insert_with(|| image_name.clone());
        }

        if let Some(content_list) = data.content_list.as_ref() {
            for item in content_list {
                if let Some(img_path) = item.img_path.as_deref() {
                    if img_path.trim().is_empty() {
                        warn!("Custom parse returned an empty img_path in content_list; treating it as none");
                        continue;
                    }
                    Self::ensure_safe_image_name(img_path)?;
                    let mapped_path = image_mapping.get(img_path).cloned().or_else(|| {
                        Self::basename_for_path(img_path).and_then(|basename| image_mapping.get(&basename).cloned())
                    });
                    let mapped_path = mapped_path.unwrap_or_else(|| img_path.to_string());
                    image_mapping.entry(img_path.to_string()).or_insert(mapped_path);
                }
            }
        }

        let image_mapping = Self::expand_image_mapping_aliases(image_mapping);
        let mut referenced_image_paths = Vec::new();
        for slice in &data.slices {
            for image_path in Self::extract_custom_image_refs(&slice.content) {
                if Self::lookup_image_mapping(&image_mapping, &image_path).is_none()
                    && resolve_image_storage_path(&image_path).is_some()
                    && !referenced_image_paths.iter().any(|existing| existing == &image_path)
                {
                    referenced_image_paths.push(image_path);
                }
            }
        }
        if let Some(full_content) = data.full_content.as_deref() {
            for image_path in Self::extract_custom_image_refs(full_content) {
                if Self::lookup_image_mapping(&image_mapping, &image_path).is_none()
                    && resolve_image_storage_path(&image_path).is_some()
                    && !referenced_image_paths.iter().any(|existing| existing == &image_path)
                {
                    referenced_image_paths.push(image_path);
                }
            }
        }

        let mut normalized_images = HashMap::new();
        for (image_name, image_base64) in images {
            let new_name = image_mapping
                .get(&image_name)
                .cloned()
                .or_else(|| Self::basename_for_path(&image_name).and_then(|name| image_mapping.get(&name).cloned()))
                .unwrap_or_else(|| image_name.clone());
            normalized_images.insert(new_name, image_base64);
        }

        let mut content_list = data.content_list;
        if let Some(items) = content_list.as_mut() {
            for item in items {
                if let Some(img_path) = item.img_path.as_deref() {
                    if img_path.trim().is_empty() {
                        item.img_path = None;
                    } else if let Some(new_path) = Self::lookup_image_mapping(&image_mapping, img_path) {
                        item.img_path = Some(new_path);
                    }
                }
            }
        }

        let slices = data
            .slices
            .into_iter()
            .map(|mut slice| {
                slice.content = Self::rewrite_custom_image_refs(&slice.content, &image_mapping);
                slice
            })
            .collect();
        let full_content = data.full_content.map(|content| Self::rewrite_custom_image_refs(&content, &image_mapping));
        let summary = data.summary.and_then(|summary| {
            let trimmed = summary.trim();
            if trimmed.is_empty() { None } else { Some(trimmed.to_string()) }
        });

        let mut image_paths = Vec::new();
        let mut seen = HashSet::new();
        for new_path in image_mapping.values() {
            let trimmed = new_path.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                image_paths.push(trimmed.to_string());
            }
        }
        for path in referenced_image_paths {
            let trimmed = path.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                image_paths.push(trimmed.to_string());
            }
        }

        Ok(NormalizedCustomParseData {
            slices,
            full_content,
            summary,
            images: normalized_images,
            content_list,
            image_paths,
        })
    }

    fn ensure_safe_image_name(image_name: &str) -> anyhow::Result<()> {
        anyhow::ensure!(
            resolve_image_storage_path(image_name).is_some(),
            "Custom parse returned unsafe image path: {:?}",
            image_name
        );
        Ok(())
    }

    fn lookup_image_mapping(mapping: &HashMap<String, String>, image_path: &str) -> Option<String> {
        mapping
            .get(image_path)
            .cloned()
            .or_else(|| Self::basename_for_path(image_path).and_then(|basename| mapping.get(&basename).cloned()))
    }

    fn basename_for_path(path: &str) -> Option<String> {
        std::path::Path::new(path).file_name().and_then(|name| name.to_str()).map(|name| name.to_string())
    }

    fn expand_image_mapping_aliases(mut mapping: HashMap<String, String>) -> HashMap<String, String> {
        let aliases: Vec<(String, String)> = mapping
            .iter()
            .filter_map(|(old_path, new_path)| {
                let basename = Self::basename_for_path(old_path)?;
                if basename == *old_path { None } else { Some((basename, new_path.clone())) }
            })
            .collect();
        for (alias, new_path) in aliases {
            mapping.entry(alias).or_insert(new_path);
        }
        mapping
    }

    fn extract_custom_image_refs(content: &str) -> Vec<String> {
        let api_re = regex::Regex::new(r"/api/v1/knowledge/files/([^\s'\)>]+)").expect("valid image reference regex");
        let markdown_re = regex::Regex::new(r"!\[[^\]]*\]\(([^)]+)\)").expect("valid markdown image regex");
        let mut refs = Vec::new();
        for cap in api_re.captures_iter(content) {
            if let Some(path) = cap.get(1).map(|m| m.as_str().trim()).filter(|path| !path.is_empty())
                && !refs.iter().any(|existing| existing == path)
            {
                refs.push(path.to_string());
            }
        }
        for cap in markdown_re.captures_iter(content) {
            let Some(path) = cap.get(1).map(|m| m.as_str().trim()).filter(|path| !path.is_empty()) else {
                continue;
            };
            if path.starts_with("http://") || path.starts_with("https://") || path.starts_with("data:") {
                continue;
            }
            let normalized = path.strip_prefix("/api/v1/knowledge/files/").unwrap_or(path).trim();
            if !normalized.is_empty() && !refs.iter().any(|existing| existing == normalized) {
                refs.push(normalized.to_string());
            }
        }
        refs
    }

    fn fallback_rewrite_custom_image_refs(content: &str, mapping: &HashMap<String, String>) -> String {
        let mut rewritten = content.to_string();
        let mut pairs: Vec<(&String, &String)> = mapping.iter().collect();
        pairs.sort_by_key(|(right, _)| std::cmp::Reverse(right.len()));
        for (old_path, new_path) in pairs {
            rewritten = rewritten.replace(
                &format!("/api/v1/knowledge/files/{}", old_path),
                &format!("/api/v1/knowledge/files/{}", new_path),
            );
            rewritten = rewritten.replace(&format!("]({})", old_path), &format!("]({})", new_path));
        }
        rewritten
    }

    fn rewrite_custom_image_refs(content: &str, mapping: &HashMap<String, String>) -> String {
        if mapping.is_empty() || content.is_empty() {
            return content.to_string();
        }

        let mut patterns = Vec::with_capacity(mapping.len() * 2);
        let mut replacements = Vec::with_capacity(mapping.len() * 2);
        for (old_path, new_path) in mapping {
            patterns.push(format!("/api/v1/knowledge/files/{old_path}"));
            replacements.push(format!("/api/v1/knowledge/files/{new_path}"));
            patterns.push(format!("]({old_path})"));
            replacements.push(format!("]({new_path})"));
        }

        match AhoCorasick::builder().match_kind(MatchKind::LeftmostLongest).build(&patterns) {
            Ok(ac) => ac.replace_all(content, &replacements),
            Err(e) => {
                warn!("Failed to build aho-corasick automaton: {e}, fallback to loop");
                Self::fallback_rewrite_custom_image_refs(content, mapping)
            }
        }
    }

    async fn call_custom_parse_api(&self, file: &File, custom_url: &str) -> anyhow::Result<CustomParseData> {
        let mime_type = mime_guess::from_path(&file.filename).first_or_octet_stream().essence_str().to_string();
        let file_part = stream_file_part(&file.path, &file.filename, &mime_type).await?;
        let form = multipart::Form::new().part("file", file_part);

        let client = self.services_http_client()?;
        let response = client.post(custom_url).multipart(form).send().await?;
        let response_url = response.url().to_string();
        let status = response.status();
        let request_id =
            response.headers().get("x-request-id").and_then(|v| v.to_str().ok()).unwrap_or("-").to_string();
        let body_bytes = response.bytes().await?;
        if !status.is_success() {
            return Err(anyhow::anyhow!(
                "Custom parse API failed (status={}, url={}, request_id={}, body_len={}): {}",
                status.as_u16(),
                response_url,
                request_id,
                body_bytes.len(),
                summarize_http_body(&body_bytes)
            ));
        }

        let parsed: CustomParseResponse = serde_json::from_slice(&body_bytes).map_err(|e| {
            anyhow::anyhow!(
                "Custom parse API response decode failed (status={}, url={}, body_len={}): {} - {}",
                status.as_u16(),
                response_url,
                body_bytes.len(),
                e,
                summarize_http_body(&body_bytes)
            )
        })?;

        if parsed.code != 200 {
            let msg = if parsed.message.is_empty() { "<empty message>" } else { parsed.message.as_str() };
            return Err(anyhow::anyhow!(
                "Custom parse API returned error code={} message={} url={}",
                parsed.code,
                msg,
                response_url
            ));
        }

        let data = parsed.data.ok_or_else(|| anyhow::anyhow!("Custom parse API returned empty data"))?;
        if data.slices.is_empty() && data.summary.as_deref().unwrap_or("").trim().is_empty() {
            return Err(anyhow::anyhow!("Custom parse API returned empty slices and summary"));
        }

        Ok(data)
    }

    async fn save_custom_slices(
        &self, file: &File, slices: &[CustomSlice], full_content: Option<&str>, summary: Option<&str>,
        timing: Option<&mut ParseTimingCtx>,
    ) -> anyhow::Result<()> {
        if !self.ensure_file_exists(file.id, "before writing custom slices").await? {
            return Ok(());
        }

        let derived_full_content = match full_content {
            Some(content) if !content.trim().is_empty() => content.to_string(),
            _ => {
                let mut combined = String::new();
                for (idx, slice) in slices.iter().enumerate() {
                    if idx > 0 {
                        combined.push_str("\n\n");
                    }
                    combined.push_str(&slice.content);
                }
                combined
            }
        };

        let wrapped: Vec<SliceWithPositions> = slices
            .iter()
            .map(|slice| {
                let content = slice.content.clone();
                SliceWithPositions {
                    content,
                    positions: slice.positions.clone(),
                    is_image: content_looks_like_image_reference(&slice.content),
                }
            })
            .collect();
        let embeddings = vec![None; wrapped.len()];
        self.finish_file_processing(
            file,
            wrapped,
            embeddings,
            &derived_full_content,
            "Custom parse processed successfully",
            summary,
            timing,
        )
        .await
    }

    async fn insert_custom_pdf_contents(
        &self, file_id: i64, content_list: &[ContentItem], timing: Option<&mut ParseTimingCtx>,
    ) -> anyhow::Result<()> {
        let valid_content_items: Vec<ContentItem> =
            content_list.iter().filter(|item| item.typ != "discarded").cloned().collect();
        timed_step_opt(timing, "custom_write_pdf_contents", async {
            let rows = Self::content_items_to_pdf_rows(&valid_content_items);
            crate::pdf_content::write(file_id, &rows).await
        })
        .await
    }

    fn content_items_to_pdf_rows(items: &[ContentItem]) -> Vec<PdfContentRow> {
        items
            .iter()
            .map(|item| PdfContentRow {
                page_idx: item.page_idx,
                bbox: if item.bbox.is_empty() { None } else { serde_json::to_string(&item.bbox).ok() },
                text: item.text.clone(),
                text_level: item.text_level,
                img_path: item.img_path.clone(),
                table_body: item.table_body.clone(),
            })
            .collect()
    }

    async fn save_custom_images(
        &self, images: &HashMap<String, String>, timing: Option<&mut ParseTimingCtx>,
    ) -> anyhow::Result<()> {
        timed_step_opt(timing, "custom_save_images", async {
            let cfg = config::get();
            fs::create_dir_all(&cfg.storage.images_path).await?;
            info!("custom image count: {}", images.len());
            for (img_name, img_base64) in images {
                let payload = match img_base64.find("base64,") {
                    Some(idx) => &img_base64[idx + "base64,".len()..],
                    None => img_base64.as_str(),
                };
                let preview: String = payload.chars().take(32).collect();
                debug!("Decoding custom image {} (len={}, preview=\"{}\")", img_name, payload.len(), preview);
                let bytes = STANDARD.decode(payload).map_err(|err| {
                    error!(
                        "Failed to decode custom image {} (len={}, preview=\"{}\"): {}",
                        img_name,
                        payload.len(),
                        preview,
                        err
                    );
                    anyhow::anyhow!(err)
                })?;
                let Some(image_path) = resolve_image_storage_path(img_name) else {
                    anyhow::bail!("Custom parse returned unsafe image path: {:?}", img_name);
                };
                if let Some(parent) = std::path::Path::new(&image_path).parent() {
                    fs::create_dir_all(parent).await?;
                }
                fs::write(image_path, bytes).await?;
            }
            Ok(())
        })
        .await
    }

    /// 调用外部服务将 Word/PPT 文档转换为 PDF
    async fn convert_office_to_pdf(&self, file: &File) -> anyhow::Result<std::path::PathBuf> {
        let cfg = config::get();
        let pdf_dir = std::path::Path::new(&cfg.storage.pdf_path);
        fs::create_dir_all(pdf_dir).await?;

        let pdf_filename = format!("{}.pdf", file.id);
        let stored_pdf_path = pdf_dir.join(&pdf_filename);
        let temp_pdf_path = pdf_dir.join(format!(".{}.pdf.tmp", file.id));
        let mime_type = mime_guess::from_path(&file.filename).first_or_octet_stream().essence_str().to_string();
        let office_convert_url = Some(config::get().services.office_convert_url.clone())
            .filter(|url| !url.trim().is_empty())
            .ok_or_else(|| anyhow::anyhow!("file_parse.office_convert_url is not configured"))?;
        let mut convert_url = reqwest::Url::parse(&office_convert_url)?;
        if !convert_url.query_pairs().any(|(key, _)| key == "target_format") {
            convert_url.query_pairs_mut().append_pair("target_format", "pdf");
        }

        let mut last_error: Option<String> = None;
        for attempt in 0..2 {
            // 每次重试重新打开文件流，避免流式 body 不可复用。
            let file_part = stream_file_part(&file.path, &file.filename, &mime_type).await?;
            let form = multipart::Form::new().part("file", file_part);

            let client = self.services_http_client()?;
            let mut response = match client.post(convert_url.clone()).multipart(form).send().await {
                Ok(response) => response,
                Err(err) => {
                    last_error = Some(format!("Office convert API request failed (url={}): {}", convert_url, err));
                    if attempt == 0 {
                        warn!(
                            "Office convert API request failed, retrying in 3s: {}",
                            last_error.as_deref().unwrap_or("unknown error")
                        );
                        time::sleep(Duration::from_secs(3)).await;
                    }
                    continue;
                }
            };

            let response_url = response.url().to_string();
            let status = response.status();
            let body_len = stream_response_to_file(&mut response, &temp_pdf_path).await?;
            if !status.is_success() {
                let body_text = summarize_file_start(&temp_pdf_path).await;
                last_error = Some(format!(
                    "Office convert API failed (status={}, url={}, body_len={}): {}",
                    status.as_u16(),
                    response_url,
                    body_len,
                    body_text
                ));
            } else if body_len == 0 {
                last_error = Some(format!("Office convert API returned empty PDF body (url={})", response_url));
            } else if !file_starts_with(&temp_pdf_path, b"%PDF-").await {
                let body_text = summarize_file_start(&temp_pdf_path).await;
                last_error = Some(format!(
                    "Office convert API returned non-PDF body (status={}, url={}, body_len={}): {}",
                    status.as_u16(),
                    response_url,
                    body_len,
                    body_text
                ));
            } else {
                fs::rename(&temp_pdf_path, &stored_pdf_path).await?;
                return Ok(stored_pdf_path);
            }

            let _ = fs::remove_file(&temp_pdf_path).await;
            if attempt == 0 {
                warn!(
                    "Office convert API failed, retrying in 3s: {}",
                    last_error.as_deref().unwrap_or("unknown error")
                );
                time::sleep(Duration::from_secs(3)).await;
            }
        }

        let error_msg = last_error.unwrap_or_else(|| "unknown error".to_string());
        Err(anyhow::anyhow!("Failed to convert office document to PDF: {}", error_msg))
    }

    /// 将 Word/PPT 文档转换为 PDF 并处理
    async fn convert_office_to_pdf_and_process(
        &self, file: &File, mut timing: Option<&mut ParseTimingCtx>,
    ) -> anyhow::Result<()> {
        let stored_pdf_path =
            timed_step_opt(timing.as_deref_mut(), "convert_office_to_pdf", self.convert_office_to_pdf(file)).await?;

        // 创建临时 File 结构用于处理 PDF
        let mut temp_file = file.clone();
        temp_file.path = stored_pdf_path.to_string_lossy().to_string();
        temp_file.filename = format!("{}.pdf", file.id);

        // 使用 process_pdf_file 处理转换后的 PDF
        self.process_pdf_file(&temp_file, None, false, timing).await
    }

    /// 处理 Excel 文件，按 sheet+行 生成切片
    async fn process_excel_file(&self, file: &File, mut timing: Option<&mut ParseTimingCtx>) -> anyhow::Result<()> {
        if !self.ensure_file_exists(file.id, "excel processing start").await? {
            return Ok(());
        }
        info!("Processing Excel file: {}", file.filename);

        let slices =
            timed_step_opt(timing.as_deref_mut(), "parse_excel", async { self.parse_excel_to_slices(file).await })
                .await?;

        if slices.is_empty() {
            timed_step_opt(timing.as_deref_mut(), "finalize_empty_excel", async {
                let sql = "UPDATE files SET status = 1, parse_run_id = NULL, log = ?, updated_at = strftime('%s','now') WHERE id = ?";
                sqlx::query(sql).bind("Excel processed successfully (empty)").bind(file.id).execute(&self.pool).await?;
                crate::file_content::delete(file.id).await?;
                Ok(())
            })
            .await?;
            self.maybe_enqueue_wiki(file).await;
            return Ok(());
        }

        let slice_count = slices.len();
        let full_content = slices.iter().map(|s| s.content.as_str()).collect::<Vec<_>>().join("\n\n");
        let embeddings = vec![None; slice_count];
        self.finish_file_processing(
            file,
            slices,
            embeddings,
            &full_content,
            "Excel processed successfully",
            None,
            timing,
        )
        .await
    }

    /// 解析 Excel 文件，按 sheet+行 生成切片
    async fn parse_excel_to_slices(&self, file: &File) -> anyhow::Result<Vec<SliceWithPositions>> {
        // calamine 打开/解析 Excel 是同步阻塞的 CPU+IO，放到阻塞线程池，避免阻塞 async 运行时
        let path = file.path.clone();
        let file_id = file.id;
        tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<SliceWithPositions>> {
            use calamine::{Reader, open_workbook_auto};

            let path = std::path::Path::new(&path);
            let mut workbook: calamine::Sheets<std::io::BufReader<std::fs::File>> =
                open_workbook_auto(path).map_err(|e| anyhow::anyhow!("Failed to open Excel file: {}", e))?;

            let mut slices = Vec::new();
            let sheet_names = workbook.sheet_names().to_vec();

            for (sheet_idx, sheet_name) in sheet_names.iter().enumerate() {
                let range = match workbook.worksheet_range(sheet_name) {
                    Ok(r) => r,
                    Err(e) => {
                        warn!("Failed to read sheet '{}' in file {}: {}", sheet_name, file_id, e);
                        continue;
                    }
                };

                let rows: Vec<_> = range.rows().collect();
                if rows.len() < 2 {
                    continue;
                }

                let header: Vec<String> = rows[0]
                    .iter()
                    .enumerate()
                    .map(|(col_idx, cell)| {
                        let s = cell.to_string().trim().to_string();
                        if s.is_empty() { format!("列{}", col_idx + 1) } else { s }
                    })
                    .collect();

                for (row_idx, row) in rows.iter().enumerate().skip(1) {
                    let mut lines = Vec::new();
                    let mut has_data = false;

                    for (col_idx, cell) in row.iter().enumerate() {
                        let value = cell.to_string().trim().to_string();
                        if !value.is_empty() {
                            let header_label =
                                header.get(col_idx).cloned().unwrap_or_else(|| format!("列{}", col_idx + 1));
                            lines.push(format!("{}: {}", header_label, value));
                            has_data = true;
                        }
                    }

                    if !has_data {
                        continue;
                    }

                    let mut content = format!("Sheet: {}\n", sheet_name);
                    content.push_str(&lines.join("\n"));

                    let positions = vec![SlicePosition {
                        page_idx: sheet_idx as i32,
                        bbox: [0.0; 4],
                        sheet_name: Some(sheet_name.clone()),
                        row_num: Some((row_idx + 1) as i32),
                    }];

                    slices.push(SliceWithPositions { content, positions, is_image: false });
                }
            }

            Ok(slices)
        })
        .await?
    }

    /// 处理 PDF 文件，调用 MinerU API
    async fn process_image_file(
        &self, file: &File, image_embedding: Option<Arc<Vec<f32>>>, mut timing: Option<&mut ParseTimingCtx>,
    ) -> anyhow::Result<()> {
        if !self.ensure_file_exists(file.id, "image processing start").await? {
            return Ok(());
        }

        let description = match timed_step_opt(
            timing.as_deref_mut(),
            "parse_image",
            image_parse::parse_image_file(Path::new(&file.path), &file.filename, None),
        )
        .await
        {
            Ok(response) => {
                if !response.description.trim().is_empty()
                    && let Err(err) = image_description::save(
                        &self.pool,
                        file.id,
                        &file.filename,
                        &response.description,
                        &response.raw_response,
                        "upload",
                    )
                    .await
                {
                    warn!("Failed to save image description for {}: {}", file.filename, err);
                }
                response.description
            }
            Err(err) => {
                warn!("Failed to parse image {}: {}", file.filename, err);
                String::new()
            }
        };

        let image_ref = format!("![{}](/api/v1/knowledge/files/{})", file.filename, file.filename);
        let full_content =
            if description.trim().is_empty() { image_ref } else { format!("{}\n{}", image_ref, description.trim()) };
        let slices = vec![SliceWithPositions { content: full_content.clone(), positions: vec![], is_image: true }];
        self.finish_file_processing(
            file,
            slices,
            vec![image_embedding],
            &full_content,
            "Image processed successfully",
            None,
            timing,
        )
        .await
    }

    /// 处理 PDF 文件，调用 MinerU API
    async fn process_pdf_file(
        &self, file: &File, image_embedding: Option<Arc<Vec<f32>>>, is_image: bool,
        mut timing: Option<&mut ParseTimingCtx>,
    ) -> anyhow::Result<()> {
        if !self.ensure_file_exists(file.id, "pdf processing start").await? {
            return Ok(());
        }
        info!("Processing PDF file: {}", file.filename);

        let existing_rows = timed_step_opt(timing.as_deref_mut(), "pdf_existing_content_check", async {
            crate::pdf_content::read(file.id).await
        })
        .await?;

        let mut content_list: Vec<ContentItem>;
        let mut mineru_images: HashMap<String, String> = HashMap::new();

        if !existing_rows.is_empty()
            && existing_rows.iter().any(|row| row.bbox.as_deref().is_some_and(|v| !v.is_empty()))
        {
            info!("Found existing PDF contents for file {}, skipping MinerU API call", file.id);

            content_list = timed_step_opt(timing.as_deref_mut(), "load_existing_pdf_content", async {
                let content_list = existing_rows
                    .iter()
                    .map(|row| {
                        let typ = if row.text.is_some() {
                            "text".to_string()
                        } else if row.img_path.is_some() {
                            "image".to_string()
                        } else if row.table_body.is_some() {
                            "table".to_string()
                        } else {
                            "unknown".to_string()
                        };

                        let bbox = row
                            .bbox
                            .as_ref()
                            .and_then(|bbox| serde_json::from_str::<Vec<f32>>(bbox).ok())
                            .unwrap_or_default();

                        ContentItem {
                            typ,
                            bbox,
                            page_idx: row.page_idx,
                            text: row.text.clone(),
                            text_level: row.text_level,
                            text_format: None,
                            img_path: row.img_path.clone(),
                            image_caption: None,
                            table_body: row.table_body.clone(),
                            table_caption: None,
                        }
                    })
                    .collect();
                Ok(content_list)
            })
            .await?;
        } else {
            // 没有数据，调用 MinerU API
            let mineru_result = self.call_mineru_api(file, is_image, timing.as_deref_mut()).await?;
            mineru_images = mineru_result.images.clone();
            if mineru_result.content_list.trim().is_empty() {
                anyhow::bail!("MinerU returned an empty content_list for file {}", file.id);
            }
            content_list = timed_step_opt(timing.as_deref_mut(), "parse_mineru_content_list", async {
                Ok(serde_json::from_str(&mineru_result.content_list)?)
            })
            .await?;
            if !self.ensure_file_exists(file.id, "before writing pdf contents").await? {
                return Ok(());
            }

            // 提取文本内容并过滤掉 discarded 项
            let valid_content_items: Vec<ContentItem> =
                content_list.iter().filter(|item| item.typ != "discarded").cloned().collect();

            // 只有在有有效内容时才插入数据库
            if !valid_content_items.is_empty() {
                timed_step_opt(timing.as_deref_mut(), "write_pdf_contents", async {
                    let rows = Self::content_items_to_pdf_rows(&valid_content_items);
                    crate::pdf_content::write(file.id, &rows).await
                })
                .await?;
            }

            // 保存图片到本地
            timed_step_opt(timing.as_deref_mut(), "save_mineru_images", async {
                let cfg = config::get();
                fs::create_dir_all(&cfg.storage.images_path).await?;
                info!("image count: {}", mineru_result.images.len());
                info!("images: {:?}", mineru_result.images.keys());
                for (img_name, img_base64) in &mineru_result.images {
                    // 保存图片，如果以 data:image/jpeg;base64, 开头就去掉，没有也不报错
                    let base64_marker = "base64,";
                    let (prefix, payload) = match img_base64.find(base64_marker) {
                        Some(idx) => {
                            (&img_base64[..idx + base64_marker.len()], &img_base64[idx + base64_marker.len()..])
                        }
                        None => ("(raw)", img_base64.as_str()),
                    };
                    let preview: String = payload.chars().take(32).collect();
                    debug!(
                        "Decoding mineru image {} for file {} (prefix={}, len={}, preview=\"{}\")",
                        img_name,
                        file.id,
                        prefix,
                        payload.len(),
                        preview
                    );
                    let bytes = STANDARD.decode(payload).map_err(|err| {
                        error!(
                            "Failed to decode mineru image {} for file {} (prefix={}, len={}, preview=\"{}\"): {}",
                            img_name,
                            file.id,
                            prefix,
                            payload.len(),
                            preview,
                            err
                        );
                        anyhow::anyhow!(err)
                    })?;
                    // 图片名来自外部服务响应，必须校验，防止 `../` 之类的路径穿越。
                    let Some(image_path) = resolve_image_storage_path(img_name) else {
                        anyhow::bail!("MinerU returned unsafe image path: {:?}", img_name);
                    };
                    if let Some(parent) = std::path::Path::new(&image_path).parent() {
                        fs::create_dir_all(parent).await?;
                    }
                    fs::write(image_path, bytes).await?;
                }
                Ok(())
            })
            .await?;
        }

        // 图片文本化：解析 MinerU/历史图片，持久化描述并 enrich content_list。
        let image_names: Vec<String> = content_list
            .iter()
            .filter_map(|item| if item.typ == "image" { item.img_path.clone() } else { None })
            .collect();
        let mut desc_map = if existing_rows.is_empty() {
            parse_images_to_descriptions(&self.pool, file.id, &mineru_images, "mineru").await?
        } else {
            load_or_parse_image_descriptions(&self.pool, file.id, &image_names, "existing").await?
        };

        // 上传的图片文件本身也需要被文本化，并生成一个图片切片。
        if is_image && config::get().services.image_parse_mode != "none" && !file.filename.is_empty() {
            if !desc_map.contains_key(&file.filename) {
                match image_parse::parse_image_file(Path::new(&file.path), &file.filename, None).await {
                    Ok(resp) => {
                        if let Err(err) = image_description::save(
                            &self.pool,
                            file.id,
                            &file.filename,
                            &resp.description,
                            &resp.raw_response,
                            "upload",
                        )
                        .await
                        {
                            warn!("Failed to save upload image description for {}: {}", file.filename, err);
                        }
                        desc_map.insert(file.filename.clone(), resp.description);
                    }
                    Err(err) => warn!("Failed to parse upload image {}: {}", file.filename, err),
                }
            }
            if !content_list.iter().any(|item| item.typ == "image" && item.img_path.as_deref() == Some(&file.filename))
            {
                content_list.push(ContentItem {
                    typ: "image".to_string(),
                    bbox: vec![],
                    page_idx: 0,
                    text: None,
                    text_level: None,
                    text_format: None,
                    img_path: Some(file.filename.clone()),
                    image_caption: None,
                    table_body: None,
                    table_caption: None,
                });
            }
        }

        // 构建全文与切片均为 CPU 密集操作，合并放到阻塞线程池执行，避免阻塞异步运行时。
        // content_list 在此之后不再使用，直接移入闭包。
        let slice_type = file.slice_type.clone();
        let (full_content, slices) = timed_step_opt(timing.as_deref_mut(), "slice_build", async {
            tokio::task::spawn_blocking(move || -> anyhow::Result<(String, Vec<SliceWithPositions>)> {
                let (full_content, full_segments) = Self::build_full_content_and_segments(&content_list);
                let slices = match slice_type.as_str() {
                    "fixed" => Self::fixed_slice_content_with_positions(&full_content, &full_segments),
                    "paragraph" => Self::paragraph_slices(&full_content, &full_segments),
                    // smart、空值和未知类型统一使用结构化智能切片。
                    _ => Self::smart_slice_content_with_positions(&content_list)?,
                };
                Ok((full_content, slices))
            })
            .await
            .map_err(|e| anyhow::anyhow!("slice task failed: {e}"))?
        })
        .await?;

        if !self.ensure_file_exists(file.id, "before writing slices").await? {
            return Ok(());
        }

        let slice_count = slices.len();
        let embeddings = vec![image_embedding.clone(); slice_count];
        self.finish_file_processing(file, slices, embeddings, &full_content, "PDF processed successfully", None, timing)
            .await
    }

    async fn call_mineru_api(
        &self, file: &File, is_image: bool, mut timing: Option<&mut ParseTimingCtx>,
    ) -> anyhow::Result<Result> {
        let services = &config::get().services;
        let max_pages = services.mineru_max_pages;
        // 官方精准 API 单任务最多 200 页：本地配置为 0（不限制）时按 200 分页，否则取两者较小值
        let effective_max_pages = if services.mineru_official_enabled() {
            if max_pages == 0 {
                crate::mineru_official::OFFICIAL_MAX_PAGES
            } else {
                max_pages.min(crate::mineru_official::OFFICIAL_MAX_PAGES)
            }
        } else {
            max_pages
        };

        if !is_image && effective_max_pages > 0 {
            // lopdf 解析整个 PDF 是同步阻塞操作（仅用于获取页数），放到阻塞线程池
            let path = file.path.clone();
            let page_count =
                tokio::task::spawn_blocking(move || Document::load(&path).map(|doc| doc.get_pages().len())).await?;
            match page_count {
                Ok(total_pages) => {
                    if total_pages > effective_max_pages {
                        return timed_step_opt(timing.as_deref_mut(), "mineru_api_in_ranges", async {
                            self.call_mineru_api_in_ranges(file, total_pages, effective_max_pages).await
                        })
                        .await;
                    }
                }
                Err(e) => {
                    warn!(
                        "Failed to read PDF page count for {}: {}, falling back to single MinerU request",
                        file.filename, e
                    );
                }
            }
        }

        timed_step_opt(timing, "mineru_api", async {
            self.call_mineru_api_with_path(&file.path, file.id, &file.filename, is_image, None, None).await
        })
        .await
    }

    async fn call_mineru_api_in_ranges(
        &self, file: &File, total_pages: usize, max_pages: usize,
    ) -> anyhow::Result<Result> {
        let total_parts = total_pages.div_ceil(max_pages);
        info!(
            "PDF {} has {} pages, calling MinerU in {} ranges (max {} pages per range)",
            file.filename, total_pages, total_parts, max_pages
        );

        let mut merged_items: Vec<ContentItem> = Vec::new();
        let mut merged_images: HashMap<String, String> = HashMap::new();

        for (part_index, range_start) in (0..total_pages).step_by(max_pages).enumerate() {
            let range_end = std::cmp::min(range_start + max_pages, total_pages) - 1;
            let chunk_filename = format!("{}_part_{}.pdf", file.filename, part_index + 1);

            let chunk_result = self
                .call_mineru_api_with_path(
                    &file.path,
                    file.id,
                    &chunk_filename,
                    false,
                    Some(range_start),
                    Some(range_end),
                )
                .await?;
            if chunk_result.content_list.trim().is_empty() {
                anyhow::bail!(
                    "MinerU returned an empty content_list for {} (pages {}-{})",
                    file.filename,
                    range_start,
                    range_end
                );
            }
            let mut chunk_items: Vec<ContentItem> = serde_json::from_str(&chunk_result.content_list)?;

            let image_prefix = format!("part{}_", part_index + 1);
            let min_page_idx = chunk_items.iter().map(|item| item.page_idx).min();
            let needs_offset = min_page_idx.is_some_and(|min| min < range_start as i32);
            for item in &mut chunk_items {
                if needs_offset {
                    item.page_idx += range_start as i32;
                }
                if let Some(img_path) = item.img_path.as_deref() {
                    item.img_path = Some(Self::prefix_image_path(img_path, &image_prefix));
                }
            }

            for (img_name, img_base64) in chunk_result.images {
                let prefixed = Self::prefix_image_path(&img_name, &image_prefix);
                merged_images.insert(prefixed, img_base64);
            }

            merged_items.extend(chunk_items);
        }

        let content_list = serde_json::to_string(&merged_items)?;
        Ok(Result { content_list, images: merged_images })
    }

    /// 维护「图片 -> 归属文件」索引，供 `/files/images/{filename}` 做权限判定。
    /// 失败只告警：索引缺失最多导致该图片暂时不可访问，不应该让整个解析失败。
    async fn sync_file_images(&self, file_id: i64) {
        if let Err(err) = crate::api::sync_file_images(&self.pool, file_id).await {
            warn!("Failed to sync file_images for file {}: {}", file_id, err);
        }
    }

    fn prefix_image_path(img_path: &str, prefix: &str) -> String {
        match img_path.rsplit_once('/') {
            Some((dir, name)) => format!("{}/{}{}", dir, prefix, name),
            None => format!("{}{}", prefix, img_path),
        }
    }

    async fn call_mineru_api_with_path(
        &self, file_path: &str, file_id: i64, filename: &str, is_image: bool, start_page: Option<usize>,
        end_page: Option<usize>,
    ) -> anyhow::Result<Result> {
        let services = &config::get().services;
        if services.mineru_official_enabled() {
            let settings = crate::mineru_official::OfficialSettings::from_services(services)?;
            let page_range = match (start_page, end_page) {
                (Some(start), Some(end)) => Some((start, end)),
                _ => None,
            };
            let client = self.services_http_client()?;
            let output = crate::mineru_official::parse_document(
                &client,
                &settings,
                &crate::mineru_official::OfficialParseInput { file_path, file_id, filename, page_range },
            )
            .await?;
            return Ok(Result { content_list: output.content_list_json, images: output.images });
        }
        let mineru_url = Some(services.mineru_url.clone())
            .filter(|url| !url.trim().is_empty())
            .ok_or_else(|| anyhow::anyhow!("file_parse.mineru_url is not configured"))?;
        let mineru_url = mineru_url.trim_end_matches('/');

        let client = self.services_http_client()?;
        if mineru_url.ends_with("/file_parse") {
            // 构建 multipart form
            let mime_type = if is_image {
                mime_guess::from_path(filename).first_or_octet_stream().essence_str().to_string()
            } else {
                "application/pdf".to_string()
            };

            let file_part = stream_file_part(file_path, filename, &mime_type).await?;
            let mut form = multipart::Form::new()
                .text("return_middle_json", "false")
                .text("return_model_output", "false")
                .text("return_md", "false")
                .text("return_images", "true")
                .text("parse_method", "auto")
                .text("lang_list", "ch")
                .text("output_dir", "")
                .text("server_url", "string")
                .text("return_content_list", "true")
                .text("backend", "pipeline")
                .text("table_enable", "true")
                .text("response_format_zip", "false")
                .text("formula_enable", "true")
                .part("files", file_part);
            let start_page_id = start_page.unwrap_or(0);
            let end_page_id = end_page.map(|v| v.to_string()).unwrap_or_else(|| "99999".to_string());
            form = form.text("start_page_id", start_page_id.to_string()).text("end_page_id", end_page_id);

            // 调用 MinerU API
            let response = client.post(mineru_url).multipart(form).send().await?;
            let status = response.status();
            let body_bytes = response.bytes().await?;
            if !status.is_success() {
                let error_text = String::from_utf8_lossy(&body_bytes);
                return Err(anyhow::anyhow!("MinerU API failed: {}", error_text));
            }

            let mineru_result = mineru_result_from_body(&body_bytes)?;
            return Ok(mineru_result);
        }

        let mut url = reqwest::Url::parse(mineru_url)?;
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("backend", "pipeline");
            query.append_pair("method", "auto");
            query.append_pair("lang", "ch");
            query.append_pair("start_page", &start_page.unwrap_or(0).to_string());
            if let Some(end_page) = end_page {
                query.append_pair("end_page", &end_page.to_string());
            }
            query.append_pair("formula_enable", "true");
            query.append_pair("table_enable", "true");
        }

        let mime_type = mime_guess::from_path(filename).first_or_octet_stream().essence_str().to_string();
        let file_part = stream_file_part(file_path, filename, &mime_type).await?;
        let form = multipart::Form::new().part("file", file_part);

        let response = client.post(url.clone()).multipart(form).send().await?;
        if !response.status().is_success() {
            let error_text = response.text().await?;
            return Err(anyhow::anyhow!("MinerU API failed: {}", error_text));
        }

        let analyze_response: AnalyzePdfResponse = response.json().await?;
        if analyze_response.code != 200 {
            return Err(anyhow::anyhow!("MinerU API failed: {}", analyze_response.message));
        }

        let Some(data) = analyze_response.data else {
            return Err(anyhow::anyhow!("MinerU API returned empty data"));
        };

        let host = url.host_str().ok_or_else(|| anyhow::anyhow!("MinerU API URL missing host"))?;
        let origin = if let Some(port) = url.port() {
            format!("{}://{}:{}", url.scheme(), host, port)
        } else {
            format!("{}://{}", url.scheme(), host)
        };

        let mut content_list = data.content_list;

        // 去重收集需要下载的图片（filename -> url）
        let mut to_download: HashMap<String, String> = HashMap::new();
        for item in &content_list {
            let Some(img_path) = item.img_path.as_deref() else { continue };
            let filename = std::path::Path::new(img_path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(img_path)
                .to_string();
            to_download
                .entry(filename)
                .or_insert_with(|| format!("{}/output/{}", origin, img_path.trim_start_matches('/')));
        }

        // 并发下载图片（限制并发数，避免打爆 MinerU），各图片之间无依赖。
        use futures::stream::{StreamExt, TryStreamExt};
        let images: HashMap<String, String> =
            futures::stream::iter(to_download.into_iter().map(|(filename, image_url)| {
                let client = client.clone();
                async move {
                    let image_response = client.get(&image_url).send().await?;
                    if !image_response.status().is_success() {
                        let error_text = image_response.text().await?;
                        return Err(anyhow::anyhow!("MinerU image download failed: {}", error_text));
                    }
                    let image_bytes = image_response.bytes().await?;
                    let image_mime = mime_guess::from_path(&filename).first_or_octet_stream().essence_str().to_string();
                    let image_base64 = STANDARD.encode(image_bytes);
                    anyhow::Ok((filename, format!("data:{};base64,{}", image_mime, image_base64)))
                }
            }))
            .buffer_unordered(8)
            .try_collect()
            .await?;

        // 回填 img_path 为去掉目录的文件名
        for item in &mut content_list {
            if let Some(img_path) = item.img_path.as_deref() {
                let filename = std::path::Path::new(img_path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(img_path)
                    .to_string();
                item.img_path = Some(filename);
            }
        }

        let content_list_json = serde_json::to_string(&content_list)?;
        Ok(Result { content_list: content_list_json, images })
    }

    async fn read_text_file(path: &str, slice_type: &str) -> anyhow::Result<(String, Vec<String>)> {
        let content = tokio::fs::read_to_string(path).await?;
        let slice_type = slice_type.to_owned();
        tokio::task::spawn_blocking(move || {
            let slices = Self::slice_content(&content, &slice_type)?;
            Ok((content, slices))
        })
        .await?
    }

    /// 处理普通文本文件
    async fn process_text_file(&self, file: &File, mut timing: Option<&mut ParseTimingCtx>) -> anyhow::Result<()> {
        if !self.ensure_file_exists(file.id, "before reading text").await? {
            return Ok(());
        }
        let (content, slices) = timed_step_opt(timing.as_deref_mut(), "read_text_file", async {
            Self::read_text_file(&file.path, &file.slice_type).await
        })
        .await?;
        self.process_plain_text_content(file, content, slices, "Processing completed successfully", timing).await
    }

    async fn process_audio_file(&self, file: &File, mut timing: Option<&mut ParseTimingCtx>) -> anyhow::Result<()> {
        info!("Processing audio file: {}", file.filename);

        if !self.ensure_file_exists(file.id, "before reading audio").await? {
            return Ok(());
        }
        let mime_type = mime_guess::from_path(&file.filename).first_or_octet_stream().essence_str().to_string();
        let file_part = timed_step_opt(
            timing.as_deref_mut(),
            "open_audio_file",
            stream_file_part(&file.path, &file.filename, &mime_type),
        )
        .await?;

        let form = multipart::Form::new().part("file", file_part);

        let client = self.services_http_client()?;
        let audio_url = Some(config::get().services.audio_transcription_url.clone())
            .filter(|url| !url.trim().is_empty())
            .ok_or_else(|| anyhow::anyhow!("services.audio_transcription_url is not configured"))?;
        let mut req_builder = client.post(&audio_url).multipart(form);
        if let Some(key) = config::get().services.audio_transcription_key.clone()
            && !key.is_empty()
        {
            req_builder = req_builder.header("Authorization", format!("Bearer {}", key));
        }

        let response =
            timed_step_opt(timing.as_deref_mut(), "audio_transcription_api", async { Ok(req_builder.send().await?) })
                .await?;
        if !response.status().is_success() {
            let error_text = response.text().await?;
            return Err(anyhow::anyhow!("Audio transcription API failed: {}", error_text));
        }

        let AudioTranscriptionResponse { text, language } = response.json().await?;
        let log_message = if language.is_empty() {
            "Audio processed successfully".to_string()
        } else {
            format!("Audio processed successfully (language: {})", language)
        };

        let text = timed_step_opt(timing.as_deref_mut(), "audio_transcription", async { Ok(text) }).await?;
        let slices = timed_step_opt(timing.as_deref_mut(), "slice_build", async {
            let content_owned = text.clone();
            let slice_type = file.slice_type.clone();
            tokio::task::spawn_blocking(move || Self::slice_content(&content_owned, &slice_type))
                .await
                .map_err(|e| anyhow::anyhow!("slice_content task failed: {e}"))?
        })
        .await?;

        self.process_plain_text_content(file, text, slices, &log_message, timing).await
    }

    async fn process_plain_text_content(
        &self, file: &File, content: String, slices: Vec<String>, log_message: &str,
        timing: Option<&mut ParseTimingCtx>,
    ) -> anyhow::Result<()> {
        let wrapped: Vec<SliceWithPositions> = slices
            .into_iter()
            .map(|content| {
                let is_image = content_looks_like_image_reference(&content);
                SliceWithPositions { content, positions: vec![], is_image }
            })
            .collect();
        let embeddings = vec![None; wrapped.len()];
        self.finish_file_processing(file, wrapped, embeddings, &content, log_message, None, timing).await
    }

    /// 本轮解析是否仍然持有该文件。
    ///
    /// 失败清理发生在解析之后，期间用户可能已经重新解析、后台 worker 可能已经重新领取，
    /// 此时文件属于新一轮运行，旧运行不该再动它的数据。
    async fn owns_parse_run(&self, file: &File) -> anyhow::Result<bool> {
        let Some(parse_run_id) = file.parse_run_id.as_deref() else { return Ok(false) };
        let owned: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM files WHERE id = ? AND status = 2 AND parse_run_id = ?)",
        )
        .bind(file.id)
        .bind(parse_run_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(owned)
    }

    /// 标记文件处理失败。带 `parse_run_id` 守卫：只有本轮仍然是持有者时才写回失败状态，
    /// 否则会把新一轮运行刚写入的状态覆盖成失败（配合前面的清理还会删掉新数据）。
    async fn mark_file_failed(&self, file: &File, error_msg: &str) -> anyhow::Result<()> {
        let Some(parse_run_id) = file.parse_run_id.as_deref() else {
            warn!("File {} carries no parse_run_id; refusing to mark it failed", file.id);
            return Ok(());
        };
        let sql = "UPDATE files SET status = -1, parse_run_id = NULL, log = ?, updated_at = strftime('%s','now') \
                   WHERE id = ? AND status = 2 AND parse_run_id = ?";
        let updated =
            sqlx::query(sql).bind(error_msg).bind(file.id).bind(parse_run_id).execute(&self.pool).await?.rows_affected();
        if updated == 0 {
            warn!("File {} is no longer owned by parse run {}; skipping failure mark", file.id, parse_run_id);
        }
        Ok(())
    }

    async fn mark_file_storage_skipped(&self, file_id: i64) -> anyhow::Result<()> {
        let sql =
            "UPDATE files SET status = 3, parse_run_id = NULL, log = ?, updated_at = strftime('%s','now') WHERE id = ?";
        sqlx::query(sql).bind("Storage mode: not parsed").bind(file_id).execute(&self.pool).await?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn finish_file_processing(
        &self, file: &File, slices: Vec<SliceWithPositions>, embeddings: Vec<Option<Arc<Vec<f32>>>>,
        full_content: &str, log_message: &str, summary: Option<&str>, mut timing: Option<&mut ParseTimingCtx>,
    ) -> anyhow::Result<()> {
        if !self.ensure_file_exists(file.id, "before writing slices").await? {
            return Ok(());
        }
        let slice_count = slices.len();
        anyhow::ensure!(
            embeddings.len() == slice_count,
            "embeddings count {} does not match slice count {}",
            embeddings.len(),
            slice_count
        );

        let parse_run_id: String = sqlx::query_scalar(
            "SELECT parse_run_id FROM files WHERE id = ? AND status = 2 AND parse_run_id IS NOT NULL",
        )
        .bind(file.id)
        .fetch_one(&self.pool)
        .await?;

        let (search_docs, search_embeddings) = timed_step_opt(timing.as_deref_mut(), "insert_slices", async {
            let persisted = self.insert_slices_and_positions(file.id, &parse_run_id, slices).await?;
            let mut docs = Vec::with_capacity(persisted.len());
            let mut embs = Vec::with_capacity(persisted.len());
            for (idx, (id, content, is_image)) in persisted.into_iter().enumerate() {
                docs.push(tantivy_engine::Document::new(id, file.id, file.kb_id, content).with_is_image(is_image));
                embs.push(embeddings.get(idx).cloned().flatten());
            }
            Ok((docs, embs))
        })
        .await?;

        if !search_docs.is_empty() {
            timed_step_opt(timing.as_deref_mut(), "write_search_batch", async {
                self.search_engine.write_batch(search_docs, search_embeddings).await?;
                Ok(())
            })
            .await?;
        }

        if !self.ensure_file_exists(file.id, "before updating status").await? {
            return Ok(());
        }
        timed_step_opt(timing.as_deref_mut(), "publish_parse_artifact", async {
            let artifact_id = self.ensure_parse_artifact(file, full_content, summary, None).await?;
            self.adopt_existing_artifact_if_needed(file, artifact_id, full_content, summary).await?;
            Ok(())
        })
        .await?;
        let normalized_summary = summary.and_then(|value| {
            let trimmed = value.trim();
            if trimmed.is_empty() { None } else { Some(trimmed.to_string()) }
        });
        timed_step_opt(timing.as_deref_mut(), "write_summary_index", async {
            self.persist_file_summary(file.id, file.kb_id, normalized_summary.as_deref()).await
        })
        .await?;
        timed_step_opt(timing.as_deref_mut(), "finalize_file_status", async {
            let sql = "UPDATE files SET status = 1, parse_run_id = NULL, log = ?, summary = ?, updated_at = strftime('%s','now') \
                       WHERE id = ? AND status = 2 AND parse_run_id = ?";
            let updated = sqlx::query(sql)
                .bind(log_message)
                .bind(normalized_summary.as_deref())
                .bind(file.id)
                .bind(&parse_run_id)
                .execute(&self.pool)
                .await?
                .rows_affected();
            anyhow::ensure!(updated == 1, "parse run for file {} is no longer current", file.id);
            crate::file_content::write(file.id, full_content).await?;
            Ok(())
        })
        .await?;

        info!("File {} processed successfully with {} slices", file.id, slice_count);

        self.sync_file_images(file.id).await;
        self.search_engine.reload_readers()?;

        timed_step_opt(timing.as_deref_mut(), "build_knowledge_graph", async {
            self.maybe_build_knowledge_graph(file).await;
            Ok(())
        })
        .await?;

        timed_step_opt(timing, "enqueue_wiki", async {
            self.maybe_enqueue_wiki(file).await;
            Ok(())
        })
        .await?;

        Ok(())
    }

    /// 返回每个 slice 的 (id, content, is_image) 供后续构建搜索文档使用。
    async fn insert_slices_and_positions(
        &self, file_id: i64, parse_run_id: &str, slices: Vec<SliceWithPositions>,
    ) -> anyhow::Result<Vec<(i64, String, bool)>> {
        if slices.is_empty() {
            return Ok(Vec::new());
        }
        // 每批最多 500 条 slice 一个事务，避免长时间持有 SQLite 写锁阻塞其他写操作
        const SLICE_TX_BATCH: usize = 500;
        let mut persisted: Vec<(i64, String, bool)> = Vec::with_capacity(slices.len());
        for (chunk_idx, slice_chunk) in slices.chunks(SLICE_TX_BATCH).enumerate() {
            let mut tx = self.pool.begin().await?;
            let mut chunk_persisted: Vec<(i64, String, bool)> = Vec::with_capacity(slice_chunk.len());
            let mut position_rows: Vec<(i64, SlicePosition)> = Vec::new();
            let binds_per_row = 4_usize;
            let max_vars = 999_usize;
            let batch_size = std::cmp::max(1, max_vars / binds_per_row);
            for (insert_chunk_idx, insert_chunk) in slice_chunk.chunks(batch_size).enumerate() {
                let insert_offset = insert_chunk_idx * batch_size;
                let mut slice_sql =
                    QueryBuilder::<Sqlite>::new("INSERT INTO slices (file_id, parse_run_id, ordinal, is_image) ");
                slice_sql.push_values(insert_chunk.iter().enumerate(), |mut b, (idx, slice)| {
                    let ordinal = chunk_idx * SLICE_TX_BATCH + insert_offset + idx;
                    b.push_bind(file_id)
                        .push_bind(parse_run_id)
                        .push_bind(ordinal as i64)
                        .push_bind(i64::from(slice.is_image));
                });
                slice_sql.push(
                    " ON CONFLICT(file_id, parse_run_id, ordinal) WHERE parse_run_id IS NOT NULL AND ordinal IS NOT NULL \
                      DO UPDATE SET updated_at = strftime('%s','now') RETURNING id",
                );

                let inserted_ids: Vec<(i64,)> = slice_sql.build_query_as().fetch_all(&mut *tx).await?;
                anyhow::ensure!(
                    inserted_ids.len() == insert_chunk.len(),
                    "inserted slice row count mismatch: expected {}, got {}",
                    insert_chunk.len(),
                    inserted_ids.len()
                );

                for (slice, (id,)) in insert_chunk.iter().zip(inserted_ids) {
                    for position in &slice.positions {
                        position_rows.push((id, position.clone()));
                    }
                    chunk_persisted.push((id, slice.content.clone(), slice.is_image));
                }
            }
            if !position_rows.is_empty() {
                let binds_per_row = 8_usize;
                let max_vars = 999_usize;
                let batch_size = std::cmp::max(1, max_vars / binds_per_row);
                for chunk in position_rows.chunks(batch_size) {
                    let mut pos_sql = QueryBuilder::<Sqlite>::new(
                        "insert into slice_positions(slice_id, page_idx, x1, y1, x2, y2, sheet_name, row_num) ",
                    );
                    pos_sql.push_values(chunk.iter(), |mut b, (slice_id, position)| {
                        b.push_bind(slice_id)
                            .push_bind(position.page_idx)
                            .push_bind(position.bbox[0])
                            .push_bind(position.bbox[1])
                            .push_bind(position.bbox[2])
                            .push_bind(position.bbox[3])
                            .push_bind(&position.sheet_name)
                            .push_bind(position.row_num);
                    });
                    pos_sql.build().execute(&mut *tx).await?;
                }
            }
            tx.commit().await?;
            crate::slice_content::upsert_many(
                file_id,
                &chunk_persisted.iter().map(|(id, content, _)| (*id, content.clone())).collect::<Vec<_>>(),
            )
            .await?;
            persisted.extend(chunk_persisted);
        }
        Ok(persisted)
    }

    async fn ensure_file_exists(&self, file_id: i64, stage: &str) -> anyhow::Result<bool> {
        let exists = sqlx::query_scalar::<_, i64>("SELECT 1 FROM files WHERE id = ? LIMIT 1")
            .bind(file_id)
            .fetch_optional(&self.pool)
            .await?
            .is_some();
        if !exists {
            info!("File {} no longer exists during {}, skipping further processing", file_id, stage);
        }
        Ok(exists)
    }

    async fn is_storage_kb(&self, kb_id: Option<i64>) -> anyhow::Result<bool> {
        let Some(kb_id) = kb_id else { return Ok(false) };
        let kb_type: Option<String> = sqlx::query_scalar("SELECT kb_type FROM knowledge_bases WHERE id = ?")
            .bind(kb_id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(matches!(kb_type.as_deref(), Some("storage")))
    }

    fn is_audio_file(filename_lower: &str) -> bool {
        filename_lower.ends_with(".wav")
            || filename_lower.ends_with(".mp3")
            || filename_lower.ends_with(".m4a")
            || filename_lower.ends_with(".aac")
            || filename_lower.ends_with(".flac")
            || filename_lower.ends_with(".ogg")
            || filename_lower.ends_with(".opus")
            || filename_lower.ends_with(".wma")
            || filename_lower.ends_with(".amr")
            || filename_lower.ends_with(".aiff")
            || filename_lower.ends_with(".aif")
            || filename_lower.ends_with(".alac")
            || filename_lower.ends_with(".webm")
    }

    /// 起止位置与 PDF 段落位置均以 Unicode 字符计数，字节偏移只用于截取原文。
    fn fixed_windows(mut text: &str, size: usize, overlap: usize) -> impl Iterator<Item=(usize, usize, &str)> {
        let size = size.max(1);
        let overlap = if overlap < size { overlap } else { 0 };
        let mut start = 0;
        std::iter::from_fn(move || {
            if text.is_empty() {
                return None;
            }
            let Some((end_byte, _)) = text.char_indices().nth(size) else {
                let last = std::mem::take(&mut text);
                return Some((start, start + last.chars().count(), last));
            };
            let chunk = &text[..end_byte];
            let window = (start, start + size, chunk);
            let step_byte =
                if overlap == 0 { end_byte } else { chunk.char_indices().rev().nth(overlap - 1).unwrap().0 };
            text = &text[step_byte..];
            start += size - overlap;
            Some(window)
        })
    }

    fn paragraph_slices(content: &str, segments: &[Segment]) -> Vec<SliceWithPositions> {
        let mut slices = Vec::new();
        let (mut start_byte, mut start_char) = (0, 0);
        let (mut end_byte, mut end_char) = (0, 0);
        // 最后追加一个空行，统一处理文件末尾没有换行符的情况。
        for line in content.split_inclusive('\n').chain(std::iter::once("")) {
            if line.trim().is_empty() {
                let text = content[start_byte..end_byte].trim();
                if !text.is_empty() {
                    slices.push(SliceWithPositions {
                        content: text.to_string(),
                        positions: Self::positions_for_range(segments, start_char, end_char),
                        is_image: content_looks_like_image_reference(text),
                    });
                }
                start_byte = end_byte + line.len();
                start_char = end_char + line.chars().count();
            }
            end_byte += line.len();
            end_char += line.chars().count();
        }
        slices
    }

    fn slice_content(content: &str, slice_type: &str) -> anyhow::Result<Vec<String>> {
        if slice_type == "paragraph" {
            return Ok(Self::paragraph_slices(content, &[]).into_iter().map(|slice| slice.content).collect());
        }
        let cfg = &config::get().slice;
        Ok(Self::fixed_windows(content, cfg.smart_slice_max_chars, cfg.fixed_slice_overlap_chars)
            .map(|(_, _, text)| text.to_string())
            .collect())
    }

    fn build_full_content_and_segments(content_list: &[ContentItem]) -> (String, Vec<Segment>) {
        let mut full_content = String::new();
        let mut segments = Vec::new();
        let mut current_len = 0usize;

        for pdf_content in content_list {
            if pdf_content.typ == "discarded" {
                continue;
            }
            let mut item_content = String::new();
            if pdf_content.typ == "text" {
                if let Some(text) = &pdf_content.text {
                    if let Some(lv) = pdf_content.text_level {
                        item_content.push_str("#".repeat(lv as usize).as_str());
                        item_content.push(' ');
                    }
                    item_content.push_str(text);
                }
            } else if pdf_content.typ == "image" {
                if let Some(img_name) = &pdf_content.img_path {
                    item_content.push_str(&format!("![{}](/api/v1/knowledge/files/{})", img_name, img_name));
                }
                if let Some(captions) = &pdf_content.image_caption {
                    for caption in captions {
                        item_content.push_str(&caption.to_string());
                    }
                }
            } else if pdf_content.typ == "table" {
                if let Some(table_caption) = &pdf_content.table_caption {
                    for caption in table_caption {
                        item_content.push_str(&caption.to_string());
                    }
                }
                if let Some(table_body) = &pdf_content.table_body {
                    item_content.push_str(table_body);
                }
            }

            if item_content.is_empty() {
                continue;
            }

            let start = current_len;
            full_content.push_str(&item_content);
            current_len += item_content.chars().count();
            let end = current_len;

            let positions = Self::positions_from_item(pdf_content);
            if !positions.is_empty() {
                segments.push(Segment { start, end, positions });
            }

            full_content.push_str("\n\n");
            current_len += 2;
        }

        (full_content, segments)
    }

    fn fixed_slice_content_with_positions(content: &str, segments: &[Segment]) -> Vec<SliceWithPositions> {
        let cfg = &config::get().slice;
        Self::fixed_windows(content, cfg.smart_slice_max_chars, cfg.fixed_slice_overlap_chars)
            .map(|(start, end, text)| SliceWithPositions {
                content: text.to_string(),
                positions: Self::positions_for_range(segments, start, end),
                is_image: content_looks_like_image_reference(text),
            })
            .collect()
    }

    fn smart_slice_content_with_positions(content_list: &[ContentItem]) -> anyhow::Result<Vec<SliceWithPositions>> {
        let cfg = config::get();
        let max_chars = cfg.slice.smart_slice_max_chars;

        let mut slices = Vec::new();
        let mut current_slice = String::new();
        let mut current_segments: Vec<Segment> = Vec::new();
        let mut current_len = 0usize;
        let mut current_header = String::new(); // 当前所在的标题
        let mut current_header_positions: Vec<SlicePosition> = Vec::new();

        for item in content_list {
            if item.typ == "discarded" {
                continue;
            }

            let mut item_content = String::new();
            let item_positions = Self::positions_from_item(item);

            // 处理文本内容
            if item.typ == "text" {
                if let Some(text) = &item.text {
                    // 如果是标题，更新当前标题
                    if let Some(level) = item.text_level {
                        // 这是一个标题
                        let header_text = format!("{} {}", "#".repeat(level as usize), text);

                        // 如果当前有累积的内容，先保存
                        if !current_slice.trim().is_empty() {
                            Self::flush_slice_with_positions(
                                &mut slices,
                                &mut current_slice,
                                &mut current_segments,
                                max_chars,
                            );
                            current_len = 0;
                        }

                        // 更新当前标题
                        current_header = header_text;
                        current_header_positions = item_positions.clone();
                        // 开始新的切片，包含标题
                        current_slice.clear();
                        current_segments.clear();
                        Self::append_segment(
                            &mut current_slice,
                            &mut current_len,
                            &mut current_segments,
                            &current_header,
                            current_header_positions.clone(),
                        );
                        Self::append_separator(&mut current_slice, &mut current_len);
                        continue;
                    } else {
                        // 普通文本
                        item_content.push_str(text);
                    }
                }
            } else if item.typ == "image" {
                if let Some(img_name) = &item.img_path {
                    item_content.push_str(&format!("![{}](/api/v1/knowledge/files/{})", img_name, img_name));
                }
                if let Some(captions) = &item.image_caption {
                    for caption in captions {
                        item_content.push_str(&caption.to_string());
                    }
                }
            } else if item.typ == "table" {
                if let Some(table_caption) = &item.table_caption {
                    for caption in table_caption {
                        item_content.push_str(&caption.to_string());
                    }
                }
                if let Some(table_body) = &item.table_body {
                    item_content.push_str(
                        &table_body
                            .replace(" colspan=\"1\"", "")
                            .replace(" rowspan=\"1\"", "")
                            .replace(" colspan='1'", "")
                            .replace(" rowspan='1'", "")
                            .replace(" colspan=1", "")
                            .replace(" rowspan=1", ""),
                    );
                }
            }

            if item_content.is_empty() {
                continue;
            }

            // 检查加入这个内容后是否超过字数限制
            let test_len = if current_slice.is_empty() {
                // 如果当前切片为空，但有标题，先加上标题
                if !current_header.is_empty() {
                    current_header.chars().count() + 2 + item_content.chars().count()
                } else {
                    item_content.chars().count()
                }
            } else {
                current_len + item_content.chars().count() + 2
            };

            if test_len > max_chars {
                // 超过限制，保存当前切片
                if !current_slice.trim().is_empty() {
                    Self::flush_slice_with_positions(&mut slices, &mut current_slice, &mut current_segments, max_chars);
                    current_len = 0;
                }

                // 开始新的切片
                current_slice.clear();
                current_segments.clear();
                if !current_header.is_empty() {
                    Self::append_segment(
                        &mut current_slice,
                        &mut current_len,
                        &mut current_segments,
                        &current_header,
                        current_header_positions.clone(),
                    );
                    Self::append_separator(&mut current_slice, &mut current_len);
                }
                Self::append_segment(
                    &mut current_slice,
                    &mut current_len,
                    &mut current_segments,
                    &item_content,
                    item_positions.clone(),
                );
                Self::append_separator(&mut current_slice, &mut current_len);
            } else {
                // 没有超过限制，继续累积
                if current_slice.is_empty() {
                    current_slice.clear();
                    current_segments.clear();
                    current_len = 0;
                    if !current_header.is_empty() {
                        Self::append_segment(
                            &mut current_slice,
                            &mut current_len,
                            &mut current_segments,
                            &current_header,
                            current_header_positions.clone(),
                        );
                        Self::append_separator(&mut current_slice, &mut current_len);
                    }
                    Self::append_segment(
                        &mut current_slice,
                        &mut current_len,
                        &mut current_segments,
                        &item_content,
                        item_positions.clone(),
                    );
                } else {
                    Self::append_segment(
                        &mut current_slice,
                        &mut current_len,
                        &mut current_segments,
                        &item_content,
                        item_positions.clone(),
                    );
                    Self::append_separator(&mut current_slice, &mut current_len);
                }
            }
        }

        // 保存最后的切片
        if !current_slice.trim().is_empty() {
            Self::flush_slice_with_positions(&mut slices, &mut current_slice, &mut current_segments, max_chars);
        }

        Ok(slices)
    }

    fn flush_slice_with_positions(
        slices: &mut Vec<SliceWithPositions>, current_slice: &mut String, segments: &mut Vec<Segment>, max_chars: usize,
    ) {
        if current_slice.trim().is_empty() {
            return;
        }
        let content = std::mem::take(current_slice);
        let segment_data = std::mem::take(segments);
        let mut new_slices = Self::split_slice_with_positions(&content, &segment_data, max_chars);
        slices.append(&mut new_slices);
    }

    fn split_slice_with_positions(content: &str, segments: &[Segment], max_chars: usize) -> Vec<SliceWithPositions> {
        let char_count = content.chars().count();
        if char_count == 0 {
            return Vec::new();
        }

        let ranges = if char_count <= max_chars {
            vec![(0, char_count)]
        } else {
            let sentence_ranges = Self::sentence_ranges(content);
            if sentence_ranges.is_empty() {
                vec![(0, char_count)]
            } else {
                let mut ranges = Vec::new();
                let mut slice_start = sentence_ranges[0].0;
                let mut slice_end = sentence_ranges[0].1;
                for (start, end) in sentence_ranges.iter().skip(1) {
                    if end - slice_start > max_chars && slice_end > slice_start {
                        ranges.push((slice_start, slice_end));
                        slice_start = *start;
                    }
                    slice_end = *end;
                }
                ranges.push((slice_start, slice_end));
                ranges
            }
        };

        let chars: Vec<char> = content.chars().collect();
        ranges
            .into_iter()
            .filter_map(|(start, end)| {
                if start >= end || end > chars.len() {
                    return None;
                }
                let slice: String = chars[start..end].iter().collect();
                let positions = Self::positions_for_range(segments, start, end);
                Some(SliceWithPositions {
                    content: slice.clone(),
                    positions,
                    is_image: content_looks_like_image_reference(&slice),
                })
            })
            .collect()
    }

    fn sentence_ranges(content: &str) -> Vec<(usize, usize)> {
        let mut ranges = Vec::new();
        let mut start = 0usize;
        for (idx, ch) in content.chars().enumerate() {
            if matches!(ch, '。' | '.' | '?' | '!' | '？' | '！') {
                let end = idx + 1;
                if end > start {
                    ranges.push((start, end));
                }
                start = end;
            }
        }
        let total = content.chars().count();
        if start < total {
            ranges.push((start, total));
        }
        ranges
    }

    fn append_segment(
        current_slice: &mut String, current_len: &mut usize, segments: &mut Vec<Segment>, text: &str,
        positions: Vec<SlicePosition>,
    ) {
        if text.is_empty() {
            return;
        }
        let start = *current_len;
        current_slice.push_str(text);
        *current_len += text.chars().count();
        let end = *current_len;
        if !positions.is_empty() {
            segments.push(Segment { start, end, positions });
        }
    }

    fn append_separator(current_slice: &mut String, current_len: &mut usize) {
        current_slice.push_str("\n\n");
        *current_len += 2;
    }

    fn positions_from_item(item: &ContentItem) -> Vec<SlicePosition> {
        if item.bbox.len() == 4 {
            let bbox = [item.bbox[0], item.bbox[1], item.bbox[2], item.bbox[3]];
            vec![SlicePosition { page_idx: item.page_idx, bbox, sheet_name: None, row_num: None }]
        } else {
            Vec::new()
        }
    }

    fn positions_for_range(segments: &[Segment], start: usize, end: usize) -> Vec<SlicePosition> {
        let mut set: HashSet<SlicePosition> = HashSet::new();
        for segment in segments {
            if segment.end > start && segment.start < end {
                for position in &segment.positions {
                    set.insert(position.clone());
                }
            }
        }
        set.into_iter().collect()
    }

    async fn clone_file_data(&self, source: &File, target: &File) -> anyhow::Result<()> {
        if source.id == target.id {
            anyhow::bail!("Source and target file ids are identical");
        }
        if source.status != 1 {
            anyhow::bail!("Source file {} is not processed", source.id);
        }

        // 新结构只复制搜索投影，SQLite 中的切片/PDF 解析结果由 artifact 共享。
        if config::get().server.reuse_duplicate_files {
            let source_file_id = effective_parse_file_id(&self.pool, source.id).await?;
            let mut source_for_reindex = source.clone();
            let full_content = if let Some(artifact_id) = source.artifact_id {
                sqlx::query_scalar::<_, Option<String>>("SELECT full_content FROM parse_artifacts WHERE id = ?")
                    .bind(artifact_id)
                    .fetch_optional(&self.pool)
                    .await?
                    .flatten()
                    .unwrap_or_default()
            } else {
                crate::file_content::read(source_file_id).await?.unwrap_or_default()
            };
            let summary = if let Some(artifact_id) = source.artifact_id {
                sqlx::query_scalar::<_, Option<String>>("SELECT summary FROM parse_artifacts WHERE id = ?")
                    .bind(artifact_id)
                    .fetch_optional(&self.pool)
                    .await?
                    .flatten()
            } else {
                source.summary.clone()
            };
            source_for_reindex.content = Some(full_content.clone());
            source_for_reindex.summary = summary.clone();
            let artifact_id = self
                .ensure_parse_artifact(&source_for_reindex, &full_content, summary.as_deref(), Some(target))
                .await?;
            let rows = self.fetch_slice_rows(source_file_id).await?;
            let shared_slices: Vec<ClonedSlice> = rows
                .into_iter()
                .map(|row| ClonedSlice { old_id: row.id, new_id: row.id, content: row.content })
                .collect();

            let indexed_content = self.reindex_cloned_slices(target, &shared_slices, &source_for_reindex).await?;
            crate::file_content::write(target.id, &indexed_content).await?;
            let published = sqlx::query(
                "UPDATE files SET status = 1, parse_run_id = NULL, log = ?, summary = ?, updated_at = strftime('%s','now')
                 WHERE id = ? AND status = 2 AND parse_run_id IS ? AND artifact_id = ?",
            )
            .bind(format!("Reused shared parse artifact {} from file {}", artifact_id, source_file_id))
            .bind(summary.as_deref())
            .bind(target.id)
            .bind(&target.parse_run_id)
            .bind(artifact_id)
            .execute(&self.pool)
            .await?;
            anyhow::ensure!(published.rows_affected() == 1, "Reuse superseded or file deleted");
            self.sync_file_images(target.id).await;
            let mut updated_file = target.clone();
            updated_file.artifact_id = Some(artifact_id);
            updated_file.content = Some(indexed_content);
            updated_file.summary = summary.clone();
            self.maybe_build_knowledge_graph(&updated_file).await;
            self.maybe_enqueue_wiki(&updated_file).await;
            return Ok(());
        }

        let reuse_log = format!("Reusing parsed data from file {}", source.id);
        sqlx::query("UPDATE files SET status = 2, log = ?, updated_at = strftime('%s','now') WHERE id = ?")
            .bind(&reuse_log)
            .bind(target.id)
            .execute(&self.pool)
            .await?;

        self.cleanup_processing_file_data_with_retry(target.id, 3).await?;

        let pdf_rows = self.fetch_pdf_content_rows(source.id).await?;
        let mut slice_rows = self.fetch_slice_rows(source.id).await?;
        let slice_ids: Vec<i64> = slice_rows.iter().map(|row| row.id).collect();
        let slice_positions = self.fetch_slice_position_rows(&slice_ids).await?;
        let (image_jobs, image_mapping) = self.prepare_image_jobs(&pdf_rows, source.id);
        let meta_image_paths = if pdf_rows.is_empty() {
            collect_image_raw_paths_for_files(&self.pool, &[source.id]).await?
        } else {
            Vec::new()
        };
        let (meta_image_jobs, meta_image_mapping, target_meta_image_paths) =
            Self::prepare_raw_image_jobs(&meta_image_paths, source.id);

        // 兼容历史数据：复用时剥离旧的 f{file_id}_ 图片前缀，并同步重写内容中的引用。
        let mut combined_image_mapping = image_mapping.clone();
        combined_image_mapping.extend(meta_image_mapping.clone());
        if !combined_image_mapping.is_empty() {
            for row in &mut slice_rows {
                row.content = Self::rewrite_custom_image_refs(&row.content, &combined_image_mapping);
            }
        }
        let mut source_for_reindex = source.clone();
        if !combined_image_mapping.is_empty()
            && let Some(content) = crate::file_content::read(source.id).await?
        {
            source_for_reindex.content = Some(Self::rewrite_custom_image_refs(&content, &combined_image_mapping));
        }

        let mut tx = self.pool.begin().await?;
        self.insert_pdf_rows(&mut tx, target.id, &pdf_rows, &image_mapping).await?;
        let cloned_slices = self.insert_slice_rows(&mut tx, target.id, &slice_rows).await?;
        self.insert_slice_positions(&mut tx, &cloned_slices, &slice_positions).await?;
        tx.commit().await?;

        self.copy_image_files(&image_jobs).await?;
        self.copy_image_files(&meta_image_jobs).await?;
        self.copy_converted_pdf(source.id, target.id).await?;

        if pdf_rows.is_empty() {
            update_file_custom_image_meta(&self.pool, target.id, &target_meta_image_paths, "reuse_custom_images")
                .await?;
        }

        let full_content = self.reindex_cloned_slices(target, &cloned_slices, &source_for_reindex).await?;

        self.search_engine.reload_readers()?;

        let final_log = format!("Reused parsed data from file {}", source.id);
        sqlx::query(
            "UPDATE files SET status = 1, parse_run_id = NULL, log = ?, summary = ?, updated_at = strftime('%s','now') WHERE id = ?",
        )
        .bind(&final_log)
        .bind(source.summary.as_deref())
        .bind(target.id)
        .execute(&self.pool)
        .await?;
        crate::file_content::write(target.id, &full_content).await?;
        self.sync_file_images(target.id).await;

        let mut updated_file = target.clone();
        updated_file.content = Some(full_content.clone());
        updated_file.summary = source.summary.clone();
        self.maybe_build_knowledge_graph(&updated_file).await;
        self.maybe_enqueue_wiki(&updated_file).await;

        Ok(())
    }

    async fn fetch_pdf_content_rows(&self, file_id: i64) -> anyhow::Result<Vec<PdfContentRow>> {
        crate::pdf_content::read(file_id).await
    }

    async fn fetch_slice_rows(&self, file_id: i64) -> anyhow::Result<Vec<SliceRow>> {
        let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM slices WHERE file_id = ? ORDER BY id")
            .bind(file_id)
            .fetch_all(&self.pool)
            .await?;
        let contents = crate::slice_content::read_all(file_id).await?;
        Ok(ids.into_iter().map(|id| SliceRow { id, content: contents.get(&id).cloned().unwrap_or_default() }).collect())
    }

    async fn fetch_slice_position_rows(&self, slice_ids: &[i64]) -> anyhow::Result<Vec<SlicePositionRecord>> {
        if slice_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut all_rows = Vec::new();
        let chunk_size = 400;
        for chunk in slice_ids.chunks(chunk_size) {
            let mut qb = QueryBuilder::<Sqlite>::new(
                "SELECT slice_id, page_idx, CAST(x1 AS REAL) AS x1, CAST(y1 AS REAL) AS y1, \
                 CAST(x2 AS REAL) AS x2, CAST(y2 AS REAL) AS y2, sheet_name, row_num \
                 FROM slice_positions WHERE slice_id IN (",
            );
            let mut separated = qb.separated(", ");
            for slice_id in chunk {
                separated.push_bind(slice_id);
            }
            qb.push(") ORDER BY slice_id, id");
            let rows = qb.build_query_as::<SlicePositionRecord>().fetch_all(&self.pool).await?;
            all_rows.extend(rows);
        }
        Ok(all_rows)
    }

    fn prepare_image_jobs(
        &self, rows: &[PdfContentRow], source_id: i64,
    ) -> (Vec<(String, String)>, HashMap<String, String>) {
        let mut jobs = Vec::new();
        let mut mapping = HashMap::new();
        for row in rows {
            if let Some(path) = &row.img_path {
                if mapping.contains_key(path) {
                    continue;
                }
                let new_path = Self::remove_image_id_prefix(path, source_id);
                if new_path != *path {
                    jobs.push((path.clone(), new_path.clone()));
                    mapping.insert(path.clone(), new_path);
                }
            }
        }
        (jobs, mapping)
    }

    fn prepare_raw_image_jobs(paths: &[String], source_id: i64) -> RawImageJobs {
        let mut jobs = Vec::new();
        let mut mapping = HashMap::new();
        let mut target_paths = Vec::new();
        let mut seen = HashSet::new();
        for path in paths {
            let trimmed = path.trim();
            if trimmed.is_empty() || !seen.insert(trimmed.to_string()) {
                continue;
            }
            let new_path = Self::remove_image_id_prefix(trimmed, source_id);
            if new_path != trimmed {
                mapping.insert(trimmed.to_string(), new_path.clone());
                jobs.push((trimmed.to_string(), new_path.clone()));
            }
            target_paths.push(new_path);
        }
        (jobs, mapping, target_paths)
    }

    async fn insert_pdf_rows(
        &self, _tx: &mut sqlx::Transaction<'_, Sqlite>, target_file_id: i64, rows: &[PdfContentRow],
        image_mapping: &HashMap<String, String>,
    ) -> anyhow::Result<()> {
        let rows = rows
            .iter()
            .map(|row| {
                let new_img_path = row
                    .img_path
                    .as_ref()
                    .and_then(|path| image_mapping.get(path))
                    .cloned()
                    .or_else(|| row.img_path.clone());
                PdfContentRow { img_path: new_img_path, ..row.clone() }
            })
            .collect::<Vec<_>>();
        crate::pdf_content::write(target_file_id, &rows).await
    }

    async fn insert_slice_rows(
        &self, tx: &mut sqlx::Transaction<'_, Sqlite>, target_file_id: i64, rows: &[SliceRow],
    ) -> anyhow::Result<Vec<ClonedSlice>> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }

        let binds_per_row = 2_usize;
        let max_vars = 999_usize;
        let batch_size = std::cmp::max(1, max_vars / binds_per_row);
        let mut cloned = Vec::with_capacity(rows.len());
        for chunk in rows.chunks(batch_size) {
            let mut qb = QueryBuilder::<Sqlite>::new("INSERT INTO slices (file_id) ");
            qb.push_values(chunk.iter(), |mut b, _row| {
                b.push_bind(target_file_id);
            });
            qb.push(" RETURNING id");

            let inserted_ids: Vec<(i64,)> = qb.build_query_as().fetch_all(&mut **tx).await?;
            anyhow::ensure!(
                inserted_ids.len() == chunk.len(),
                "inserted cloned slice row count mismatch: expected {}, got {}",
                chunk.len(),
                inserted_ids.len()
            );

            for (row, (new_id,)) in chunk.iter().zip(inserted_ids) {
                cloned.push(ClonedSlice { old_id: row.id, new_id, content: row.content.clone() });
            }
        }

        crate::slice_content::upsert_many(
            target_file_id,
            &cloned.iter().map(|row| (row.new_id, row.content.clone())).collect::<Vec<_>>(),
        )
        .await?;
        Ok(cloned)
    }

    async fn insert_slice_positions(
        &self, tx: &mut sqlx::Transaction<'_, Sqlite>, cloned_slices: &[ClonedSlice], positions: &[SlicePositionRecord],
    ) -> anyhow::Result<()> {
        if positions.is_empty() || cloned_slices.is_empty() {
            return Ok(());
        }
        let id_map: HashMap<i64, i64> = cloned_slices.iter().map(|slice| (slice.old_id, slice.new_id)).collect();
        let filtered: Vec<&SlicePositionRecord> =
            positions.iter().filter(|row| id_map.contains_key(&row.slice_id)).collect();
        if filtered.is_empty() {
            return Ok(());
        }
        let binds_per_row = 8;
        let batch_size = std::cmp::max(1, 999 / binds_per_row);
        for chunk in filtered.chunks(batch_size) {
            let mut qb = QueryBuilder::<Sqlite>::new(
                "INSERT INTO slice_positions(slice_id, page_idx, x1, y1, x2, y2, sheet_name, row_num) ",
            );
            qb.push_values(chunk.iter(), |mut b, row| {
                let new_id = id_map[&row.slice_id];
                b.push_bind(new_id)
                    .push_bind(row.page_idx)
                    .push_bind(row.x1)
                    .push_bind(row.y1)
                    .push_bind(row.x2)
                    .push_bind(row.y2)
                    .push_bind(&row.sheet_name)
                    .push_bind(row.row_num);
            });
            qb.build().execute(&mut **tx).await?;
        }
        Ok(())
    }

    async fn copy_image_files(&self, jobs: &[(String, String)]) -> anyhow::Result<()> {
        for (old_path, new_path) in jobs {
            let Some(src_abs) = resolve_image_storage_path(old_path) else {
                warn!("Unable to resolve source image path {}, skipping reuse copy", old_path);
                continue;
            };
            let Some(dst_abs) = resolve_image_storage_path(new_path) else {
                warn!("Unable to resolve destination image path {}, skipping reuse copy", new_path);
                continue;
            };
            if let Some(parent) = std::path::Path::new(&dst_abs).parent() {
                fs::create_dir_all(parent).await?;
            }
            fs::copy(&src_abs, &dst_abs).await?;
        }
        Ok(())
    }

    async fn copy_converted_pdf(&self, source_id: i64, target_id: i64) -> anyhow::Result<()> {
        let cfg = config::get();
        let pdf_dir = std::path::Path::new(&cfg.storage.pdf_path);
        let src_pdf = pdf_dir.join(format!("{}.pdf", source_id));
        match fs::try_exists(&src_pdf).await {
            Ok(true) => {}
            Ok(false) => return Ok(()),
            Err(err) => {
                warn!("Failed to check converted PDF existence for file {}: {}, skipping copy", source_id, err);
                return Ok(());
            }
        }
        fs::create_dir_all(pdf_dir).await?;
        let dst_pdf = pdf_dir.join(format!("{}.pdf", target_id));
        fs::copy(&src_pdf, &dst_pdf).await?;
        Ok(())
    }

    async fn reindex_cloned_slices(
        &self, target: &File, cloned_slices: &[ClonedSlice], source: &File,
    ) -> anyhow::Result<String> {
        let mut search_docs = Vec::new();
        for slice in cloned_slices {
            let is_image = content_looks_like_image_reference(&slice.content);
            search_docs.push(
                tantivy_engine::Document::new(slice.new_id, target.id, target.kb_id, slice.content.clone())
                    .with_is_image(is_image),
            );
        }

        if !search_docs.is_empty() {
            let filename_lower = target.filename.to_lowercase();
            let is_image_file = crate::search::is_image_file(&filename_lower);
            let embeddings = if is_image_file && search::embedding::image_embedding_enabled() {
                let embedding =
                    search::embedding::get_image_embedding_from_path(&target.path, Some(&target.filename)).await?;
                let arc_embedding = Arc::new(embedding);
                (0..search_docs.len()).map(|_| Some(Arc::clone(&arc_embedding))).collect()
            } else {
                if is_image_file {
                    info!("Image embedding URL not configured, skipping image embedding for reused file {}", target.id);
                }
                vec![None; search_docs.len()]
            };
            self.search_engine.write_batch(search_docs, embeddings).await?;
        }

        let full_content = if let Some(content) = source.content.clone() {
            content
        } else if cloned_slices.is_empty() {
            String::new()
        } else {
            cloned_slices
                .iter()
                .map(|slice| slice.content.as_str())
                .filter(|content| !content.trim().is_empty())
                .map(|content| content.to_string())
                .collect::<Vec<_>>()
                .join("\n\n")
        };

        self.persist_file_summary(target.id, target.kb_id, source.summary.as_deref()).await?;

        Ok(full_content)
    }

    fn remove_image_id_prefix(original: &str, source_id: i64) -> String {
        let path = std::path::Path::new(original);
        let filename = path.file_name().and_then(|name| name.to_str()).unwrap_or(original);
        let prefix = format!("f{}_", source_id);
        let stripped = if filename.starts_with(&prefix) {
            filename.trim_start_matches(&prefix).to_string()
        } else {
            filename.to_string()
        };
        if let Some(parent) = path.parent() { parent.join(stripped).to_string_lossy().to_string() } else { stripped }
    }

    async fn maybe_build_knowledge_graph(&self, file: &File) {
        if !config::get().server.build_knowledge_graph {
            debug!("Knowledge graph building disabled by config, skipping file {}", file.id);
            return;
        }

        if let Err(e) = self.build_knowledge_graph(file).await {
            error!("Failed to build knowledge graph for file {}: {}", file.id, e);
            // 不影响主流程，仅记录错误
        }
    }

    /// 文档解析完成后入队一次 Wiki 生成。
    ///
    /// 生成在独立的 `WikiWorker` 中异步执行；整体文件状态等待 Wiki 完成。
    /// Wiki 是知识库级能力，没有归属知识库的文件不生成。
    async fn maybe_enqueue_wiki(&self, file: &File) {
        // 是否生成由知识库级开关决定（`HTKNOW_BUILD_WIKI` 只是未显式配置时的默认值）。
        let Some(kb_id) = file.kb_id else {
            debug!("Wiki is knowledge-base scoped, skipping file {} without kb", file.id);
            return;
        };
        match crate::wiki::resolve_config(&self.pool, kb_id).await {
            Ok(Some(resolved)) if resolved.enabled => {}
            Ok(_) => return,
            Err(e) => {
                warn!("Failed to resolve wiki config for kb {}: {}", kb_id, e);
                return;
            }
        }
        match crate::wiki::queue::enqueue_ingest(&self.pool, kb_id, file.id).await {
            Ok(true) => info!("Enqueued wiki ingest for file {} in kb {}", file.id, kb_id),
            Ok(false) => debug!("Wiki ingest already pending for file {}", file.id),
            Err(e) => {
                warn!("Failed to enqueue wiki ingest for file {}: {}", file.id, e);
                if let Err(record_error) =
                    crate::wiki::file_status::record_failure(&self.pool, kb_id, file.id, &format!("Wiki 入队失败: {e}"))
                        .await
                {
                    warn!("Failed to persist wiki enqueue error for file {}: {}", file.id, record_error);
                }
            }
        }
    }

    /// 构建知识图谱（完全由LLM生成）
    async fn build_knowledge_graph(&self, file: &File) -> anyhow::Result<()> {
        info!("Building knowledge graph for file {}", file.id);

        // 1. 初始化LLM图谱提取器
        let llm_extractor = LLMGraphExtractor::from_env();

        if !llm_extractor.is_enabled() {
            warn!("LLM not enabled, skipping knowledge graph building for file {}", file.id);
            return Ok(());
        }

        info!("Using LLM to generate knowledge graph for file {}", file.id);

        // 2. 获取文件的所有切片
        let source_file_id = effective_parse_file_id(&self.pool, file.id).await?;
        let slices = self
            .fetch_slice_rows(source_file_id)
            .await?
            .into_iter()
            .map(|row| (row.id, row.content))
            .collect::<Vec<_>>();

        // Fingerprint includes source IDs, content, and extraction configuration. Changed slices
        // must be relinked even when their text is identical.
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        digest.update(b"htknow-graph-v1-chars2000-overlap100");
        digest.update(config::get().llm.model.as_bytes());
        digest.update(config::get().llm.api_url.as_deref().unwrap_or_default().as_bytes());
        for (id, text) in &slices {
            digest.update(id.to_le_bytes());
            digest.update((text.len() as u64).to_le_bytes());
            digest.update(text.as_bytes());
        }
        let fingerprint = hex::encode(digest.finalize());
        let unchanged: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM graph_builds WHERE file_id=? AND status='completed' AND fingerprint=?)",
        )
        .bind(file.id)
        .bind(&fingerprint)
        .fetch_one(&self.pool)
        .await?;
        if unchanged {
            return Ok(());
        }
        let run_id: String = sqlx::query_scalar(
            "INSERT INTO graph_builds(file_id,status,run_id,fingerprint,model) VALUES(?,'running',lower(hex(randomblob(16))),?,?) \
             ON CONFLICT(file_id) DO UPDATE SET status='running',run_id=excluded.run_id,fingerprint=excluded.fingerprint,model=excluded.model,error=NULL,updated_at=strftime('%s','now') RETURNING run_id"
        ).bind(file.id).bind(&fingerprint).bind(&config::get().llm.model).fetch_one(&self.pool).await?;
        let result: anyhow::Result<()> = async {
            let mut extracted = Vec::new();
            for (slice_id, content) in slices {
                for (offset, text) in crate::graph::graph_manager::extraction_chunks(&content) {
                    let context = format!("文件名: {}; 切片: {}", file.filename, slice_id);
                    let (entities, relations) = llm_extractor.extract_knowledge_graph(&text, &context).await?;
                    extracted.push(crate::graph::graph_manager::ExtractedChunk {
                        slice_id,
                        offset,
                        text,
                        entities,
                        relations,
                    });
                }
            }
            KnowledgeGraph::replace_file(&self.pool, file.id, file.kb_id, &run_id, extracted).await
        }
        .await;
        if let Err(error) = &result {
            sqlx::query("UPDATE graph_builds SET status='failed',error=?,updated_at=strftime('%s','now') WHERE file_id=? AND run_id=?")
                .bind(error.to_string()).bind(file.id).bind(&run_id).execute(&self.pool).await?;
        }
        result?;
        Ok(())
    }
}

pub async fn process_file_immediate(pool: SqlitePool, search_engine: SearchEngine, file_id: i64) -> anyhow::Result<()> {
    if is_parse_paused() {
        anyhow::bail!("parse is paused for index maintenance");
    }
    let processor = FileProcessor::new(pool, search_engine, 0);
    let Some(file) = processor.claim_file_by_id(file_id).await? else {
        info!("File {} is not pending; immediate parse claim skipped", file_id);
        return Ok(());
    };
    let result = processor.process_file_claimed(&file).await;
    if let Err(err) = &result {
        if processor.owns_parse_run(&file).await? {
            if let Err(cleanup_err) = processor.cleanup_processing_file_data_with_retry(file_id, 3).await {
                error!("Failed to cleanup immediate parse data for file {}: {}", file_id, cleanup_err);
            }
            processor.mark_file_failed(&file, &err.to_string()).await?;
        } else {
            warn!("File {} was re-claimed or reset mid-parse; skipping stale failure cleanup", file_id);
        }
    }
    result
}

pub async fn process_file_immediate_skip_reuse(
    pool: SqlitePool, search_engine: SearchEngine, file_id: i64,
) -> anyhow::Result<()> {
    if is_parse_paused() {
        anyhow::bail!("parse is paused for index maintenance");
    }
    let processor = FileProcessor::new(pool, search_engine, 0);
    let Some(file) = processor.claim_file_by_id(file_id).await? else {
        info!("File {} is not pending; immediate parse claim skipped", file_id);
        return Ok(());
    };
    let result = processor.process_file_claimed_skip_reuse(&file).await;
    if let Err(err) = &result {
        if processor.owns_parse_run(&file).await? {
            if let Err(cleanup_err) = processor.cleanup_processing_file_data_with_retry(file_id, 3).await {
                error!("Failed to cleanup immediate parse data for file {}: {}", file_id, cleanup_err);
            }
            processor.mark_file_failed(&file, &err.to_string()).await?;
        } else {
            warn!("File {} was re-claimed or reset mid-parse; skipping stale failure cleanup", file_id);
        }
    }
    result
}

pub async fn try_reuse_file_with_file(
    pool: SqlitePool, search_engine: SearchEngine, file: File,
) -> anyhow::Result<bool> {
    if is_parse_paused() {
        return Ok(false);
    }
    let processor = FileProcessor::new(pool, search_engine, 0);
    let Some(claimed_file) = processor.claim_file_by_id(file.id).await? else {
        return Ok(false);
    };
    let result = processor.try_reuse_existing_data(&claimed_file).await;
    match result {
        Ok(true) => Ok(true),
        Ok(false) => {
            sqlx::query(
                "UPDATE files SET status = 0, parse_run_id = NULL, updated_at = strftime('%s','now') \
                 WHERE id = ? AND status = 2",
            )
            .bind(file.id)
            .execute(&processor.pool)
            .await?;
            Ok(false)
        }
        Err(err) => {
            sqlx::query(
                "UPDATE files SET status = 0, parse_run_id = NULL, log = ?, updated_at = strftime('%s','now') \
                 WHERE id = ? AND status = 2",
            )
            .bind(format!("Reuse failed: {}", err))
            .bind(file.id)
            .execute(&processor.pool)
            .await?;
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn immediate_parse_claim_is_atomic() -> anyhow::Result<()> {
        let temp = tempfile::NamedTempFile::new()?;
        let url = format!("sqlite://{}", temp.path().display());
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(4).connect(&url).await?;
        sqlx::query(
            "CREATE TABLE files (
                id INTEGER PRIMARY KEY,
                user_id TEXT NOT NULL, user_name TEXT NOT NULL, hash TEXT NOT NULL,
                filename TEXT NOT NULL, path TEXT NOT NULL, size INTEGER NOT NULL,
                tags TEXT NOT NULL, status INTEGER NOT NULL, log TEXT NOT NULL,
                slice_type TEXT NOT NULL, kb_id INTEGER, is_public INTEGER NOT NULL,
                meta TEXT, summary TEXT, parse_priority INTEGER NOT NULL, parse_run_id TEXT, artifact_id INTEGER,
                created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
            )",
        )
        .execute(&pool)
        .await?;
        sqlx::query(
            "INSERT INTO files VALUES (1, 'u', 'n', 'h', 'f.txt', '/tmp/f', 1, '', 0, '', 'text', NULL, 0, NULL, NULL, 50, NULL, NULL, 1, 1)",
        )
        .execute(&pool)
        .await?;

        let (first, second) = tokio::join!(claim_pending_file_by_id(&pool, 1), claim_pending_file_by_id(&pool, 1));
        let claimed = usize::from(first?.is_some()) + usize::from(second?.is_some());
        assert_eq!(claimed, 1);

        let (status, run_id): (i32, Option<String>) =
            sqlx::query_as("SELECT status, parse_run_id FROM files WHERE id = 1").fetch_one(&pool).await?;
        assert_eq!(status, 2);
        assert!(run_id.is_some());
        Ok(())
    }

    fn image_content_item(img_path: &str) -> ContentItem {
        ContentItem {
            typ: "image".to_string(),
            bbox: vec![1.0, 2.0, 3.0, 4.0],
            page_idx: 0,
            text: None,
            text_level: None,
            text_format: None,
            img_path: Some(img_path.to_string()),
            image_caption: None,
            table_body: None,
            table_caption: None,
        }
    }

    #[test]
    fn custom_parse_normalization_preserves_image_names() -> anyhow::Result<()> {
        let mut images = HashMap::new();
        images.insert("img.png".to_string(), "raw-base64".to_string());
        let data = CustomParseData {
            slices: vec![CustomSlice {
                content: "see ![x](/api/v1/knowledge/files/img.png)".to_string(),
                positions: Vec::new(),
            }],
            full_content: Some("full /api/v1/knowledge/files/img.png".to_string()),
            summary: None,
            images: Some(images),
            content_list: Some(vec![image_content_item("images/img.png")]),
        };

        let normalized = FileProcessor::normalize_custom_parse_data(data)?;

        assert!(normalized.images.contains_key("img.png"));
        assert_eq!(normalized.content_list.as_ref().unwrap()[0].img_path.as_deref(), Some("img.png"));
        assert!(normalized.slices[0].content.contains("/api/v1/knowledge/files/img.png"));
        assert!(normalized.full_content.as_ref().unwrap().contains("/api/v1/knowledge/files/img.png"));
        assert_eq!(normalized.image_paths, vec!["img.png".to_string()]);
        Ok(())
    }

    #[test]
    fn fixed_windows_cover_unicode_without_a_trailing_overlap_only_slice() {
        for (size, overlap, expected) in [
            (3, 0, vec!["甲乙丙", "丁戊己", "庚"]),
            (3, 1, vec!["甲乙丙", "丙丁戊", "戊己庚"]),
            (3, 3, vec!["甲乙丙", "丁戊己", "庚"]),
            (3, 100, vec!["甲乙丙", "丁戊己", "庚"]),
            (0, 0, vec!["甲", "乙", "丙", "丁", "戊", "己", "庚"]),
        ] {
            let slices: Vec<_> = FileProcessor::fixed_windows("甲乙丙丁戊己庚", size, overlap)
                .take(8)
                .map(|(_, _, text)| text)
                .collect();
            assert_eq!(slices, expected);
        }
    }

    #[test]
    fn paragraphs_preserve_line_breaks_and_pdf_positions() {
        let text = "第一行\r\n第二行\r\n \r\n末段\n无尾换行";
        let start = text[..text.find("末段").unwrap()].chars().count();
        let position = SlicePosition { page_idx: 2, bbox: [1.0, 2.0, 3.0, 4.0], sheet_name: None, row_num: None };
        let segments = [Segment { start, end: start + 2, positions: vec![position.clone()] }];
        let slices = FileProcessor::paragraph_slices(text, &segments);
        assert_eq!(slices.len(), 2);
        assert_eq!(slices[0].content, "第一行\r\n第二行");
        assert!(slices[0].positions.is_empty());
        assert_eq!(slices[1].content, "末段\n无尾换行");
        assert_eq!(slices[1].positions, vec![position]);
    }

    #[test]
    fn custom_parse_normalization_preserves_unmapped_slice_refs() -> anyhow::Result<()> {
        let data = CustomParseData {
            slices: vec![CustomSlice {
                content: "legacy ![x](/api/v1/knowledge/files/legacy.png)".to_string(),
                positions: Vec::new(),
            }],
            full_content: None,
            summary: None,
            images: None,
            content_list: None,
        };

        let normalized = FileProcessor::normalize_custom_parse_data(data)?;

        assert!(normalized.images.is_empty());
        assert!(normalized.slices[0].content.contains("/api/v1/knowledge/files/legacy.png"));
        assert_eq!(normalized.image_paths, vec!["legacy.png".to_string()]);
        Ok(())
    }

    #[test]
    fn custom_parse_normalization_skips_blank_image_paths() -> anyhow::Result<()> {
        let mut images = HashMap::new();
        images.insert("".to_string(), "raw-base64".to_string());
        images.insert("img.png".to_string(), "raw-base64".to_string());
        let mut blank_item = image_content_item("");
        blank_item.typ = "text".to_string();
        let data = CustomParseData {
            slices: vec![CustomSlice { content: "hello".to_string(), positions: Vec::new() }],
            full_content: None,
            summary: None,
            images: Some(images),
            content_list: Some(vec![blank_item, image_content_item("img.png")]),
        };

        let normalized = FileProcessor::normalize_custom_parse_data(data)?;

        assert!(!normalized.images.contains_key(""));
        assert!(normalized.images.contains_key("img.png"));
        let items = normalized.content_list.as_ref().unwrap();
        assert_eq!(items[0].img_path, None);
        assert_eq!(items[1].img_path.as_deref(), Some("img.png"));
        Ok(())
    }

    #[test]
    fn custom_parse_normalization_rejects_unsafe_image_paths() {
        let data = CustomParseData {
            slices: vec![CustomSlice { content: "hello".to_string(), positions: Vec::new() }],
            full_content: None,
            summary: None,
            images: None,
            content_list: Some(vec![image_content_item("../escape.png")]),
        };

        let err = FileProcessor::normalize_custom_parse_data(data).unwrap_err();
        assert!(err.to_string().contains("unsafe image path"));
    }

    #[test]
    fn reuse_removes_legacy_image_id_prefix() {
        assert_eq!(FileProcessor::remove_image_id_prefix("f42_img.png", 42), "img.png");
        assert_eq!(FileProcessor::remove_image_id_prefix("images/f42_img.png", 42), "images/img.png");
        assert_eq!(FileProcessor::remove_image_id_prefix("img.png", 42), "img.png");
        assert_eq!(FileProcessor::remove_image_id_prefix("f7_img.png", 42), "f7_img.png");
    }

    #[test]
    fn mineru_file_parse_failed_status_is_error_with_upstream_reason() {
        // OpenDataLoader 兼容服务在解析失败时仍返回 HTTP 200 + status="failed"（MinerU 兼容语义），
        // 这里必须识别为失败并透传上游 error，而不是把空 content_list 解析成 JSON 报 EOF。
        let body = br#"{"results":[{"status":"failed","error":"Hybrid backend health check failed","filename":"scan.pdf","content_list":"","images":{}}]}"#;
        let err = mineru_result_from_body(body).unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("Hybrid backend health check failed"), "unexpected: {message}");
        assert!(!message.contains("EOF"), "must not surface JSON EOF: {message}");
    }

    #[test]
    fn mineru_file_parse_error_status_is_error() {
        let body =
            br#"{"results":[{"status":"error","error":"boom","filename":"a.pdf","content_list":"","images":{}}]}"#;
        let err = mineru_result_from_body(body).unwrap_err();
        assert!(format!("{err:#}").contains("boom"));
    }

    #[test]
    fn mineru_file_parse_success_status_returns_result() {
        let body = br#"{"results":[{"status":"success","filename":"a.pdf","content_list":"[]","images":{}}]}"#;
        let result = mineru_result_from_body(body).unwrap();
        assert_eq!(result.content_list, "[]");
    }

    #[test]
    fn mineru_file_parse_map_form_and_empty_results() {
        let body = br#"{"results":{"a.pdf":{"content_list":"[]","images":{}}}}"#;
        assert_eq!(mineru_result_from_body(body).unwrap().content_list, "[]");

        let empty = br#"{"results":[]}"#;
        assert!(mineru_result_from_body(empty).unwrap_err().to_string().contains("empty results"));

        let empty_map = br#"{"results":{}}"#;
        assert!(mineru_result_from_body(empty_map).unwrap_err().to_string().contains("empty results"));
    }
}
