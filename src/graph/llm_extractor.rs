use std::time::Duration;

use anyhow::{Result, anyhow};
use once_cell::sync::Lazy;
use reqwest::Client;
use serde::{Deserialize, Serialize};

use super::{Entity, EntityType, Relation, RelationType};
use crate::config;

/// 复用的 LLM HTTP client（连接池）。
static LLM_HTTP_CLIENT: Lazy<Client> = Lazy::new(|| {
    #[cfg(test)]
    let builder = Client::builder().timeout(Duration::from_secs(120)).no_proxy();
    #[cfg(not(test))]
    let builder = Client::builder().timeout(Duration::from_secs(120));
    builder.build().expect("build llm extractor http client")
});

/// LLM API响应格式（OpenAI 兼容格式）
#[derive(Debug, Deserialize)]
struct LLMApiResponse {
    choices: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    #[serde(default)]
    finish_reason: Option<String>,
    message: ResponseMessage,
}

#[derive(Debug, Deserialize)]
struct ResponseMessage {
    content: String,
}

/// 知识图谱提取结果（完全由LLM定义）
#[derive(Debug, Deserialize)]
struct KnowledgeGraphResponse {
    entities: Vec<LLMEntity>,
    relations: Vec<LLMRelation>,
}

#[derive(Debug, Deserialize)]
struct LLMEntity {
    name: String,
    #[serde(rename = "type")]
    entity_type: String,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LLMRelation {
    #[serde(default)]
    source_type: Option<String>,
    #[serde(default)]
    target_type: Option<String>,
    #[serde(default)]
    evidence: Option<String>,
    source: String,
    target: String,
    #[serde(rename = "type")]
    relation_type: String,
    #[serde(default)]
    description: Option<String>,
}

/// LLM请求格式（OpenAI 兼容格式）
#[derive(Debug, Serialize)]
struct LLMRequest {
    model: String,
    messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
}

#[derive(Debug, Serialize)]
struct Message {
    role: String,
    content: String,
}

/// 错误信息中保留的模型输出前缀长度，避免把完整响应写入日志与数据库。
const MAX_ERROR_CONTENT_CHARS: usize = 500;

/// LLM 抽取的单次切片最大调用次数（含首次，即有界重试上限）。
const MAX_LLM_ATTEMPTS: usize = 3;

/// 截取模型输出的前缀用于错误诊断，不保留完整响应。
fn content_excerpt(content: &str) -> String {
    let mut excerpt: String = content.chars().take(MAX_ERROR_CONTENT_CHARS).collect();
    if content.chars().count() > MAX_ERROR_CONTENT_CHARS {
        excerpt.push_str("...");
    }
    excerpt
}

/// 修复 LLM 输出 JSON 中常见的字符串瑕疵（不改变整体结构）：
/// - 字符串值内未转义的控制字符（换行、制表符等）转为转义形式
/// - 字符串值内未转义的内部双引号，依据其后字符判断是字符串结束符还是内容并相应转义
///
/// 修复结果仍需通过严格结构校验；无法修复的输入保持原样，由调用方报错。
fn repair_json_content(content: &str) -> String {
    let bytes = content.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len() + 16);
    let mut in_string = false;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if escaped {
                out.push(b);
                escaped = false;
            } else {
                match b {
                    b'\\' => {
                        out.push(b);
                        escaped = true;
                    }
                    b'"' => {
                        // 下一个非空白字符是 JSON 结构符时视为字符串结束符，否则视为内容并转义
                        let next = bytes[i + 1..].iter().copied().find(|c| !c.is_ascii_whitespace());
                        if matches!(next, Some(b',' | b'}' | b']' | b':')) {
                            in_string = false;
                            out.push(b);
                        } else {
                            out.extend_from_slice(b"\\\"");
                        }
                    }
                    0x00..=0x1F => match b {
                        b'\n' => out.extend_from_slice(b"\\n"),
                        b'\r' => out.extend_from_slice(b"\\r"),
                        b'\t' => out.extend_from_slice(b"\\t"),
                        _ => out.extend_from_slice(format!("\\u{:04x}", b).as_bytes()),
                    },
                    _ => out.push(b),
                }
            }
        } else {
            out.push(b);
            if b == b'"' {
                in_string = true;
            }
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 从内容中提取第一个完整的顶层 JSON 对象（平衡花括号，尊重字符串与转义序列）。
fn extract_first_json_object(content: &str) -> Option<&str> {
    let start = content.find('{')?;
    let bytes = content.as_bytes();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate().skip(start) {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
        } else {
            match b {
                b'"' => in_string = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(&content[start..=i]);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// 解析 LLM 输出的知识图谱 JSON：先严格解析；失败后对常见字符串瑕疵做有限修复，再按同一结构严格校验；
/// 仍失败时截取第一个完整顶层对象做最后一次严格校验（覆盖 JSON 后附加说明文字的输出）。
fn parse_graph_response(content: &str) -> Result<KnowledgeGraphResponse> {
    let strict_error = match serde_json::from_str::<KnowledgeGraphResponse>(content) {
        Ok(parsed) => return Ok(parsed),
        Err(e) => e,
    };
    let repaired = repair_json_content(content);
    let repair_error = if repaired != content {
        match serde_json::from_str::<KnowledgeGraphResponse>(&repaired) {
            Ok(parsed) => return Ok(parsed),
            Err(e) => Some(e),
        }
    } else {
        None
    };
    if let Some(object) = extract_first_json_object(&repaired)
        && let Ok(parsed) = serde_json::from_str::<KnowledgeGraphResponse>(object)
    {
        return Ok(parsed);
    }
    let detail = match repair_error {
        Some(e) => format!("{}; 自动修复后仍失败: {}", strict_error, e),
        None => strict_error.to_string(),
    };
    Err(anyhow!("解析知识图谱JSON失败: {}. 内容: {}", detail, content_excerpt(content)))
}

/// LLM知识图谱提取器（完全由LLM生成实体和关系）
pub struct LLMGraphExtractor {
    client: Client,
    api_url: String,
    api_key: Option<String>,
    model: String,
    enabled: bool,
}

impl LLMGraphExtractor {
    /// 从配置创建
    pub fn from_env() -> Self {
        let cfg = config::get();
        let llm_config = &cfg.llm;

        let enabled = llm_config.is_enabled();
        // 直接 POST，因此需要完整端点；`LLM_API_URL` 填 base 时由配置层补全。
        let api_url = llm_config.completions_url().unwrap_or_default();
        let api_key = llm_config.api_key.clone();
        let model = llm_config.model.clone();

        // 复用全局 client，避免每次构造都新建连接池
        let client = LLM_HTTP_CLIENT.clone();

        Self { client, api_url, api_key, model, enabled }
    }

    /// 检查是否已启用
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// 提取知识图谱（实体和关系一次性提取，类型完全由LLM定义）
    pub async fn extract_knowledge_graph(&self, text: &str, context: &str) -> Result<(Vec<Entity>, Vec<Relation>)> {
        if !self.enabled {
            return Err(anyhow!("LLM未启用"));
        }

        if text.trim().is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }

        let prompt = self.build_extraction_prompt(text, context);
        let response = self.call_llm(&prompt).await?;

        // 转换实体
        let entities: Vec<Entity> = response
            .entities
            .into_iter()
            .map(|e| {
                // 实体类型完全由LLM定义，直接使用Custom类型
                let entity_type = EntityType::Custom(e.entity_type);
                let mut entity = Entity::new(e.name, entity_type);
                if let Some(desc) = e.description {
                    entity = entity.with_property("description".to_string(), desc);
                }
                entity
            })
            .collect();

        // 转换关系
        let relations: Vec<Relation> = response
            .relations
            .into_iter()
            .map(|r| {
                // 关系类型完全由LLM定义，直接使用Custom类型
                let relation_type = RelationType::Custom(r.relation_type);
                let mut relation = Relation::new(r.source, r.target, relation_type);
                relation.source_type = r.source_type;
                relation.target_type = r.target_type;
                relation.evidence = r.evidence;
                if let Some(desc) = r.description {
                    relation = relation.with_property("description".to_string(), desc);
                }
                relation
            })
            .collect();

        Ok((entities, relations))
    }

    /// 构建知识图谱提取提示词
    fn build_extraction_prompt(&self, text: &str, context: &str) -> String {
        format!(
            r#"你是一个专业的知识图谱构建专家。请仔细阅读以下文本，从中提取实体和实体之间的关系，构建知识图谱。

文档信息: {}

文本内容:
{}

## 任务要求

### 1. 实体提取
请识别文本中的所有重要实体，包括但不限于：
- 人名、组织名、公司名
- 技术名词、编程语言、框架、工具
- 项目名称、产品名称
- 地点、时间
- 专业术语、概念
- 其他你认为重要的实体

对于每个实体，请自定义一个最合适的类型名称（用中文），如：
- 人物、公司、技术、框架、编程语言、数据库、工具、项目、地点、时间段、概念、技能、职位 等

### 2. 关系提取
请识别实体之间的所有有意义的关系。关系类型请自定义（用中文），可以包括但不限于：
- 任职于、工作于、属于
- 使用、掌握、熟悉、精通
- 负责、开发、设计、实现
- 包含、组成、依赖
- 位于、发生于
- 关联、相关
- 其他你认为合适的关系类型

### 3. 输出要求

请严格按照以下JSON格式输出，不要输出任何其他内容：

```json
{{
  "entities": [
    {{
      "name": "实体名称",
      "type": "实体类型（自定义中文类型）",
      "description": "简短描述（可选）"
    }}
  ],
  "relations": [
    {{
      "source": "源实体名称",
      "source_type": "源实体类型，与entities一致",
      "target_type": "目标实体类型，与entities一致",
      "evidence": "支持该关系的连续原文引用，必须逐字来自文本",
      "target": "目标实体名称",
      "type": "关系类型（自定义中文类型）",
      "description": "关系描述（可选）"
    }}
  ]
}}
```

### 4. 注意事项
- 实体名称要准确，与文本中的表述一致
- 关系的source和target必须是entities中存在的实体名称
- 尽量提取所有有意义的实体和关系，不要遗漏
- 避免提取过于笼统或无意义的实体（如"系统"、"项目"等太泛化的词）
- 关系要基于文本内容，不要臆测
- 只输出JSON，不要有任何其他文字

请开始提取："#,
            context, text
        )
    }

    /// 调用LLM API（含解析在内的单次尝试失败后有界重试，避免偶发的截断/脏输出导致整份切片失败）
    async fn call_llm(&self, prompt: &str) -> Result<KnowledgeGraphResponse> {
        let request = LLMRequest {
            model: self.model.clone(),
            messages: vec![Message { role: "user".to_string(), content: prompt.to_string() }],
            max_tokens: Some(4000),
            temperature: Some(0.1), // 低温度，更确定性的输出
        };

        let mut last_error = None;
        for attempt in 1..=MAX_LLM_ATTEMPTS {
            match self.call_llm_once(&request).await {
                Ok(parsed) => return Ok(parsed),
                Err(e) => {
                    log::warn!("LLM知识图谱抽取第{}/{}次尝试失败: {}", attempt, MAX_LLM_ATTEMPTS, e);
                    last_error = Some(e);
                }
            }
        }
        Err(last_error.unwrap_or_else(|| anyhow!("LLM抽取失败")))
    }

    /// 单次调用LLM API并解析结果
    async fn call_llm_once(&self, request: &LLMRequest) -> Result<KnowledgeGraphResponse> {
        let mut req_builder = self.client.post(&self.api_url).json(request);

        if let Some(ref key) = self.api_key {
            req_builder = req_builder.header("Authorization", format!("Bearer {}", key));
        }

        let response = req_builder.send().await.map_err(|e| anyhow!("LLM API请求失败: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow!("LLM API返回错误 {}: {}", status, content_excerpt(&body)));
        }

        let body = response.text().await.map_err(|e| anyhow!("读取响应失败: {}", e))?;

        // 解析 OpenAI 格式的响应
        let api_response: LLMApiResponse = serde_json::from_str(&body)
            .map_err(|e| anyhow!("解析LLM API响应失败: {}. 响应内容: {}", e, content_excerpt(&body)))?;

        // 从第一个 choice 的 message 中提取内容
        let choice = api_response.choices.first().ok_or_else(|| anyhow!("LLM响应中没有choices"))?;
        if choice.finish_reason.as_deref().is_some_and(|reason| reason != "stop") {
            return Err(anyhow!("LLM extraction did not finish normally: {:?}", choice.finish_reason));
        }
        let content = &choice.message.content;

        // 清理可能的markdown代码块标记
        let clean_content = self.clean_json_response(content);

        // 解析 JSON 内容（严格解析，失败时对常见字符串瑕疵做有限修复后再严格校验）
        parse_graph_response(&clean_content)
    }

    /// 清理LLM响应中可能的markdown代码块标记
    fn clean_json_response(&self, content: &str) -> String {
        let content = content.trim();

        // 移除可能的 ```json 和 ``` 标记
        let content = if content.starts_with("```json") {
            content.strip_prefix("```json").unwrap_or(content)
        } else if content.starts_with("```") {
            content.strip_prefix("```").unwrap_or(content)
        } else {
            content
        };

        let content = if content.ends_with("```") { content.strip_suffix("```").unwrap_or(content) } else { content };

        content.trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_llm_graph_extractor_creation() {
        let extractor = LLMGraphExtractor::from_env();
        // 如果没有设置环境变量，应该是禁用状态
        // assert!(!extractor.is_enabled());
        println!("LLM enabled: {}", extractor.is_enabled());
    }

    #[test]
    fn missing_graph_fields_are_not_a_successful_empty_extraction() {
        assert!(serde_json::from_str::<KnowledgeGraphResponse>("{}").is_err());
        assert!(serde_json::from_str::<KnowledgeGraphResponse>(r#"{"entities":[],"relations":[]}"#).is_ok());
    }

    #[test]
    fn test_clean_json_response() {
        let extractor = LLMGraphExtractor::from_env();

        let input = r#"```json
{"entities": [], "relations": []}
```"#;
        let cleaned = extractor.clean_json_response(input);
        assert_eq!(cleaned, r#"{"entities": [], "relations": []}"#);

        let input2 = r#"{"entities": [], "relations": []}"#;
        let cleaned2 = extractor.clean_json_response(input2);
        assert_eq!(cleaned2, r#"{"entities": [], "relations": []}"#);
    }

    #[test]
    fn valid_graph_json_parses_strictly() {
        let content = r#"{"entities":[{"name":"张三","type":"人物"}],"relations":[]}"#;
        let parsed = parse_graph_response(content).unwrap();
        assert_eq!(parsed.entities.len(), 1);
        assert_eq!(parsed.entities[0].name, "张三");
        assert_eq!(parsed.entities[0].entity_type, "人物");
    }

    #[test]
    fn graph_json_wrapped_in_code_block_parses() {
        let extractor = LLMGraphExtractor::from_env();
        let fenced = r#"```json
{"entities":[{"name":"张三","type":"人物"}],"relations":[]}
```"#;
        let cleaned = extractor.clean_json_response(fenced);
        let parsed = parse_graph_response(&cleaned).unwrap();
        assert_eq!(parsed.entities.len(), 1);
    }

    #[test]
    fn unescaped_control_characters_inside_strings_are_repaired() {
        // 模型逐字引用原文时可能输出字符串内未转义的换行/制表符
        let raw = "{\"entities\":[{\"name\":\"多Agent\u{000A}协作\u{0009}框架\",\"type\":\"概念\"}],\"relations\":[]}";
        assert!(serde_json::from_str::<KnowledgeGraphResponse>(raw).is_err());
        let parsed = parse_graph_response(raw).unwrap();
        assert_eq!(parsed.entities[0].name, "多Agent\n协作\t框架");
    }

    #[test]
    fn unescaped_inner_quotes_inside_strings_are_repaired() {
        // evidence 逐字引用原文时可能内嵌未转义引号（两次真实失败的根因）
        let raw = r#"{"entities":[{"name":"甲","type":"人物"},{"name":"乙","type":"人物"}],"relations":[{"source":"甲","source_type":"人物","target":"乙","target_type":"人物","evidence":"甲说"你好"后离开","type":"关联"}]}"#;
        assert!(serde_json::from_str::<KnowledgeGraphResponse>(raw).is_err());
        let parsed = parse_graph_response(raw).unwrap();
        assert_eq!(parsed.relations.len(), 1);
        assert_eq!(parsed.relations[0].evidence.as_deref(), Some("甲说\"你好\"后离开"));
        assert_eq!(parsed.relations[0].relation_type, "关联");
    }

    #[test]
    fn schema_validation_failures_are_not_silently_accepted() {
        // 缺失 relations 字段：不能静默当作空图
        let err = parse_graph_response(r#"{"entities":[]}"#).unwrap_err();
        assert!(err.to_string().contains("解析知识图谱JSON失败"));
        // 实体字段类型错误同样报错
        assert!(
            serde_json::from_str::<KnowledgeGraphResponse>(r#"{"entities":[{"name":1,"type":"人物"}],"relations":[]}"#)
                .is_err()
        );
        // 结构损坏（多余逗号、键缺失）不是字符串瑕疵，修复不改变结构，仍须报错
        let err = parse_graph_response(r#"{"entities":[{"name":"甲","type":"人物"},],"relations":[]}"#).unwrap_err();
        assert!(err.to_string().contains("解析知识图谱JSON失败"));
    }

    #[test]
    fn relations_missing_optional_provenance_are_accepted() {
        // 模型偶尔会省略来源元数据；这些是关系的溯源信息，缺失时保留关系本身
        let content = r#"{"entities":[{"name":"甲","type":"人物"},{"name":"乙","type":"人物"}],"relations":[{"source":"甲","target":"乙","type":"关联"}]}"#;
        let parsed = parse_graph_response(content).unwrap();
        assert_eq!(parsed.relations.len(), 1);
        assert_eq!(parsed.relations[0].evidence, None);
        assert_eq!(parsed.relations[0].source_type, None);
        assert_eq!(parsed.relations[0].target_type, None);
    }

    #[test]
    fn relations_missing_identifying_fields_still_error() {
        // 标识字段（source/target/type）缺失不是可容忍的元数据缺失
        assert!(parse_graph_response(r#"{"entities":[],"relations":[{"target":"乙","type":"关联"}]}"#).is_err());
        assert!(parse_graph_response(r#"{"entities":[],"relations":[{"source":"甲","type":"关联"}]}"#).is_err());
        assert!(parse_graph_response(r#"{"entities":[],"relations":[{"source":"甲","target":"乙"}]}"#).is_err());
    }

    #[test]
    fn json_with_trailing_prose_parses_first_object() {
        // 模型在合法 JSON 后附加说明文字：截取第一个完整顶层对象，仍需通过严格结构校验
        let content =
            "{\"entities\":[{\"name\":\"甲\",\"type\":\"人物\"}],\"relations\":[]}\n以上是基于文本提取的知识图谱。";
        assert!(serde_json::from_str::<KnowledgeGraphResponse>(content).is_err());
        let parsed = parse_graph_response(content).unwrap();
        assert_eq!(parsed.entities.len(), 1);
        // 拼接的第二个对象不能冒充完整答案：第一个对象缺 relations 时必须报错
        let split = "{\"entities\":[]}\n{\"relations\":[]}";
        assert!(parse_graph_response(split).is_err());
    }

    #[test]
    fn unrecoverable_truncation_still_errors() {
        let truncated = r#"{"entities":[{"name":"甲","type":"人物"}],"relations":[{"source":"甲""#;
        let err = parse_graph_response(truncated).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("解析知识图谱JSON失败"));
        assert!(msg.contains("自动修复后仍失败"));
    }

    #[test]
    fn parse_error_excerpt_is_bounded() {
        let long_text = "长文".repeat(2000);
        let content = format!("{{\"entities\":[{{\"name\":\"{}\",\"type\":123}}],\"relations\":[]}}", long_text);
        let err = parse_graph_response(&content).unwrap_err();
        let msg = err.to_string();
        assert!(msg.chars().count() < 1000);
        assert!(!msg.contains(&long_text));
    }
}
