//! Karpathy-style Agent constraints.
//!
//! Enforces safety guardrails on the agent loop:
//! - Token budget per turn (cost awareness)
//! - Observation-before-action ordering
//! - Self-correction with backoff (no brute-force retries)
//! - Graceful stop conditions (know when to quit)
//! - Think-before-act for complex multi-step tasks

use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

/// Per-turn constraint state, tracked across tool rounds.
#[derive(Debug, Clone)]
pub struct TurnConstraints {
    pub config: ConstraintConfig,
    state: TurnState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConstraintConfig {
    /// Max estimated tokens per agent turn (input + output).
    /// Default 30_000 to stay within typical 32k context.
    pub max_tokens_per_turn: usize,
    /// Max consecutive errors on the same tool before giving up.
    pub max_consecutive_errors: usize,
    /// Whether to enforce "observe before mutate" ordering.
    pub require_observation_first: bool,
    /// Max total tool calls per turn (hard ceiling).
    pub max_tool_calls: usize,
    /// Cost per 1K tokens (for budget tracking), in cents.
    pub cost_per_1k_tokens: f64,
    /// Max cost per turn in cents. 0 = no limit.
    pub max_cost_cents: f64,
}

impl Default for ConstraintConfig {
    fn default() -> Self {
        Self {
            max_tokens_per_turn: 30_000,
            max_consecutive_errors: 3,
            require_observation_first: true,
            max_tool_calls: 20,
            cost_per_1k_tokens: 0.1,
            max_cost_cents: 0.0,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct TurnState {
    estimated_tokens: usize,
    tool_call_count: usize,
    has_observed: bool,
    consecutive_errors: Vec<(String, usize)>,
    stop_reason: Option<StopReason>,
}

#[derive(Debug, Clone, Serialize)]
pub enum StopReason {
    TokenBudgetExceeded,
    CostLimitReached,
    MaxToolCallsReached,
    ConsecutiveErrorLimit { tool: String, count: usize },
    #[allow(dead_code)]
    NaturalCompletion,
}

impl std::fmt::Display for StopReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StopReason::TokenBudgetExceeded => write!(f, "Token 预算已用尽"),
            StopReason::CostLimitReached => write!(f, "成本限制已达上限"),
            StopReason::MaxToolCallsReached => write!(f, "工具调用次数已达上限"),
            StopReason::ConsecutiveErrorLimit { tool, count } => {
                write!(f, "工具 {} 连续失败 {} 次", tool, count)
            }
            StopReason::NaturalCompletion => write!(f, "任务自然完成"),
        }
    }
}

/// Verdict from constraint checks — proceed, inject a think step, or stop.
#[derive(Debug)]
pub enum Verdict {
    /// OK to proceed normally.
    Proceed,
    /// Should inject a "think" step before continuing.
    ThinkFirst(String),
    /// Must stop the turn.
    Stop(StopReason),
}

impl TurnConstraints {
    pub fn new(config: ConstraintConfig) -> Self {
        Self {
            config,
            state: TurnState::default(),
        }
    }

    /// Call before each LLM round to check if we should proceed.
    pub fn pre_round_check(&self) -> Verdict {
        if let Some(reason) = &self.state.stop_reason {
            return Verdict::Stop(reason.clone());
        }

        if self.state.tool_call_count >= self.config.max_tool_calls {
            return Verdict::Stop(StopReason::MaxToolCallsReached);
        }

        if self.state.estimated_tokens >= self.config.max_tokens_per_turn {
            return Verdict::Stop(StopReason::TokenBudgetExceeded);
        }

        if self.config.max_cost_cents > 0.0 {
            let cost =
                (self.state.estimated_tokens as f64 / 1000.0) * self.config.cost_per_1k_tokens;
            if cost >= self.config.max_cost_cents {
                return Verdict::Stop(StopReason::CostLimitReached);
            }
        }

        Verdict::Proceed
    }

    /// Check if a tool call is allowed given current constraints.
    /// Returns Verdict::ThinkFirst if observation-first is violated.
    pub fn check_tool_call(&self, tool_name: &str) -> Verdict {
        if self.config.require_observation_first
            && !self.state.has_observed
            && is_mutating_tool(tool_name)
        {
            return Verdict::ThinkFirst(format!(
                "约束提醒：你还没有观察文档状态就要执行 {} 操作。\
                 建议先用 view/read/get 查看文档，确认当前状态后再修改。",
                tool_name
            ));
        }

        for (err_tool, count) in &self.state.consecutive_errors {
            if err_tool == tool_name && *count >= self.config.max_consecutive_errors {
                return Verdict::Stop(StopReason::ConsecutiveErrorLimit {
                    tool: tool_name.to_string(),
                    count: *count,
                });
            }
        }

        Verdict::Proceed
    }

    /// Record that a tool call was made.
    pub fn record_tool_call(&mut self, tool_name: &str, estimated_tokens: usize) {
        self.state.tool_call_count += 1;
        self.state.estimated_tokens += estimated_tokens;

        if is_observation_tool(tool_name) {
            self.state.has_observed = true;
        }

        debug!(
            tool = tool_name,
            calls = self.state.tool_call_count,
            tokens = self.state.estimated_tokens,
            "Constraint: tool call recorded"
        );
    }

    /// Record that a tool call succeeded (resets consecutive error count).
    pub fn record_success(&mut self, tool_name: &str) {
        self.state
            .consecutive_errors
            .retain(|(t, _)| t != tool_name);
    }

    /// Record that a tool call failed.
    pub fn record_error(&mut self, tool_name: &str) {
        if let Some((_, count)) = self
            .state
            .consecutive_errors
            .iter_mut()
            .find(|(t, _)| t == tool_name)
        {
            *count += 1;
        } else {
            self.state
                .consecutive_errors
                .push((tool_name.to_string(), 1));
        }

        let err_count = self
            .state
            .consecutive_errors
            .iter()
            .find(|(t, _)| t == tool_name)
            .map(|(_, c)| *c)
            .unwrap_or(0);

        if err_count >= self.config.max_consecutive_errors {
            warn!(
                tool = tool_name,
                count = err_count,
                "Consecutive error limit reached"
            );
            self.state.stop_reason = Some(StopReason::ConsecutiveErrorLimit {
                tool: tool_name.to_string(),
                count: err_count,
            });
        }
    }

    /// Record LLM response tokens.
    pub fn record_llm_tokens(&mut self, tokens: usize) {
        self.state.estimated_tokens += tokens;
    }

    /// Get a summary of the current constraint state (for injection into prompts).
    pub fn budget_hint(&self) -> String {
        let remaining_tokens = self
            .config
            .max_tokens_per_turn
            .saturating_sub(self.state.estimated_tokens);
        let pct = if self.config.max_tokens_per_turn > 0 {
            (self.state.estimated_tokens * 100) / self.config.max_tokens_per_turn
        } else {
            0
        };

        format!(
            "[预算] 工具调用: {}/{}, Token: ~{}已用({}%), 剩余~{}",
            self.state.tool_call_count,
            self.config.max_tool_calls,
            self.state.estimated_tokens,
            pct,
            remaining_tokens
        )
    }

    #[allow(dead_code)]
    pub fn stop_reason(&self) -> Option<&StopReason> {
        self.state.stop_reason.as_ref()
    }
}

fn is_mutating_tool(name: &str) -> bool {
    matches!(
        name,
        "officecli" | "write_file" | "edit_file" | "pdf"
    )
}

fn is_observation_tool(name: &str) -> bool {
    matches!(name, "read_file" | "think")
}

/// Estimate token count from a string (rough: 1 token ≈ 3.5 chars for mixed CJK/English).
pub fn estimate_tokens(text: &str) -> usize {
    (text.len() as f64 / 3.5).ceil() as usize
}
