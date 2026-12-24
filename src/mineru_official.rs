//! MinerU 官方精准解析 API 客户端。
//!
//! 官方协议（https://mineru.net/apiManage/docs ）为异步流程：
//! 提交任务（本地文件走签名上传，或按维护方提供的 URL 模板提交）→ 轮询任务状态
//! → 下载 `full_zip_url` 结果 ZIP → 解析 `*_content_list.json` 并映射为 HTKnow 的
//! `ContentItem` / images 结构。
//!
//! 安全约束：
//! - Token 只进 `Authorization` 请求头，不写入任何日志、错误消息或报告；
//! - `full_zip_url` / 签名上传 URL 带有临时凭据，同样不落日志；
//! - ZIP 在内存中按条目读取，校验路径与体积，防止路径穿越与解压炸弹。

use std::{collections::HashMap, io::Read, path::Path, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use log::{debug, info, warn};
use serde::Deserialize;

use crate::{config::ServicesConfig, processor::ContentItem};

/// 官方限制：单文件最大 200MB
pub const OFFICIAL_MAX_FILE_BYTES: u64 = 200 * 1024 * 1024;
/// 官方限制：单任务最大 200 页
pub const OFFICIAL_MAX_PAGES: usize = 200;

/// 结果 ZIP 下载体积上限（官方输出远大于源文件的可能性极低，此为兜底）
const MAX_ZIP_DOWNLOAD_BYTES: u64 = 1024 * 1024 * 1024;
/// ZIP 内条目数上限
const MAX_ZIP_ENTRIES: usize = 5000;
/// ZIP 单条目解压后体积上限
const MAX_ENTRY_BYTES: u64 = 128 * 1024 * 1024;
/// ZIP 所有条目解压后总体积上限（防解压炸弹）
const MAX_ZIP_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// content_list.json 体积上限
const MAX_CONTENT_LIST_BYTES: u64 = 64 * 1024 * 1024;
/// 轮询阶段允许的最大连续传输失败次数，超出后判定任务失败（文件可人工重新触发解析）
const MAX_POLL_FAILURES: u32 = 3;

/// 官方 API 支持的图片扩展名（用于结果 ZIP 内的图片识别）
const IMAGE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "jp2"];

/// 任务提交方式
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfficialSubmitMode {
    /// 本地文件经 `/api/v4/file-urls/batch` 申请签名上传地址，PUT 上传后自动入队
    Upload,
    /// 按维护方提供的 URL 模板拼出文件地址，经 `/api/v4/extract/task` 提交
    UrlTemplate(String),
}

/// 官方 API 客户端设置快照（从 `ServicesConfig` 构造并校验）
#[derive(Debug, Clone)]
pub struct OfficialSettings {
    /// Bearer Token（不得写入日志/错误/报告）
    token: String,
    /// API 基础地址，如 `https://mineru.net`
    base_url: String,
    /// 模型版本：pipeline / vlm / MinerU-HTML
    model: String,
    /// 任务提交方式
    pub submit: OfficialSubmitMode,
    /// 轮询间隔
    pub poll_interval: Duration,
    /// 轮询总超时
    pub poll_timeout: Duration,
}

impl OfficialSettings {
    /// 从服务配置构造官方客户端设置；配置不合法时返回可读错误（不输出任何敏感值）
    pub fn from_services(services: &ServicesConfig) -> anyhow::Result<Self> {
        let token = services
            .mineru_token
            .clone()
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| anyhow::anyhow!("HTKNOW_MINERU_TOKEN is required when HTKNOW_MINERU_MODE=official"))?;
        let model = match services.mineru_official_model.trim() {
            "pipeline" | "vlm" | "MinerU-HTML" => services.mineru_official_model.trim().to_string(),
            _ => {
                anyhow::bail!(
                    "unsupported HTKNOW_MINERU_OFFICIAL_MODEL value; expected one of pipeline|vlm|MinerU-HTML"
                )
            }
        };
        let submit = match services.mineru_official_submit.as_str() {
            "url" => {
                let template = services.mineru_official_url_template.clone().ok_or_else(|| {
                    anyhow::anyhow!(
                        "HTKNOW_MINERU_OFFICIAL_URL_TEMPLATE is required when HTKNOW_MINERU_OFFICIAL_SUBMIT=url"
                    )
                })?;
                validate_url_template(&template)?;
                OfficialSubmitMode::UrlTemplate(template)
            }
            _ => OfficialSubmitMode::Upload,
        };
        Ok(Self {
            token,
            base_url: services.mineru_official_base_url.trim_end_matches('/').to_string(),
            model,
            submit,
            poll_interval: Duration::from_secs(services.mineru_poll_interval_secs),
            poll_timeout: Duration::from_secs(services.mineru_poll_timeout_secs),
        })
    }

    fn auth_header(&self) -> anyhow::Result<reqwest::header::HeaderValue> {
        reqwest::header::HeaderValue::from_str(&format!("Bearer {}", self.token))
            .map_err(|_| anyhow::anyhow!("HTKNOW_MINERU_TOKEN contains invalid header characters"))
    }
}

/// 校验 URL 模板占位符，未知占位符视为配置错误
fn validate_url_template(template: &str) -> anyhow::Result<()> {
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        rest = &rest[start..];
        let Some(end) = rest.find('}') else {
            anyhow::bail!("HTKNOW_MINERU_OFFICIAL_URL_TEMPLATE contains an unclosed placeholder");
        };
        let name = &rest[1..end];
        if !matches!(name, "file_id" | "stored_name" | "filename") {
            anyhow::bail!("HTKNOW_MINERU_OFFICIAL_URL_TEMPLATE contains unknown placeholder {{{name}}}");
        }
        rest = &rest[end + 1..];
    }
    if rest.contains('}') {
        anyhow::bail!("HTKNOW_MINERU_OFFICIAL_URL_TEMPLATE contains an unbalanced `}}`");
    }
    Ok(())
}

/// 单个待解析文件的输入
pub struct OfficialParseInput<'a> {
    pub file_path: &'a str,
    pub file_id: i64,
    pub filename: &'a str,
    /// 0 起、闭区间的页码范围；None 表示整本
    pub page_range: Option<(usize, usize)>,
}

/// 解析产物，对应 processor 线协议的 `content_list`（JSON 字符串）与 `images`（base64 data URI）
#[derive(Debug)]
pub struct OfficialParseOutput {
    pub content_list_json: String,
    pub images: HashMap<String, String>,
}

/// 官方响应信封：code=0 成功，其余为业务错误
#[derive(Debug, Deserialize)]
struct Envelope<T> {
    code: i64,
    #[serde(default)]
    msg: String,
    data: Option<T>,
}

#[derive(Debug, Deserialize)]
struct CreateTaskData {
    task_id: String,
}

#[derive(Debug, Deserialize)]
struct BatchUploadData {
    batch_id: String,
    file_urls: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
struct TaskStateData {
    #[serde(default)]
    state: String,
    #[serde(default)]
    err_msg: String,
    #[serde(default)]
    full_zip_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BatchResultItem {
    #[serde(default)]
    file_name: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    err_msg: String,
    #[serde(default)]
    full_zip_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BatchResultsData {
    #[serde(default)]
    extract_result: Vec<BatchResultItem>,
}

/// 已提交任务的句柄：批量上传按 batch_id + 文件名匹配，URL 提交按 task_id 查询
enum TaskHandle {
    Batch { batch_id: String, file_name: String },
    Task { task_id: String },
}

/// 读取官方解析结果：提交任务、轮询状态、下载并映射结果 ZIP
pub async fn parse_document(
    client: &reqwest::Client, settings: &OfficialSettings, input: &OfficialParseInput<'_>,
) -> anyhow::Result<OfficialParseOutput> {
    precheck_input(input)?;
    let handle = submit_task(client, settings, input).await?;
    let zip_bytes = poll_and_download(client, settings, &handle).await?;
    let (items, images) = parse_result_zip(&zip_bytes)?;
    let content_list_json = serde_json::to_string(&items)?;
    Ok(OfficialParseOutput { content_list_json, images })
}

/// 提交前的本地校验：文件存在、大小不超过官方限制、页码范围合法
fn precheck_input(input: &OfficialParseInput<'_>) -> anyhow::Result<()> {
    let meta = std::fs::metadata(input.file_path)
        .map_err(|err| anyhow::anyhow!("cannot read file {} before MinerU submit: {err}", input.filename))?;
    if meta.len() > OFFICIAL_MAX_FILE_BYTES {
        anyhow::bail!(
            "file {} is {} bytes, exceeding the MinerU official API limit of 200MB",
            input.filename,
            meta.len()
        );
    }
    if let Some((start, end)) = input.page_range {
        if start > end {
            anyhow::bail!("invalid page range {start}-{end} for {}", input.filename);
        }
        if end - start + 1 > OFFICIAL_MAX_PAGES {
            anyhow::bail!(
                "page range {start}-{end} for {} exceeds the MinerU official API limit of {} pages per task",
                input.filename,
                OFFICIAL_MAX_PAGES
            );
        }
    }
    Ok(())
}

/// 官方 page_ranges 参数为 1 起闭区间，把内部 0 起闭区间转换为 "start-end"
fn page_ranges_param(page_range: Option<(usize, usize)>) -> Option<String> {
    page_range.map(|(start, end)| format!("{}-{}", start + 1, end + 1))
}

/// 提交解析任务，返回任务句柄
async fn submit_task(
    client: &reqwest::Client, settings: &OfficialSettings, input: &OfficialParseInput<'_>,
) -> anyhow::Result<TaskHandle> {
    match &settings.submit {
        OfficialSubmitMode::Upload => submit_by_upload(client, settings, input).await,
        OfficialSubmitMode::UrlTemplate(template) => submit_by_url(client, settings, input, template).await,
    }
}

async fn submit_by_upload(
    client: &reqwest::Client, settings: &OfficialSettings, input: &OfficialParseInput<'_>,
) -> anyhow::Result<TaskHandle> {
    #[derive(serde::Serialize)]
    struct BatchFile<'a> {
        name: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        page_ranges: Option<String>,
    }
    #[derive(serde::Serialize)]
    struct BatchRequest<'a> {
        files: Vec<BatchFile<'a>>,
        model_version: &'a str,
        language: &'a str,
        enable_formula: bool,
        enable_table: bool,
    }

    let url = format!("{}/api/v4/file-urls/batch", settings.base_url);
    let body = BatchRequest {
        files: vec![BatchFile { name: input.filename, page_ranges: page_ranges_param(input.page_range) }],
        model_version: &settings.model,
        language: "ch",
        enable_formula: true,
        enable_table: true,
    };
    let response = client
        .post(&url)
        .header(reqwest::header::AUTHORIZATION, settings.auth_header()?)
        .json(&body)
        .send()
        .await
        .map_err(|err| anyhow::anyhow!("MinerU official API batch request failed: {err}"))?;
    let envelope: Envelope<BatchUploadData> = decode_envelope(response, "batch upload").await?;
    let data = envelope.data.ok_or_else(|| anyhow::anyhow!("MinerU official API batch request returned empty data"))?;
    let upload_url = data
        .file_urls
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("MinerU official API batch request returned no upload URL"))?;
    debug!("MinerU official upload URL granted for batch_id={}", data.batch_id);

    // 官方要求 PUT 上传文件体，无需 Content-Type；上传 URL 带签名，不落日志
    let file = tokio::fs::File::open(input.file_path)
        .await
        .map_err(|err| anyhow::anyhow!("cannot open file {} for MinerU upload: {err}", input.filename))?;
    let file_size = file.metadata().await?.len();
    let upload_response = client
        .put(&upload_url)
        .body(reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(file)))
        .header(reqwest::header::CONTENT_LENGTH, file_size.to_string())
        .send()
        .await
        .map_err(|err| anyhow::anyhow!("MinerU official file upload failed: {err}"))?;
    let status = upload_response.status();
    if !status.is_success() {
        let body = upload_response.bytes().await.unwrap_or_default();
        anyhow::bail!("MinerU official file upload failed with HTTP {}: {}", status, summarize_body(&body));
    }
    info!("MinerU official file uploaded, batch_id={}", data.batch_id);
    Ok(TaskHandle::Batch { batch_id: data.batch_id, file_name: input.filename.to_string() })
}

async fn submit_by_url(
    client: &reqwest::Client, settings: &OfficialSettings, input: &OfficialParseInput<'_>, template: &str,
) -> anyhow::Result<TaskHandle> {
    let stored_name = Path::new(input.file_path).file_name().and_then(|name| name.to_str()).unwrap_or(input.filename);
    let file_url = template
        .replace("{file_id}", &input.file_id.to_string())
        .replace("{stored_name}", &percent_encode(stored_name))
        .replace("{filename}", &percent_encode(input.filename));
    debug!("MinerU official task submit via maintainer URL for file {}", input.filename);

    #[derive(serde::Serialize)]
    struct CreateTaskRequest {
        url: String,
        model_version: String,
        language: String,
        enable_formula: bool,
        enable_table: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        page_ranges: Option<String>,
    }
    let url = format!("{}/api/v4/extract/task", settings.base_url);
    let body = CreateTaskRequest {
        url: file_url,
        model_version: settings.model.clone(),
        language: "ch".to_string(),
        enable_formula: true,
        enable_table: true,
        page_ranges: page_ranges_param(input.page_range),
    };
    let response = client
        .post(&url)
        .header(reqwest::header::AUTHORIZATION, settings.auth_header()?)
        .json(&body)
        .send()
        .await
        .map_err(|err| anyhow::anyhow!("MinerU official API task creation failed: {err}"))?;
    let envelope: Envelope<CreateTaskData> = decode_envelope(response, "task creation").await?;
    let data = envelope.data.ok_or_else(|| anyhow::anyhow!("MinerU official API task creation returned empty data"))?;
    info!("MinerU official task created, task_id={}", data.task_id);
    Ok(TaskHandle::Task { task_id: data.task_id })
}

/// 统一处理官方响应：非 2xx、业务 code != 0、缺少 data 均返回可读错误
async fn decode_envelope<T: serde::de::DeserializeOwned>(
    response: reqwest::Response, action: &str,
) -> anyhow::Result<Envelope<T>> {
    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|err| anyhow::anyhow!("MinerU official API {action} response read failed: {err}"))?;
    if !status.is_success() {
        anyhow::bail!("MinerU official API {action} failed with HTTP {}: {}", status, summarize_body(&body));
    }
    let envelope: Envelope<T> = serde_json::from_slice(&body).map_err(|err| {
        anyhow::anyhow!("MinerU official API {action} returned malformed JSON ({err}): {}", summarize_body(&body))
    })?;
    if envelope.code != 0 {
        anyhow::bail!(
            "MinerU official API {action} rejected the request (code {}): {}",
            envelope.code,
            if envelope.msg.is_empty() { "<no message>" } else { envelope.msg.as_str() }
        );
    }
    Ok(envelope)
}

/// 截断响应体用于错误信息（响应体不含本端凭据，但仍限制长度避免刷屏）
fn summarize_body(body: &[u8]) -> String {
    const MAX_CHARS: usize = 300;
    let raw = String::from_utf8_lossy(body).trim().to_string();
    if raw.is_empty() {
        return "<empty response body>".to_string();
    }
    if raw.chars().count() > MAX_CHARS {
        format!("{}...(truncated, {} bytes)", raw.chars().take(MAX_CHARS).collect::<String>(), body.len())
    } else {
        raw
    }
}

fn percent_encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// 轮询任务直至完成/失败/超时，然后下载结果 ZIP（带体积上限）
async fn poll_and_download(
    client: &reqwest::Client, settings: &OfficialSettings, handle: &TaskHandle,
) -> anyhow::Result<Vec<u8>> {
    let deadline = std::time::Instant::now() + settings.poll_timeout;
    let mut failures = 0u32;
    loop {
        match poll_once(client, settings, handle).await {
            Ok(PollOutcome::Done(zip_url)) => return download_zip(client, &zip_url).await,
            Ok(PollOutcome::Pending) => {}
            Ok(PollOutcome::Failed(reason)) => {
                anyhow::bail!("MinerU official parsing task failed: {reason}");
            }
            Err(err) => {
                failures += 1;
                if failures >= MAX_POLL_FAILURES {
                    anyhow::bail!("MinerU official task polling failed after {failures} attempts: {err}");
                }
                warn!("MinerU official task polling error (attempt {failures}/{MAX_POLL_FAILURES}): {err}");
            }
        }
        if std::time::Instant::now() >= deadline {
            anyhow::bail!("MinerU official parsing task timed out after {} seconds", settings.poll_timeout.as_secs());
        }
        tokio::time::sleep(settings.poll_interval).await;
    }
}

enum PollOutcome {
    Done(String),
    Pending,
    Failed(String),
}

async fn poll_once(
    client: &reqwest::Client, settings: &OfficialSettings, handle: &TaskHandle,
) -> anyhow::Result<PollOutcome> {
    match handle {
        TaskHandle::Task { task_id } => {
            let url = format!("{}/api/v4/extract/task/{}", settings.base_url, task_id);
            let response = client
                .get(&url)
                .header(reqwest::header::AUTHORIZATION, settings.auth_header()?)
                .send()
                .await
                .map_err(|err| anyhow::anyhow!("task status request failed: {err}"))?;
            let envelope: Envelope<TaskStateData> = decode_envelope(response, "task status").await?;
            let data =
                envelope.data.ok_or_else(|| anyhow::anyhow!("MinerU official API task status returned empty data"))?;
            Ok(classify_state(data.state, data.err_msg, data.full_zip_url))
        }
        TaskHandle::Batch { batch_id, file_name } => {
            let url = format!("{}/api/v4/extract-results/batch/{}", settings.base_url, batch_id);
            let response = client
                .get(&url)
                .header(reqwest::header::AUTHORIZATION, settings.auth_header()?)
                .send()
                .await
                .map_err(|err| anyhow::anyhow!("batch status request failed: {err}"))?;
            let envelope: Envelope<BatchResultsData> = decode_envelope(response, "batch status").await?;
            let data =
                envelope.data.ok_or_else(|| anyhow::anyhow!("MinerU official API batch status returned empty data"))?;
            let item = if data.extract_result.len() == 1 {
                data.extract_result.into_iter().next()
            } else {
                data.extract_result.into_iter().find(|item| item.file_name == *file_name)
            }
            .ok_or_else(|| anyhow::anyhow!("MinerU official API batch status has no result for file {file_name}"))?;
            Ok(classify_state(item.state, item.err_msg, item.full_zip_url))
        }
    }
}

fn classify_state(state: String, err_msg: String, full_zip_url: Option<String>) -> PollOutcome {
    match state.as_str() {
        "done" => match full_zip_url {
            Some(url) if !url.is_empty() => PollOutcome::Done(url),
            _ => PollOutcome::Failed("task is done but full_zip_url is missing".to_string()),
        },
        "failed" => PollOutcome::Failed(if err_msg.is_empty() { "unknown error".to_string() } else { err_msg }),
        // waiting-file / pending / running / converting 均为中间态
        _ => PollOutcome::Pending,
    }
}

/// 下载结果 ZIP，限制下载体积
async fn download_zip(client: &reqwest::Client, url: &str) -> anyhow::Result<Vec<u8>> {
    let response =
        client.get(url).send().await.map_err(|err| anyhow::anyhow!("MinerU result zip download failed: {err}"))?;
    let status = response.status();
    if !status.is_success() {
        let body = response.bytes().await.unwrap_or_default();
        anyhow::bail!("MinerU result zip download failed with HTTP {}: {}", status, summarize_body(&body));
    }
    let mut stream = response.bytes_stream();
    let mut bytes = Vec::new();
    use futures::StreamExt;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|err| anyhow::anyhow!("MinerU result zip download interrupted: {err}"))?;
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > MAX_ZIP_DOWNLOAD_BYTES {
            anyhow::bail!("MinerU result zip exceeds the {} bytes download limit", MAX_ZIP_DOWNLOAD_BYTES);
        }
    }
    Ok(bytes)
}

/// 校验 ZIP 条目路径：拒绝绝对路径、盘符、反斜杠与 `..` 穿越（本模块只按条目名在内存中读取，不落到磁盘）
fn is_safe_entry_name(name: &str) -> bool {
    if name.is_empty() || name.contains('\0') || name.contains('\\') {
        return false;
    }
    // Windows 盘符路径（C:...）在任何平台都拒绝，避免跨平台语义漂移
    let mut chars = name.chars();
    if let (Some(first), Some(':')) = (chars.next(), chars.next())
        && first.is_ascii_alphabetic()
    {
        return false;
    }
    let path = Path::new(name);
    if path.is_absolute() {
        return false;
    }
    use std::path::Component;
    !path
        .components()
        .any(|component| matches!(component, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
}

fn image_extension_of(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("").to_ascii_lowercase();
    IMAGE_EXTENSIONS.into_iter().find(|candidate| *candidate == ext)
}

fn image_basename(name: &str) -> Option<String> {
    let base = Path::new(name).file_name()?.to_str()?;
    (!base.is_empty()).then(|| base.to_string())
}

/// 结果 ZIP 条目元数据（只读，不落盘）
struct EntryMeta {
    index: usize,
    name: String,
    size: u64,
    is_dir: bool,
}

/// 在内存中解析结果 ZIP，返回 ContentItem 列表与 basename -> data URI 的图片映射
fn parse_result_zip(zip_bytes: &[u8]) -> anyhow::Result<(Vec<ContentItem>, HashMap<String, String>)> {
    let reader = std::io::Cursor::new(zip_bytes);
    let mut archive =
        zip::ZipArchive::new(reader).map_err(|err| anyhow::anyhow!("MinerU result zip is unreadable: {err}"))?;
    if archive.len() > MAX_ZIP_ENTRIES {
        anyhow::bail!("MinerU result zip has {} entries, exceeding the limit {MAX_ZIP_ENTRIES}", archive.len());
    }

    let mut entries: Vec<EntryMeta> = Vec::with_capacity(archive.len());
    let mut total_size = 0u64;
    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .map_err(|err| anyhow::anyhow!("MinerU result zip entry {index} is unreadable: {err}"))?;
        let name = file.name().to_string();
        if !file.is_dir() {
            if !is_safe_entry_name(&name) {
                anyhow::bail!("MinerU result zip contains an unsafe entry path: {name:?}");
            }
            total_size = total_size.saturating_add(file.size());
            if file.size() > MAX_ENTRY_BYTES {
                anyhow::bail!(
                    "MinerU result zip entry {name:?} is {} bytes, exceeding the single entry limit {MAX_ENTRY_BYTES}",
                    file.size()
                );
            }
            if total_size > MAX_ZIP_TOTAL_BYTES {
                anyhow::bail!(
                    "MinerU result zip exceeds the total uncompressed size limit {MAX_ZIP_TOTAL_BYTES} bytes"
                );
            }
        }
        entries.push(EntryMeta { index, name, size: file.size(), is_dir: file.is_dir() });
    }

    // 定位 *_content_list.json：优先根目录下唯一的匹配项
    let content_list_candidates: Vec<usize> = entries
        .iter()
        .filter(|entry| {
            !entry.is_dir
                && entry
                    .name
                    .rsplit_once('/')
                    .map(|(_, base)| base)
                    .unwrap_or(&entry.name)
                    .ends_with("_content_list.json")
        })
        .map(|entry| entry.index)
        .collect();
    let content_list_index = match content_list_candidates.len() {
        0 => anyhow::bail!("MinerU result zip is missing the *_content_list.json result file"),
        1 => content_list_candidates[0],
        _ => {
            let root_matches: Vec<usize> = content_list_candidates
                .iter()
                .copied()
                .filter(|index| {
                    let name = &entries[*index].name;
                    !name.contains('/')
                })
                .collect();
            match root_matches.len() {
                1 => root_matches[0],
                _ => anyhow::bail!("MinerU result zip contains multiple *_content_list.json files"),
            }
        }
    };
    let content_list_entry = &entries[content_list_index];
    if content_list_entry.size > MAX_CONTENT_LIST_BYTES {
        anyhow::bail!(
            "MinerU result zip content_list.json is {} bytes, exceeding the limit {MAX_CONTENT_LIST_BYTES}",
            content_list_entry.size
        );
    }

    let content_list_bytes = {
        let mut file = archive
            .by_index(content_list_index)
            .map_err(|err| anyhow::anyhow!("cannot read content_list.json from MinerU result zip: {err}"))?;
        let mut bytes = Vec::with_capacity(content_list_entry.size as usize);
        file.read_to_end(&mut bytes)
            .map_err(|err| anyhow::anyhow!("cannot read content_list.json from MinerU result zip: {err}"))?;
        bytes
    };
    let mut items: Vec<ContentItem> = serde_json::from_slice(&content_list_bytes)
        .map_err(|err| anyhow::anyhow!("MinerU result zip content_list.json is malformed ({err})"))?;

    // 官方 v2 content_list 的 img_path 为 zip 内相对路径（如 images/xxx.png）。
    // HTKnow 的图片服务与存储均以 basename 为口径，这里统一回填为 images/{basename}。
    let mut images: HashMap<String, String> = HashMap::new();
    for item in &mut items {
        // 行间公式保留正文（text_format=latex），类型映射为 text 以便进入切片正文
        if item.typ == "interline_equation" && item.text.is_some() {
            item.typ = "text".to_string();
        }
        let Some(img_path) = item.img_path.take() else { continue };
        if !is_safe_entry_name(&img_path) {
            warn!("Dropping unsafe img_path from MinerU content_list: {img_path:?}");
            continue;
        }
        let Some(base) = image_basename(&img_path) else { continue };
        if images.contains_key(&base) {
            item.img_path = Some(format!("images/{base}"));
            continue;
        }
        // 先按完整路径精确匹配，再退回 basename 匹配（防御 zip 内目录层级差异）
        let entry_index = find_image_entry(&entries, &img_path, &base);
        let Some(entry_index) = entry_index else {
            warn!("MinerU result zip is missing image {img_path:?}; dropping the reference");
            continue;
        };
        let entry_name = entries[entry_index].name.clone();
        let bytes = {
            let mut file = archive
                .by_index(entry_index)
                .map_err(|err| anyhow::anyhow!("cannot read image {entry_name:?} from MinerU result zip: {err}"))?;
            let mut bytes = Vec::with_capacity(entries[entry_index].size as usize);
            file.read_to_end(&mut bytes)
                .map_err(|err| anyhow::anyhow!("cannot read image {entry_name:?} from MinerU result zip: {err}"))?;
            bytes
        };
        let mime = mime_guess::from_path(&base).first_or_octet_stream().essence_str().to_string();
        images.insert(base.clone(), format!("data:{mime};base64,{}", STANDARD.encode(bytes)));
        item.img_path = Some(format!("images/{base}"));
    }
    Ok((items, images))
}

fn find_image_entry(entries: &[EntryMeta], img_path: &str, base: &str) -> Option<usize> {
    entries
        .iter()
        .find(|entry| !entry.is_dir && entry.name == img_path && image_extension_of(&entry.name).is_some())
        .map(|entry| entry.index)
        .or_else(|| {
            entries
                .iter()
                .find(|entry| {
                    !entry.is_dir
                        && image_extension_of(&entry.name).is_some()
                        && image_basename(&entry.name).as_deref() == Some(base)
                })
                .map(|entry| entry.index)
        })
}

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque, io::Write, sync::{Arc, Mutex}, time::Duration
    };

    use axum::{
        Json, Router, body::Bytes, extract::{Request, State}, http::{HeaderMap, StatusCode}, response::{IntoResponse, Response}, routing::{get, post, put}
    };
    use serde_json::{Value, json};

    use super::*;

    /// 1x1 透明 PNG，用于结果 ZIP 内的图片条目
    const PNG_1X1: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00,
        0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00,
        0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D,
        0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    /// 手工构造 ZIP：真实数据仅 `data` 大小，但中央目录声明超大体积（模拟解压炸弹头部）
    fn fabricate_zip_with_lying_size(name: &str, declared_size: u64, data: &[u8]) -> Vec<u8> {
        let name_bytes = name.as_bytes();
        let declared = (declared_size as u32).to_le_bytes();
        let mut out = Vec::new();
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&0u32.to_le_bytes()); // crc32
        out.extend_from_slice(&declared); // compressed size（声明值）
        out.extend_from_slice(&declared); // uncompressed size（声明值）
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);
        let cd_offset = out.len() as u32;
        out.extend_from_slice(b"PK\x01\x02");
        out.extend_from_slice(&20u16.to_le_bytes()); // version made by
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0u16.to_le_bytes()); // date
        out.extend_from_slice(&0u32.to_le_bytes()); // crc32
        out.extend_from_slice(&declared);
        out.extend_from_slice(&declared);
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra
        out.extend_from_slice(&0u16.to_le_bytes()); // comment
        out.extend_from_slice(&0u16.to_le_bytes()); // disk
        out.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        out.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        out.extend_from_slice(&0u32.to_le_bytes()); // local header offset
        out.extend_from_slice(name_bytes);
        let cd_size = out.len() as u32 - cd_offset;
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes()); // disk
        out.extend_from_slice(&0u16.to_le_bytes()); // cd disk
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // comment len
        out
    }

    fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            writer.start_file(*name, zip::write::SimpleFileOptions::default()).expect("start zip entry");
            writer.write_all(bytes).expect("write zip entry");
        }
        writer.finish().expect("finish zip").into_inner()
    }

    fn sample_content_list() -> Vec<u8> {
        json!([
            {"type": "text", "text": "你好世界", "text_level": 1, "page_idx": 0, "bbox": [1.0, 2.0, 3.0, 4.0]},
            {"type": "image", "img_path": "images/abc.png", "img_caption": ["图 1"], "page_idx": 0, "bbox": [0.0, 0.0, 10.0, 10.0]},
            {"type": "interline_equation", "text": "E=mc^2", "text_format": "latex", "page_idx": 0, "bbox": [1.0, 1.0, 5.0, 5.0]},
        ])
        .to_string()
        .into_bytes()
    }

    fn sample_zip() -> Vec<u8> {
        build_zip(&[
            ("demo_content_list.json", &sample_content_list()),
            ("full.md", b"# demo"),
            ("images/abc.png", PNG_1X1),
            ("demo_model.json", b"{}"),
        ])
    }

    /// 模拟官方服务的共享状态
    #[derive(Default)]
    struct MockState {
        /// 每个端点收到的 Authorization 头
        auths: Mutex<Vec<Option<String>>>,
        /// PUT 上传收到的文件内容
        uploads: Mutex<Vec<Vec<u8>>>,
        /// POST 端点收到的 JSON 请求体
        post_bodies: Mutex<Vec<Value>>,
        /// 轮询脚本：依次弹出的 data JSON
        poll_script: Mutex<VecDeque<Value>>,
        /// 任务创建响应覆盖（状态码, JSON）
        create_override: Mutex<Option<(StatusCode, Value)>>,
        /// ZIP 下载响应覆盖（状态码, bytes）
        zip_override: Mutex<Option<(StatusCode, Vec<u8>)>>,
        zip_bytes: Mutex<Vec<u8>>,
        base_url: Mutex<String>,
    }

    fn record_auth(state: &MockState, headers: &HeaderMap) {
        state.auths.lock().unwrap().push(headers.get("authorization").map(|value| value.to_str().unwrap().to_string()));
    }

    async fn read_json(req: Request) -> Value {
        let bytes = axum::body::to_bytes(req.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    }

    async fn h_batch_upload(State(state): State<Arc<MockState>>, req: Request) -> Response {
        record_auth(&state, req.headers());
        let body = read_json(req).await;
        state.post_bodies.lock().unwrap().push(body);
        if let Some((status, value)) = state.create_override.lock().unwrap().clone() {
            return (status, Json(value)).into_response();
        }
        let base = state.base_url.lock().unwrap().clone();
        Json(json!({
            "code": 0,
            "msg": "ok",
            "data": { "batch_id": "batch-1", "file_urls": [format!("{base}/upload-target")] },
        }))
        .into_response()
    }

    async fn h_create_task(State(state): State<Arc<MockState>>, req: Request) -> Response {
        record_auth(&state, req.headers());
        let body = read_json(req).await;
        state.post_bodies.lock().unwrap().push(body);
        if let Some((status, value)) = state.create_override.lock().unwrap().clone() {
            return (status, Json(value)).into_response();
        }
        Json(json!({ "code": 0, "msg": "ok", "data": { "task_id": "task-1" } })).into_response()
    }

    async fn h_upload_target(State(state): State<Arc<MockState>>, headers: HeaderMap, body: Bytes) -> Response {
        record_auth(&state, &headers);
        state.uploads.lock().unwrap().push(body.to_vec());
        StatusCode::OK.into_response()
    }

    async fn h_poll_batch(State(state): State<Arc<MockState>>, headers: HeaderMap) -> Response {
        record_auth(&state, &headers);
        let script = state.poll_script.lock().unwrap().pop_front();
        let Some(data) = script else {
            return Json(json!({ "code": -60012, "msg": "找不到任务", "data": null })).into_response();
        };
        Json(json!({ "code": 0, "msg": "ok", "data": data })).into_response()
    }

    async fn h_poll_task(State(state): State<Arc<MockState>>, headers: HeaderMap) -> Response {
        record_auth(&state, &headers);
        let script = state.poll_script.lock().unwrap().pop_front();
        let Some(data) = script else {
            return Json(json!({ "code": -60012, "msg": "找不到任务", "data": null })).into_response();
        };
        Json(json!({ "code": 0, "msg": "ok", "data": data })).into_response()
    }

    async fn h_zip(State(state): State<Arc<MockState>>, headers: HeaderMap) -> Response {
        record_auth(&state, &headers);
        if let Some((status, bytes)) = state.zip_override.lock().unwrap().clone() {
            return (status, bytes).into_response();
        }
        state.zip_bytes.lock().unwrap().clone().into_response()
    }

    fn upload_router(state: Arc<MockState>) -> Router {
        Router::new()
            .route("/api/v4/file-urls/batch", post(h_batch_upload))
            .route("/upload-target", put(h_upload_target))
            .route("/api/v4/extract-results/batch/{id}", get(h_poll_batch))
            .route("/zip", get(h_zip))
            .with_state(state)
    }

    fn url_router_pending_routes() -> Router<Arc<MockState>> {
        Router::new()
            .route("/api/v4/extract/task", post(h_create_task))
            .route("/api/v4/extract/task/{id}", get(h_poll_task))
            .route("/zip", get(h_zip))
    }

    /// 启动模拟官方服务，返回 (base_url, state, server)。router 需为待注入 state 的形式。
    async fn spawn_mock(router: Router<Arc<MockState>>) -> (String, Arc<MockState>, tokio::task::JoinHandle<()>) {
        let state = Arc::new(MockState::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{addr}");
        *state.base_url.lock().unwrap() = base_url.clone();
        let serve_state = state.clone();
        let server = tokio::spawn(async move { axum::serve(listener, router.with_state(serve_state)).await.unwrap() });
        (base_url, state, server)
    }

    fn test_settings(base_url: &str) -> OfficialSettings {
        OfficialSettings {
            token: "test-token".to_string(),
            base_url: base_url.to_string(),
            model: "pipeline".to_string(),
            submit: OfficialSubmitMode::Upload,
            poll_interval: Duration::from_millis(5),
            poll_timeout: Duration::from_secs(5),
        }
    }

    fn test_input(file_path: &str, page_range: Option<(usize, usize)>) -> OfficialParseInput<'_> {
        OfficialParseInput { file_path, file_id: 42, filename: "demo.pdf", page_range }
    }

    fn write_temp_file(name: &str, content: &[u8]) -> String {
        let path = std::env::temp_dir().join(format!("mineru-official-test-{}-{name}", std::process::id()));
        std::fs::write(&path, content).unwrap();
        path.to_string_lossy().to_string()
    }

    fn push_done_with_zip(state: &MockState, base_url: &str) {
        state.poll_script.lock().unwrap().push_back(json!({
            "batch_id": "batch-1",
            "extract_result": [{
                "file_name": "demo.pdf",
                "state": "done",
                "err_msg": "",
                "full_zip_url": format!("{base_url}/zip"),
            }],
        }));
    }

    #[tokio::test]
    async fn upload_flow_submits_polls_and_maps_zip() {
        let (base_url, state, _server) = spawn_mock(upload_router_pending_routes()).await;
        *state.zip_bytes.lock().unwrap() = sample_zip();
        {
            let mut script = state.poll_script.lock().unwrap();
            for state_name in ["waiting-file", "pending", "running", "converting"] {
                script.push_back(json!({
                    "batch_id": "batch-1",
                    "extract_result": [{ "file_name": "demo.pdf", "state": state_name, "err_msg": "" }],
                }));
            }
            script.push_back(json!({
                "batch_id": "batch-1",
                "extract_result": [{
                    "file_name": "demo.pdf",
                    "state": "done",
                    "err_msg": "",
                    "full_zip_url": format!("{base_url}/zip"),
                }],
            }));
        }

        let file_path = write_temp_file("flow.pdf", b"%PDF-1.4 fake");
        let settings = test_settings(&base_url);
        let client = reqwest::Client::new();
        let output = parse_document(&client, &settings, &test_input(&file_path, None)).await.expect("parse failed");

        // 内容映射：文本、图片（img_caption 别名 + img_path 回填）、行间公式转 text
        let items: Vec<crate::processor::ContentItem> = serde_json::from_str(&output.content_list_json).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].typ, "text");
        assert_eq!(items[0].text.as_deref(), Some("你好世界"));
        assert_eq!(items[1].typ, "image");
        assert_eq!(items[1].img_path.as_deref(), Some("images/abc.png"));
        assert_eq!(items[1].image_caption.as_deref(), Some(&["图 1".to_string()][..]));
        assert_eq!(items[2].typ, "text");
        assert_eq!(items[2].text.as_deref(), Some("E=mc^2"));

        // 图片转换为 data URI，键为 basename
        let data_uri = output.images.get("abc.png").expect("image missing");
        assert_eq!(data_uri, &format!("data:image/png;base64,{}", STANDARD.encode(PNG_1X1)));

        // 鉴权头贯穿提交与轮询；签名上传地址与 ZIP 下载（CDN 地址）不带 Token。
        // 请求顺序：batch 提交、PUT 上传、4 次中间态轮询、1 次 done 轮询、ZIP 下载。
        let auths = state.auths.lock().unwrap().clone();
        assert_eq!(auths.len(), 8, "unexpected request count: {auths:?}");
        assert_eq!(auths[0].as_deref(), Some("Bearer test-token"), "batch request must carry token");
        assert!(auths[1].is_none(), "signed upload URL must not carry our token");
        for (index, auth) in auths[2..7].iter().enumerate() {
            assert_eq!(auth.as_deref(), Some("Bearer test-token"), "poll request {} missing token", index + 1);
        }
        assert!(auths[7].is_none(), "zip download must not carry our token");

        // 上传内容与源文件一致；批请求体符合官方协议
        assert_eq!(state.uploads.lock().unwrap()[0], b"%PDF-1.4 fake");
        let bodies = state.post_bodies.lock().unwrap().clone();
        assert_eq!(bodies[0]["files"][0]["name"], "demo.pdf");
        assert!(bodies[0]["files"][0].get("page_ranges").is_none());
        assert_eq!(bodies[0]["model_version"], "pipeline");
        assert_eq!(bodies[0]["language"], "ch");
    }

    /// 与 upload_router 相同，但由 spawn_mock 注入 state，便于在启动前配置响应脚本
    fn upload_router_pending_routes() -> Router<Arc<MockState>> {
        Router::new()
            .route("/api/v4/file-urls/batch", post(h_batch_upload))
            .route("/upload-target", put(h_upload_target))
            .route("/api/v4/extract-results/batch/{id}", get(h_poll_batch))
            .route("/zip", get(h_zip))
    }

    #[tokio::test]
    async fn upload_flow_sends_page_ranges_for_split_chunks() {
        let (base_url, state, _server) = spawn_mock(upload_router_pending_routes()).await;
        *state.zip_bytes.lock().unwrap() = sample_zip();
        push_done_with_zip(&state, &base_url);

        let file_path = write_temp_file("range.pdf", b"%PDF-1.4 fake");
        let settings = test_settings(&base_url);
        let client = reqwest::Client::new();
        // 内部分页为 0 起闭区间，官方 page_ranges 应为 1 起闭区间
        parse_document(&client, &settings, &test_input(&file_path, Some((50, 99)))).await.unwrap();
        let bodies = state.post_bodies.lock().unwrap().clone();
        assert_eq!(bodies[0]["files"][0]["page_ranges"], "51-100");
    }

    #[tokio::test]
    async fn url_flow_submits_via_template_and_polls_task() {
        let (base_url, state, _server) = spawn_mock(url_router_pending_routes()).await;
        *state.zip_bytes.lock().unwrap() = sample_zip();
        state.poll_script.lock().unwrap().push_back(json!({ "task_id": "task-1", "state": "running", "err_msg": "" }));
        state.poll_script.lock().unwrap().push_back(json!({
            "task_id": "task-1",
            "state": "done",
            "err_msg": "",
            "full_zip_url": format!("{base_url}/zip"),
        }));

        // 使用已知文件名，便于断言模板替换结果
        let file_path = std::env::temp_dir().join(format!("mineru-official-test-{}-url-demo.pdf", std::process::id()));
        std::fs::write(&file_path, b"%PDF-1.4 fake").unwrap();
        let stored_name = file_path.file_name().unwrap().to_str().unwrap().to_string();
        let mut settings = test_settings(&base_url);
        settings.submit =
            OfficialSubmitMode::UrlTemplate("https://files.example.com/{file_id}/{stored_name}/{filename}".to_string());
        let client = reqwest::Client::new();
        let output = parse_document(&client, &settings, &test_input(file_path.to_string_lossy().as_ref(), None))
            .await
            .expect("parse failed");

        let bodies = state.post_bodies.lock().unwrap().clone();
        assert_eq!(
            bodies[0]["url"],
            format!("https://files.example.com/42/{stored_name}/demo.pdf"),
            "模板占位符必须替换为 URL 编码后的值"
        );
        assert!(output.content_list_json.contains("你好世界"));
        std::fs::remove_file(&file_path).ok();
    }

    #[tokio::test]
    async fn create_rejected_with_http_status_reports_no_token() {
        let (base_url, state, _server) = spawn_mock(upload_router_pending_routes()).await;
        *state.create_override.lock().unwrap() =
            Some((StatusCode::UNAUTHORIZED, json!({ "code": "A0202", "msg": "Token 错误" })));
        let file_path = write_temp_file("auth.pdf", b"%PDF-1.4 fake");
        let settings = test_settings(&base_url);
        let client = reqwest::Client::new();
        let err = parse_document(&client, &settings, &test_input(&file_path, None)).await.unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("HTTP 401"), "unexpected error: {message}");
        assert!(!message.contains("test-token"), "error must not leak the token");
    }

    #[tokio::test]
    async fn create_business_error_code_is_forwarded() {
        let (base_url, state, _server) = spawn_mock(upload_router_pending_routes()).await;
        *state.create_override.lock().unwrap() =
            Some((StatusCode::OK, json!({ "code": -60006, "msg": "文件页数超过限制", "data": null })));
        let file_path = write_temp_file("pages.pdf", b"%PDF-1.4 fake");
        let settings = test_settings(&base_url);
        let client = reqwest::Client::new();
        let err = parse_document(&client, &settings, &test_input(&file_path, None)).await.unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("文件页数超过限制"), "unexpected error: {message}");
        assert!(message.contains("-60006"));
    }

    #[tokio::test]
    async fn malformed_create_response_is_readable_error() {
        let (base_url, state, _server) = spawn_mock(upload_router_pending_routes()).await;
        *state.create_override.lock().unwrap() = Some((StatusCode::OK, json!("not-an-envelope")));
        let file_path = write_temp_file("malformed.pdf", b"%PDF-1.4 fake");
        let settings = test_settings(&base_url);
        let client = reqwest::Client::new();
        let err = parse_document(&client, &settings, &test_input(&file_path, None)).await.unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("malformed JSON"), "unexpected error: {message}");
    }

    #[tokio::test]
    async fn failed_task_state_forwards_err_msg() {
        let (base_url, state, _server) = spawn_mock(upload_router_pending_routes()).await;
        state.poll_script.lock().unwrap().push_back(json!({
            "batch_id": "batch-1",
            "extract_result": [{
                "file_name": "demo.pdf",
                "state": "failed",
                "err_msg": "文件格式不支持，请上传符合要求的文件类型",
            }],
        }));
        let file_path = write_temp_file("failed.pdf", b"%PDF-1.4 fake");
        let settings = test_settings(&base_url);
        let client = reqwest::Client::new();
        let err = parse_document(&client, &settings, &test_input(&file_path, None)).await.unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("文件格式不支持"), "unexpected error: {message}");
    }

    #[tokio::test]
    async fn done_without_zip_url_is_reported() {
        let (base_url, state, _server) = spawn_mock(upload_router_pending_routes()).await;
        state.poll_script.lock().unwrap().push_back(json!({
            "batch_id": "batch-1",
            "extract_result": [{ "file_name": "demo.pdf", "state": "done", "err_msg": "" }],
        }));
        let file_path = write_temp_file("nozip.pdf", b"%PDF-1.4 fake");
        let settings = test_settings(&base_url);
        let client = reqwest::Client::new();
        let err = parse_document(&client, &settings, &test_input(&file_path, None)).await.unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("full_zip_url is missing"));
    }

    #[tokio::test]
    async fn poll_timeout_returns_readable_error() {
        let (base_url, state, _server) = spawn_mock(upload_router_pending_routes()).await;
        for _ in 0..50 {
            state.poll_script.lock().unwrap().push_back(json!({
                "batch_id": "batch-1",
                "extract_result": [{ "file_name": "demo.pdf", "state": "running", "err_msg": "" }],
            }));
        }
        let file_path = write_temp_file("timeout.pdf", b"%PDF-1.4 fake");
        let mut settings = test_settings(&base_url);
        settings.poll_interval = Duration::from_millis(10);
        settings.poll_timeout = Duration::from_millis(80);
        let client = reqwest::Client::new();
        let started = std::time::Instant::now();
        let err = parse_document(&client, &settings, &test_input(&file_path, None)).await.unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("timed out"), "unexpected error: {message}");
        assert!(started.elapsed() < Duration::from_secs(3), "poll loop must honor the deadline");
    }

    #[tokio::test]
    async fn poll_transport_errors_give_up_after_bounded_retries() {
        // 提交成功后关闭服务，让轮询连接失败，验证重试有界
        let state = Arc::new(MockState::default());
        let router = upload_router(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{addr}");
        *state.base_url.lock().unwrap() = base_url.clone();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        let file_path = write_temp_file("down.pdf", b"%PDF-1.4 fake");
        let mut settings = test_settings(&base_url);
        settings.poll_interval = Duration::from_millis(5);
        let client = reqwest::Client::new();
        let input = test_input(&file_path, None);
        let handle = submit_task(&client, &settings, &input).await.expect("submit failed");
        server.abort();
        tokio::time::sleep(Duration::from_millis(20)).await;
        let err = poll_and_download(&client, &settings, &handle).await.unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("polling failed after 3 attempts"), "unexpected error: {message}");
    }

    #[tokio::test]
    async fn zip_download_non_2xx_is_reported() {
        let (base_url, state, _server) = spawn_mock(upload_router_pending_routes()).await;
        *state.zip_override.lock().unwrap() = Some((StatusCode::FORBIDDEN, b"denied".to_vec()));
        push_done_with_zip(&state, &base_url);
        let file_path = write_temp_file("zip403.pdf", b"%PDF-1.4 fake");
        let settings = test_settings(&base_url);
        let client = reqwest::Client::new();
        let err = parse_document(&client, &settings, &test_input(&file_path, None)).await.unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("HTTP 403"), "unexpected error: {message}");
    }

    #[test]
    fn zip_missing_content_list_is_error() {
        let zip = build_zip(&[("full.md", b"# demo"), ("images/abc.png", PNG_1X1)]);
        let err = parse_result_zip(&zip).unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("missing the *_content_list.json"), "unexpected: {message}");
    }

    #[test]
    fn zip_rejects_path_traversal_entries() {
        let zip = build_zip(&[("../evil_content_list.json", &sample_content_list())]);
        let err = parse_result_zip(&zip).unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("unsafe entry path"), "unexpected: {message}");
    }

    #[test]
    fn zip_rejects_oversized_entry_metadata() {
        // 中央目录声明 256MB、实际数据数字节：体积校验必须依据元数据拦截，而不是读到内存才发现
        let zip = fabricate_zip_with_lying_size("demo_content_list.json", 256 * 1024 * 1024, b"{}");
        let err = parse_result_zip(&zip).unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("exceeding the single entry limit"), "unexpected: {message}");
    }

    #[test]
    fn zip_rejects_malformed_content_list_json() {
        let zip = build_zip(&[("demo_content_list.json", b"{not json")]);
        let err = parse_result_zip(&zip).unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("malformed"), "unexpected: {message}");
    }

    #[test]
    fn zip_drops_reference_to_missing_image_but_keeps_text() {
        let content_list = json!([
            {"type": "text", "text": "still here", "page_idx": 0},
            {"type": "image", "img_path": "images/gone.png", "page_idx": 0},
        ])
        .to_string();
        let zip = build_zip(&[("demo_content_list.json", content_list.as_bytes())]);
        let (items, images) = parse_result_zip(&zip).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].text.as_deref(), Some("still here"));
        assert_eq!(items[1].img_path, None, "missing image reference must be dropped");
        assert!(images.is_empty());
    }

    #[test]
    fn settings_require_token_in_official_mode() {
        let mut services = crate::config::ServicesConfig::from_env();
        services.mineru_token = None;
        let err = OfficialSettings::from_services(&services).unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("HTKNOW_MINERU_TOKEN"), "unexpected: {message}");
    }

    #[test]
    fn settings_validate_model_and_url_template() {
        let mut services = crate::config::ServicesConfig::from_env();
        services.mineru_token = Some("t".to_string());
        services.mineru_official_model = "agent".to_string();
        assert!(OfficialSettings::from_services(&services).is_err());

        services.mineru_official_model = "vlm".to_string();
        services.mineru_official_submit = "url".to_string();
        services.mineru_official_url_template = None;
        let err = OfficialSettings::from_services(&services).unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("URL_TEMPLATE"));

        services.mineru_official_url_template = Some("https://x/{unknown}".to_string());
        let err = OfficialSettings::from_services(&services).unwrap_err();
        assert!(format!("{err:#}").contains("unknown placeholder"));

        services.mineru_official_url_template = Some("https://x/{file_id}".to_string());
        assert!(OfficialSettings::from_services(&services).is_ok());
    }

    #[test]
    fn precheck_rejects_oversized_file_and_bad_ranges() {
        let path = std::env::temp_dir().join(format!("mineru-official-test-{}-sparse.pdf", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(OFFICIAL_MAX_FILE_BYTES + 1).unwrap();
        drop(file);
        let path_string = path.to_string_lossy().to_string();
        let input = OfficialParseInput { file_path: &path_string, file_id: 1, filename: "big.pdf", page_range: None };
        let err = precheck_input(&input).unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("200MB"), "unexpected: {message}");
        std::fs::remove_file(&path).ok();

        let small = write_temp_file("small.pdf", b"x");
        let input = test_input(&small, Some((0, OFFICIAL_MAX_PAGES)));
        let err = precheck_input(&input).unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("exceeds the MinerU official API limit of 200 pages"), "unexpected: {message}");
        let input = test_input(&small, Some((9, 4)));
        assert!(precheck_input(&input).is_err());
    }

    #[test]
    fn entry_name_validation_blocks_traversal_and_absolute() {
        assert!(is_safe_entry_name("images/abc.png"));
        assert!(is_safe_entry_name("demo_content_list.json"));
        assert!(!is_safe_entry_name("../evil.png"));
        assert!(!is_safe_entry_name("a/../../evil.png"));
        assert!(!is_safe_entry_name("/abs/evil.png"));
        assert!(!is_safe_entry_name("a\\..\\evil.png"));
        assert!(!is_safe_entry_name("C:/evil.png"));
        assert!(!is_safe_entry_name(""));
        assert!(!is_safe_entry_name("bad\0name.png"));
    }

    #[test]
    fn percent_encode_keeps_url_unreserved() {
        assert_eq!(percent_encode("a b/中.png"), "a%20b%2F%E4%B8%AD.png");
        assert_eq!(percent_encode("plain-_.~"), "plain-_.~");
    }
}
