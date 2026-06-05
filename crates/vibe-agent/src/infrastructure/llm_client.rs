use anyhow::Result;
use futures_util::StreamExt;
use std::time::Duration;
use tokio::sync::mpsc;
use tracing::{info, warn};
use vibe_protocol::domain::{Message, ToolDef};

#[derive(Debug)]
#[allow(dead_code)]
pub enum SSEEvent {
    TextDelta(String),
    ReasoningDelta(String),
    ToolCallStart { id: String, name: String },
    ToolCallDelta { id: String, args_chunk: String },
    ToolCallEnd { id: String, name: String, args: String },
    Done,
}

pub struct LLMClient {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
    model: String,
}

impl LLMClient {
    pub fn new(base_url: String, api_key: String, model: String) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(180))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client,
            base_url,
            api_key,
            model,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn api_key(&self) -> &str {
        &self.api_key
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub async fn stream_chat(
        &self,
        messages: &[Message],
        tools: &[ToolDef],
        event_tx: mpsc::Sender<SSEEvent>,
    ) -> Result<()> {
        let body = serde_json::json!({
            "model": self.model,
            "messages": messages,
            "tools": tools,
            "stream": true,
        });

        let url = format!("{}/chat/completions", self.base_url);
        info!(
            model = %self.model,
            url = %url,
            msg_count = messages.len(),
            tool_count = tools.len(),
            api_key_len = self.api_key.len(),
            "[trace] LLM stream request started"
        );

        if self.api_key.trim().is_empty() {
            anyhow::bail!("LLM API key is empty");
        }

        let resp = match tokio::time::timeout(
            Duration::from_secs(60),
            self.client
                .post(&url)
                .header("Authorization", format!("Bearer {}", self.api_key))
                .header("Content-Type", "application/json")
                .json(&body)
                .send(),
        )
        .await
        {
            Ok(r) => r?,
            Err(_) => anyhow::bail!("LLM HTTP request timed out after 60s (connect/send)"),
        };

        info!(status = %resp.status(), "[trace] LLM HTTP response received");

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!("LLM API error {}: {}", status, body);
        }

        let mut stream = resp.bytes_stream();
        let mut buffer = String::new();
        let mut tool_calls: Vec<PartialToolCall> = Vec::new();

        while let Some(chunk) = stream.next().await {
            let bytes = chunk?;
            buffer.push_str(&String::from_utf8_lossy(&bytes));

            while let Some(line_end) = buffer.find('\n') {
                let line = buffer[..line_end].trim_end().to_string();
                buffer = buffer[line_end + 1..].to_string();

                if !line.starts_with("data: ") {
                    continue;
                }
                let data = &line[6..];
                if data == "[DONE]" {
                    // Flush any pending tool calls
                    for tc in tool_calls.drain(..) {
                        let _ = event_tx
                            .send(SSEEvent::ToolCallEnd {
                                id: tc.id,
                                name: tc.name,
                                args: tc.args,
                            })
                            .await;
                    }
                    let _ = event_tx.send(SSEEvent::Done).await;
                    return Ok(());
                }

                let parsed: serde_json::Value = match serde_json::from_str(data) {
                    Ok(v) => v,
                    Err(e) => {
                        warn!("Failed to parse SSE data: {}", e);
                        continue;
                    }
                };

                self.process_chunk(&parsed, &mut tool_calls, &event_tx)
                    .await;
            }
        }

        Ok(())
    }

    async fn process_chunk(
        &self,
        chunk: &serde_json::Value,
        tool_calls: &mut Vec<PartialToolCall>,
        tx: &mpsc::Sender<SSEEvent>,
    ) {
        let delta = &chunk["choices"][0]["delta"];

        // Reasoning / thinking tokens (DeepSeek, some GLM/Mimo variants, etc.)
        if let Some(reasoning) = extract_reasoning_delta(delta) {
            let _ = tx.send(SSEEvent::ReasoningDelta(reasoning)).await;
        }

        // Text content
        if let Some(content) = delta["content"].as_str() {
            if !content.is_empty() {
                let _ = tx.send(SSEEvent::TextDelta(content.to_string())).await;
            }
        }

        // Tool calls
        if let Some(tcs) = delta["tool_calls"].as_array() {
            for tc in tcs {
                let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                while tool_calls.len() <= idx {
                    tool_calls.push(PartialToolCall::default());
                }

                if let Some(func) = tc["function"].as_object() {
                    if let Some(name) = func.get("name").and_then(|n| n.as_str()) {
                        tool_calls[idx].id =
                            tc["id"].as_str().unwrap_or("").to_string();
                        tool_calls[idx].name = name.to_string();
                        let _ = tx
                            .send(SSEEvent::ToolCallStart {
                                id: tool_calls[idx].id.clone(),
                                name: name.to_string(),
                            })
                            .await;
                    }
                    if let Some(args) = func.get("arguments").and_then(|a| a.as_str()) {
                        tool_calls[idx].args.push_str(args);
                        let _ = tx
                            .send(SSEEvent::ToolCallDelta {
                                id: tool_calls[idx].id.clone(),
                                args_chunk: args.to_string(),
                            })
                            .await;
                    }
                }
            }
        }

        // Finish reason = tool_calls means all tool calls are complete
        if chunk["choices"][0]["finish_reason"].as_str() == Some("tool_calls") {
            for tc in tool_calls.drain(..) {
                let _ = tx
                    .send(SSEEvent::ToolCallEnd {
                        id: tc.id,
                        name: tc.name,
                        args: tc.args,
                    })
                    .await;
            }
        }
    }
}

/// Extract reasoning/thinking text from an OpenAI-compatible streaming delta.
fn extract_reasoning_delta(delta: &serde_json::Value) -> Option<String> {
    for key in ["reasoning_content", "reasoning", "thinking"] {
        if let Some(text) = delta.get(key).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }
    None
}

#[derive(Default, Debug)]
struct PartialToolCall {
    id: String,
    name: String,
    args: String,
}
