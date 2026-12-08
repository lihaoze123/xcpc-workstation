//! Cancellable Agent Runner loop, single-active-turn guard, step-limit guardrail,
//! blocking tool execution bridge, and `/compact` conversation summarizer.

use super::chat_completions::stream_chat_completions;
use super::responses::stream_responses;
use super::types::{
    AgentStreamEvent, CancelToken, ClientConfig, ClientError, ClientProtocol, ImageAttachment,
    Message, MessageRole, StreamResponse, ToolDefinition, Usage,
};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// Default maximum consecutive tool-execution steps per turn before pausing cleanly.
pub const DEFAULT_MAX_TOOL_STEPS: usize = 25;

/// Output returned by a synchronous [`ToolExecutor`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolExecOutput {
    pub ok: bool,
    pub output_text: String,
    pub images: Vec<ImageAttachment>,
}

impl ToolExecOutput {
    pub fn ok(output_text: impl Into<String>) -> Self {
        Self {
            ok: true,
            output_text: output_text.into(),
            images: Vec::new(),
        }
    }

    pub fn ok_with_images(output_text: impl Into<String>, images: Vec<ImageAttachment>) -> Self {
        Self {
            ok: true,
            output_text: output_text.into(),
            images,
        }
    }

    pub fn err(output_text: impl Into<String>) -> Self {
        Self {
            ok: false,
            output_text: output_text.into(),
            images: Vec::new(),
        }
    }
}

/// Synchronous tool execution bridge invoked on a `tokio::task::spawn_blocking` thread.
pub trait ToolExecutor: Send + Sync {
    fn execute(&self, name: &str, args: Value, cancel: Arc<AtomicBool>) -> ToolExecOutput;
}

/// Parameters for a single [`AgentRunner::run_turn`] invocation.
#[derive(Debug, Clone)]
pub struct AgentTurnRequest {
    pub config: ClientConfig,
    pub system_prompt: Option<String>,
    pub history: Vec<Message>,
    pub tools: Vec<ToolDefinition>,
    pub max_tool_steps: usize,
}

impl AgentTurnRequest {
    pub fn new(config: ClientConfig, history: Vec<Message>) -> Self {
        Self {
            config,
            system_prompt: None,
            history,
            tools: Vec::new(),
            max_tool_steps: DEFAULT_MAX_TOOL_STEPS,
        }
    }
}

/// Final summary returned when [`AgentRunner::run_turn`] finishes, pauses, or is cancelled.
#[derive(Debug, Clone)]
pub struct AgentTurnResult {
    /// All assistant and tool messages produced during this turn (append to session history).
    pub new_messages: Vec<Message>,
    /// The final assistant message emitted in this turn, if any.
    pub final_assistant_message: Option<Message>,
    /// Number of tool-execution steps completed in this turn.
    pub steps_executed: usize,
    /// `true` when the turn paused cleanly upon reaching `max_tool_steps` so the caller can resume.
    pub paused_at_step_limit: bool,
    /// `true` when the turn was aborted via [`CancelToken`].
    pub cancelled: bool,
    pub total_usage: Usage,
    pub duration_ms: u64,
}

/// Dispatches a single streaming model call to the configured protocol adapter.
pub async fn stream_once<F>(
    config: &ClientConfig,
    system_prompt: Option<&str>,
    messages: &[Message],
    tools: &[ToolDefinition],
    cancel: &CancelToken,
    on_event: F,
) -> Result<StreamResponse, ClientError>
where
    F: FnMut(AgentStreamEvent),
{
    match config.protocol {
        ClientProtocol::ChatCompletions => {
            stream_chat_completions(config, system_prompt, messages, tools, cancel, on_event).await
        }
        ClientProtocol::Responses => {
            stream_responses(config, system_prompt, messages, tools, cancel, on_event).await
        }
    }
}

/// RAII guard ensuring `active_turn` is always released when a turn exits.
struct ActiveTurnGuard {
    flag: Arc<AtomicBool>,
}

impl Drop for ActiveTurnGuard {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

/// Stateful coordinator enforcing a single active agent turn at a time.
#[derive(Debug, Clone, Default)]
pub struct AgentRunner {
    active_turn: Arc<AtomicBool>,
}

impl AgentRunner {
    pub fn new() -> Self {
        Self {
            active_turn: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Returns `true` if a turn is currently executing.
    pub fn is_busy(&self) -> bool {
        self.active_turn.load(Ordering::SeqCst)
    }

    /// Runs an agentic loop: streams model output, executes requested tools via
    /// `tokio::task::spawn_blocking`, feeds tool outputs back to the model, and repeats
    /// until the model produces a final text response, `max_tool_steps` is reached, or
    /// `cancel` is triggered.
    pub async fn run_turn<F>(
        &self,
        req: AgentTurnRequest,
        executor: Arc<dyn ToolExecutor>,
        cancel: CancelToken,
        mut on_event: F,
    ) -> Result<AgentTurnResult, ClientError>
    where
        F: FnMut(AgentStreamEvent) + Send,
    {
        if self
            .active_turn
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(ClientError::Busy);
        }
        let _guard = ActiveTurnGuard {
            flag: Arc::clone(&self.active_turn),
        };

        let started = Instant::now();
        let max_steps = req.max_tool_steps.max(1);
        let mut messages = req.history;
        let mut new_messages = Vec::new();
        let mut final_assistant_message: Option<Message> = None;
        let mut steps_executed: usize = 0;
        let mut paused_at_step_limit = false;
        let mut cancelled = false;
        let mut total_usage = Usage::default();

        loop {
            if cancel.is_cancelled() {
                cancelled = true;
                break;
            }

            let stream_res = stream_once(
                &req.config,
                req.system_prompt.as_deref(),
                &messages,
                &req.tools,
                &cancel,
                &mut on_event,
            )
            .await;

            let resp = match stream_res {
                Ok(r) => r,
                Err(ClientError::Cancelled) => {
                    cancelled = true;
                    break;
                }
                Err(err) => {
                    on_event(AgentStreamEvent::Error {
                        message: err.to_string(),
                    });
                    return Err(err);
                }
            };

            total_usage.accumulate(&resp.usage);
            let assistant_msg = resp.message;
            let tool_calls = assistant_msg.tool_calls.clone();

            final_assistant_message = Some(assistant_msg.clone());
            messages.push(assistant_msg.clone());
            new_messages.push(assistant_msg);

            if tool_calls.is_empty() {
                break;
            }

            for tc in tool_calls {
                if cancel.is_cancelled() {
                    cancelled = true;
                    break;
                }

                let parsed_args = parse_tool_arguments(&tc.arguments_json);
                on_event(AgentStreamEvent::ToolExecStart {
                    id: tc.id.clone(),
                    name: tc.name.clone(),
                    arguments: parsed_args.clone(),
                });

                let tool_started = Instant::now();
                let exec_ref = Arc::clone(&executor);
                let tool_name = tc.name.clone();
                let cancel_flag = cancel.flag();

                let join_handle = tokio::task::spawn_blocking(move || {
                    exec_ref.execute(&tool_name, parsed_args, cancel_flag)
                });

                let exec_output = tokio::select! {
                    biased;
                    _ = cancel.notified() => {
                        cancelled = true;
                        break;
                    }
                    joined = join_handle => match joined {
                        Ok(output) => output,
                        Err(join_err) => ToolExecOutput::err(format!("tool task panicked: {join_err}")),
                    }
                };

                let tool_duration_ms = tool_started.elapsed().as_millis() as u64;
                on_event(AgentStreamEvent::ToolExecFinish {
                    id: tc.id.clone(),
                    name: tc.name.clone(),
                    ok: exec_output.ok,
                    duration_ms: tool_duration_ms,
                    output_text: exec_output.output_text.clone(),
                    images: exec_output.images.clone(),
                });

                let tool_msg = Message::tool_result(
                    tc.id,
                    Some(tc.name),
                    exec_output.output_text,
                    exec_output.images,
                );
                messages.push(tool_msg.clone());
                new_messages.push(tool_msg);
            }

            if cancelled {
                break;
            }

            steps_executed += 1;
            if steps_executed >= max_steps {
                paused_at_step_limit = true;
                break;
            }
        }

        let duration_ms = started.elapsed().as_millis() as u64;
        on_event(AgentStreamEvent::TurnComplete {
            assistant_message: final_assistant_message.clone(),
            steps_executed,
            paused_at_step_limit,
            cancelled,
            total_usage: total_usage.clone(),
            duration_ms,
        });

        Ok(AgentTurnResult {
            new_messages,
            final_assistant_message,
            steps_executed,
            paused_at_step_limit,
            cancelled,
            total_usage,
            duration_ms,
        })
    }
}

fn parse_tool_arguments(raw: &str) -> Value {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return json!({});
    }
    serde_json::from_str::<Value>(trimmed).unwrap_or_else(|_| json!({ "_raw": trimmed }))
}

const COMPACT_SYSTEM_PROMPT: &str = "\
You are compacting an ongoing XCPC Workstation AI conversation into a concise, \
high-signal checkpoint summary so the session can continue with minimal context usage.\n\
Preserve:\n\
1. User goals, constraints, and confirmed decisions.\n\
2. Concrete identifiers: problem IDs, contest IDs, file paths, modified files, and tool outcomes.\n\
3. Unresolved issues, failing tests/verdicts, and next planned steps.\n\
Omit verbose raw outputs and pleasantries. Write in the same language as the conversation.";

/// Summarizes prior conversation `history` into a compact checkpoint text using the
/// active model configuration (used for `/compact`).
pub async fn compact_conversation(
    config: &ClientConfig,
    history: &[Message],
    cancel: &CancelToken,
) -> Result<(String, Usage), ClientError> {
    if history.is_empty() {
        return Ok((String::new(), Usage::default()));
    }

    let mut transcript = String::new();
    for msg in history {
        let role_label = match msg.role {
            MessageRole::System => "SYSTEM",
            MessageRole::User => "USER",
            MessageRole::Assistant => "ASSISTANT",
            MessageRole::Tool => "TOOL",
        };
        transcript.push_str(&format!("[{role_label}]\n"));
        let text = msg.text_content();
        if !text.is_empty() {
            transcript.push_str(&text);
            transcript.push('\n');
        }
        for tc in &msg.tool_calls {
            transcript.push_str(&format!("-> call {}({})\n", tc.name, tc.arguments_json));
        }
        transcript.push('\n');
    }

    let prompt_msg = Message::user(format!(
        "Please summarize the following conversation history into a compact checkpoint:\n\n{transcript}"
    ));

    let resp = stream_once(
        config,
        Some(COMPACT_SYSTEM_PROMPT),
        &[prompt_msg],
        &[],
        cancel,
        |_| {},
    )
    .await?;

    Ok((resp.message.text_content().trim().to_string(), resp.usage))
}
