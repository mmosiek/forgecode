use anyhow::{Context, Result, bail};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    future::Future,
    io::{self, Write},
    path::Path,
    pin::Pin,
    sync::Arc,
};
pub type ApprovalFn = Arc<dyn Fn(String) -> BoxFuture<'static, bool> + Send + Sync>;
use crate::{database::History, tools::Workspace};
const TOOL_DEFS: &str = r#"[{"type":"function","function":{"name":"list_files","description":"List project files.","parameters":{"type":"object","properties":{},"additionalProperties":false}}},{"type":"function","function":{"name":"read_file","description":"Read a UTF-8 workspace file.","parameters":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false}}},{"type":"function","function":{"name":"search_text","description":"Search literal text in project files.","parameters":{"type":"object","properties":{"query":{"type":"string"}},"required":["query"],"additionalProperties":false}}},{"type":"function","function":{"name":"write_file","description":"Create or replace a file; requires user approval.","parameters":{"type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"],"additionalProperties":false}}},{"type":"function","function":{"name":"run_command","description":"Run a program with argv in workspace; requires user approval.","parameters":{"type":"object","properties":{"program":{"type":"string"},"args":{"type":"array","items":{"type":"string"}}},"required":["program","args"],"additionalProperties":false}}}]"#;
fn tool_specs() -> Value {
    serde_json::from_str(TOOL_DEFS).expect("static tool schema")
}
async fn execute_tool(
    ws: &Workspace,
    name: &str,
    args: &Value,
    approve: &ApprovalFn,
) -> Result<String> {
    match name {
        "list_files" => Ok(ws.list()?.join("\n")),
        "read_file" => Ok(ws.read(args["path"].as_str().context("missing path")?)?),
        "search_text" => {
            let needle = args["query"].as_str().context("missing query")?;
            if needle.is_empty() {
                bail!("query cannot be empty");
            }
            let mut hits = Vec::new();
            for file in ws.list()? {
                if let Ok(text) = ws.read(&file) {
                    for (i, line) in text.lines().enumerate() {
                        if line.contains(needle) {
                            hits.push(format!("{file}:{}: {}", i + 1, line));
                            if hits.len() >= 100 {
                                return Ok(hits.join("\n"));
                            }
                        }
                    }
                }
            }
            Ok(hits.join("\n"))
        }
        "write_file" => {
            let path = args["path"].as_str().context("missing path")?;
            let content = args["content"].as_str().context("missing content")?;
            anyhow::ensure!(content.len() <= 2_000_000, "file write exceeds 2 MB limit");
            let preview = content.chars().take(800).collect::<String>();
            if !(approve)(format!(
                "Allow writing {path} ({} bytes)?\nPreview:\n{preview}",
                content.len()
            ))
            .await
            {
                bail!("user denied file write");
            }
            ws.write_file(path, content).await?;
            Ok(format!("Wrote {path} ({} bytes)", content.len()))
        }
        "run_command" => {
            let program = args["program"].as_str().context("missing program")?;
            let argv = args["args"]
                .as_array()
                .context("args must be an array")?
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .context("arguments must be strings")
                })
                .collect::<Result<Vec<_>>>()?;
            if !(approve)(format!("Run program {program:?} with arguments {argv:?}?")).await {
                bail!("user denied command");
            }
            ws.run_command(program, &argv).await
        }
        _ => bail!("unknown tool: {name}"),
    }
}
pub type ModelFuture<'a> = Pin<Box<dyn Future<Output = Result<Value>> + Send + 'a>>;
pub trait ModelTransport: Send {
    fn complete<'a>(
        &'a mut self,
        messages: &'a [Value],
        tools: &'a Value,
        emit: &'a mut (dyn FnMut(&str) + Send),
    ) -> ModelFuture<'a>;
}
struct ProviderTransport;
impl ModelTransport for ProviderTransport {
    fn complete<'a>(
        &'a mut self,
        messages: &'a [Value],
        tools: &'a Value,
        emit: &'a mut (dyn FnMut(&str) + Send),
    ) -> ModelFuture<'a> {
        Box::pin(async move { crate::provider::complete(messages, tools, |s| emit(s)).await })
    }
}
pub async fn run_agent(
    path: &Path,
    prompt: &str,
    emit: impl FnMut(&str) + Send,
    approve: ApprovalFn,
) -> Result<String> {
    let mut history = Vec::new();
    run_agent_with_history(path, prompt, &mut history, emit, approve).await
}
pub async fn run_agent_with_history(
    path: &Path,
    prompt: &str,
    messages: &mut Vec<Value>,
    emit: impl FnMut(&str) + Send,
    approve: ApprovalFn,
) -> Result<String> {
    run_agent_with_transport(path, prompt, messages, ProviderTransport, emit, approve).await
}
async fn run_agent_with_transport<T: ModelTransport>(
    path: &Path,
    prompt: &str,
    messages: &mut Vec<Value>,
    mut transport: T,
    mut emit: impl FnMut(&str) + Send,
    approve: ApprovalFn,
) -> Result<String> {
    let ws = Workspace::new(path)?;
    if messages.is_empty() {
        messages.push(json!({"role":"system","content":format!("You are ForgeCode, an autonomous coding agent in {}. Inspect before editing. Use tools for project facts and changes. Report command results truthfully. Every write and process execution requires user approval. A denied action must not be retried through another method.",ws.root().display())}));
    }
    messages.push(json!({"role":"user","content":prompt}));
    let mut final_text = String::new();
    for _ in 0..10 {
        let response = transport
            .complete(messages, &tool_specs(), &mut emit)
            .await?;
        let choice = &response["choices"][0]["message"];
        let content = choice["content"].as_str().unwrap_or("");
        if !content.is_empty() {
            final_text.push_str(content);
        }
        let calls = choice["tool_calls"].as_array().cloned().unwrap_or_default();
        messages.push(choice.clone());
        if calls.is_empty() {
            return Ok(final_text);
        }
        for call in calls {
            let id = call["id"].as_str().context("tool call missing id")?;
            let name = call["function"]["name"]
                .as_str()
                .context("tool name missing")?;
            let args: Value =
                serde_json::from_str(call["function"]["arguments"].as_str().unwrap_or("{}"))
                    .context("invalid tool arguments")?;
            emit(&format!("\n[tool: {name}]\n"));
            let result = match execute_tool(&ws, name, &args, &approve).await {
                Ok(v) => v,
                Err(error) if error.to_string().contains("user denied") => {
                    bail!("agent execution stopped because the user denied an operation");
                }
                Err(error) => format!("Tool error: {error:#}"),
            };
            messages.push(json!({"role":"tool","tool_call_id":id,"content":result}));
        }
    }
    bail!("agent reached maximum 10 model turns; narrow the request")
}
pub async fn interactive(path: &Path) -> Result<()> {
    let db = History::open(&crate::config::database_path()?)?;
    let id = db.conversation("ForgeCode chat")?;
    println!(
        "ForgeCode · workspace {} · /exit to quit",
        path.canonicalize()?.display()
    );
    let mut history = Vec::new();
    loop {
        print!("\n> ");
        io::stdout().flush()?;
        let mut input = String::new();
        if io::stdin().read_line(&mut input)? == 0 {
            break;
        }
        let text = input.trim();
        if text == "/exit" || text == "/quit" {
            break;
        }
        if text.is_empty() {
            continue;
        }
        db.add(&id, &json!({"role":"user","content":text}))?;
        let mut response = String::new();
        run_agent_with_history(
            path,
            text,
            &mut history,
            |s| {
                print!("{s}");
                let _ = io::stdout().flush();
                response.push_str(s);
            },
            cli_approval(),
        )
        .await?;
        println!();
        db.add(&id, &json!({"role":"assistant","content":response}))?;
    }
    Ok(())
}
pub async fn run_once(path: &Path, prompt: &str) -> Result<()> {
    run_agent(path, prompt, |s| print!("{s}"), cli_approval()).await?;
    println!();
    Ok(())
}
fn cli_approval() -> ApprovalFn {
    Arc::new(|prompt| {
        Box::pin(async move {
            tokio::task::spawn_blocking(move || crate::tools::confirm_cli(&prompt).unwrap_or(false))
                .await
                .unwrap_or(false)
        })
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tool_schema_is_valid() {
        assert_eq!(tool_specs().as_array().unwrap().len(), 5);
    }
}

#[cfg(test)]
mod permission_tests {
    use super::*;
    #[tokio::test]
    async fn denied_write_does_not_modify_workspace() {
        let root = std::env::temp_dir().join(format!("forge-agent-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let ws = Workspace::new(&root).unwrap();
        let approval: ApprovalFn = Arc::new(|_| Box::pin(async { false }));
        let args = json!({"path":"blocked.txt","content":"must not be written"});
        assert!(
            execute_tool(&ws, "write_file", &args, &approval)
                .await
                .is_err()
        );
        assert!(!root.join("blocked.txt").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn approved_write_creates_workspace_file() {
        let root = std::env::temp_dir().join(format!("forge-agent-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let ws = Workspace::new(&root).unwrap();
        let approval: ApprovalFn = Arc::new(|_| Box::pin(async { true }));
        let args = json!({"path":"src/generated.rs","content":"pub fn generated() {}"});
        execute_tool(&ws, "write_file", &args, &approval)
            .await
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("src/generated.rs")).unwrap(),
            "pub fn generated() {}"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod loop_tests {
    use super::*;
    struct FakeTransport {
        responses: VecDeque<Value>,
    }
    impl ModelTransport for FakeTransport {
        fn complete<'a>(
            &'a mut self,
            _messages: &'a [Value],
            _tools: &'a Value,
            _emit: &'a mut (dyn FnMut(&str) + Send),
        ) -> ModelFuture<'a> {
            Box::pin(async move {
                self.responses
                    .pop_front()
                    .context("fake response queue exhausted")
            })
        }
    }
    fn temp_workspace() -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("forge-loop-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }
    #[tokio::test]
    async fn agent_loop_executes_tool_then_returns_final_answer() {
        let root = temp_workspace();
        let responses = VecDeque::from([
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[{"id":"call-write-1","type":"function","function":{"name":"write_file","arguments":"{\"path\":\"generated.txt\",\"content\":\"created by agent\"}"}}]}}]}),
            json!({"choices":[{"message":{"role":"assistant","content":"File created and verified.","tool_calls":[]}}]}),
        ]);
        let fake = FakeTransport { responses };
        let approval: ApprovalFn = Arc::new(|_| Box::pin(async { true }));
        let mut history = Vec::new();
        let answer = run_agent_with_transport(
            &root,
            "Create generated.txt",
            &mut history,
            fake,
            |_| {},
            approval,
        )
        .await
        .unwrap();
        assert_eq!(answer, "File created and verified.");
        assert_eq!(
            std::fs::read_to_string(root.join("generated.txt")).unwrap(),
            "created by agent"
        );
        assert!(
            history
                .iter()
                .any(|m| m["role"] == "tool" && m["tool_call_id"] == "call-write-1")
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn agent_loop_does_not_write_when_approval_is_denied() {
        let root = temp_workspace();
        let responses = VecDeque::from([
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[{"id":"call-write-2","type":"function","function":{"name":"write_file","arguments":"{\"path\":\"denied.txt\",\"content\":\"blocked\"}"}}]}}]}),
            json!({"choices":[{"message":{"role":"assistant","content":"Write was denied.","tool_calls":[]}}]}),
        ]);
        let fake = FakeTransport {
            responses,
            calls: 0,
        };
        let approval: ApprovalFn = Arc::new(|_| Box::pin(async { false }));
        let mut history = Vec::new();
        let error = run_agent_with_transport(
            &root,
            "Create denied.txt",
            &mut history,
            fake,
            |_| {},
            approval,
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("execution stopped"));
        assert!(!root.join("denied.txt").exists());
        assert!(
            history
                .iter()
                .any(|m| m["role"] == "tool"
                    && m["content"].as_str().unwrap_or("").contains("denied"))
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
