use std::env;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

const GEMINI_ENDPOINT: &str =
    "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions";
const DEFAULT_MODEL: &str = "gemini-3.5-flash-lite";
const DEFAULT_REASONING_EFFORT: &str = "minimal";
const DEFAULT_TIMEOUT_SECS: u64 = 15;
const MAX_CONCURRENCY: usize = 4;
const MAX_INPUT_CHARS: usize = 100;
const RETRY_DELAYS_MS: &[u64] = &[1000, 2000];

const SYSTEM_PROMPT: &str = include_str!("../../assets/quiz_system_prompt.txt");

#[derive(Debug, Clone)]
pub struct LlmJudge {
    client: reqwest::Client,
    endpoint: String,
    model: String,
    fallback_model: Option<String>,
    api_key: String,
    reasoning_effort: Option<String>,
    semaphore: Arc<Semaphore>,
}

impl LlmJudge {
    pub fn from_env() -> anyhow::Result<Option<Self>> {
        let api_key = match env::var("GEMINI_API_KEY") {
            Ok(v) if !v.trim().is_empty() => v.trim().to_owned(),
            _ => return Ok(None),
        };

        let model = env::var("GEMINI_MODEL")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| DEFAULT_MODEL.to_owned());

        let fallback_model = env::var("GEMINI_FALLBACK_MODEL")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty() && v != &model);

        let reasoning_effort = match env::var("GEMINI_REASONING_EFFORT") {
            Ok(v) => {
                let trimmed = v.trim();
                if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("default") {
                    None
                } else {
                    Some(trimmed.to_owned())
                }
            }
            Err(_) => Some(DEFAULT_REASONING_EFFORT.to_owned()),
        };

        let timeout_secs = match env::var("GEMINI_TIMEOUT_SECS") {
            Ok(v) if !v.trim().is_empty() => v.trim().parse::<u64>()?,
            _ => DEFAULT_TIMEOUT_SECS,
        };

        if timeout_secs < 1 {
            bail!("Required GEMINI_TIMEOUT_SECS > 1");
        }

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(timeout_secs))
            .build()?;

        Ok(Some(Self {
            client,
            endpoint: GEMINI_ENDPOINT.to_owned(),
            model,
            fallback_model,
            api_key,
            reasoning_effort,
            semaphore: Arc::new(Semaphore::new(MAX_CONCURRENCY)),
        }))
    }

    pub fn should_evaluate(&self, user_answer: &str) -> bool {
        let trimmed = user_answer.trim();
        !trimmed.is_empty() && trimmed.chars().count() <= MAX_INPUT_CHARS
    }

    pub async fn judge(
        &self,
        question: &str,
        expected: &str,
        user_answer: &str,
    ) -> anyhow::Result<bool> {
        let _ = self.semaphore.acquire().await?;

        let user_prompt = build_user_prompt(question, expected, user_answer);

        match self.request_with_retry(&self.model, &user_prompt).await {
            Ok(result) => Ok(result),
            Err(primary_err) => {
                if let Some(fallback) = &self.fallback_model {
                    self.request_with_retry(fallback, &user_prompt).await
                } else {
                    Err(primary_err)
                }
            }
        }
    }

    async fn request_with_retry(&self, model: &str, user_prompt: &str) -> anyhow::Result<bool> {
        let mut attempt = 0;
        loop {
            match self.request_once(model, user_prompt).await {
                Ok(result) => return Ok(result),
                Err(RequestError::Retryable(_)) if attempt < RETRY_DELAYS_MS.len() => {
                    let delay = Duration::from_millis(RETRY_DELAYS_MS[attempt]);
                    attempt += 1;
                    tokio::time::sleep(delay).await;
                }
                Err(RequestError::Retryable(err) | RequestError::Fatal(err)) => return Err(err),
            }
        }
    }

    async fn request_once(&self, model: &str, user_prompt: &str) -> Result<bool, RequestError> {
        let body = ChatCompletionRequest {
            model,
            messages: [
                ChatMessage {
                    role: "system",
                    content: SYSTEM_PROMPT.to_owned(),
                },
                ChatMessage {
                    role: "user",
                    content: user_prompt.to_owned(),
                },
            ],
            reasoning_effort: self.reasoning_effort.as_deref(),
            response_format: ResponseFormat {
                kind: "json_object",
            },
        };

        let payload = serde_json::to_vec(&body)
            .context("")
            .map_err(RequestError::Fatal)?;

        let resp = self
            .client
            .post(&self.endpoint)
            .bearer_auth(&self.api_key)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(payload)
            .send()
            .await
            .context("")
            .map_err(RequestError::Retryable)?;

        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            if status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
                return Err(RequestError::Retryable(anyhow::anyhow!(
                    "503 UNAVAILABLE: {text}"
                )));
            }
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                return Err(RequestError::Fatal(anyhow::anyhow!(
                    "429 Rate Limit: {text}"
                )));
            }
            return Err(RequestError::Fatal(anyhow::anyhow!(
                "API Error{status}: {text}"
            )));
        }

        let raw = resp
            .bytes()
            .await
            .map_err(|e| RequestError::Fatal(anyhow::anyhow!("{e:#}")))?;
        let parsed: ChatCompletionResponse = serde_json::from_slice(&raw)
            .map_err(|e| RequestError::Fatal(anyhow::anyhow!("{e:#}")))?;

        let content = parsed
            .choices
            .first()
            .and_then(|c| c.message.content.as_deref())
            .ok_or_else(|| RequestError::Fatal(anyhow::anyhow!("")))?;

        parse_judge_content(content).map_err(RequestError::Fatal)
    }
}

enum RequestError {
    Retryable(anyhow::Error),
    Fatal(anyhow::Error),
}

#[derive(Serialize)]
struct ChatCompletionRequest<'a> {
    model: &'a str,
    messages: [ChatMessage; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'a str>,
    response_format: ResponseFormat<'a>,
}

#[derive(Serialize)]
struct ChatMessage {
    role: &'static str,
    content: String,
}

#[derive(Serialize)]
struct ResponseFormat<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
}

#[derive(Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: ResponseMessage,
}

#[derive(Deserialize)]
struct ResponseMessage {
    content: Option<String>,
}

#[derive(Deserialize)]
struct JudgeOutput {
    correct: bool,
}

pub(super) fn build_user_prompt(question: &str, expected: &str, user_answer: &str) -> String {
    format!(
        "<question>{}</question>\n<expected>{}</expected>\n<user_answer>{}</user_answer>",
        sanitize_tag_text(question),
        sanitize_tag_text(expected),
        sanitize_tag_text(user_answer),
    )
}

fn sanitize_tag_text(s: &str) -> String {
    s.trim()
        .chars()
        .map(|c| match c {
            '<' => '＜',
            '>' => '＞',
            '\r' | '\n' => ' ',
            _ => c,
        })
        .collect()
}

pub(super) fn parse_judge_content(content: &str) -> anyhow::Result<bool> {
    let stripped = strip_think_block(content).trim();
    if let Ok(output) = serde_json::from_str::<JudgeOutput>(stripped) {
        return Ok(output.correct);
    }

    let start = stripped.find('{').ok_or_else(|| anyhow::anyhow!(""))?;
    let end = stripped.rfind('}').ok_or_else(|| anyhow::anyhow!(""))?;
    if end < start {
        bail!("");
    }

    let output: JudgeOutput = serde_json::from_str(&stripped[start..=end]).context("")?;
    Ok(output.correct)
}

fn strip_think_block(s: &str) -> &str {
    if let Some((_, after)) = s.rsplit_once("</think>") {
        after
    } else {
        s
    }
}
