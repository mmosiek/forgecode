use anyhow::{Context, Result, bail};
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};
pub fn print_catalog() {
    for (id, name) in [
        ("openai", "OpenAI"),
        ("deepseek", "DeepSeek"),
        ("mistral", "Mistral"),
        ("xai", "xAI"),
        ("openrouter", "OpenRouter"),
        ("groq", "Groq"),
        ("together", "Together AI"),
        ("fireworks", "Fireworks AI"),
        ("ollama", "Ollama"),
        ("lm-studio", "LM Studio"),
    ] {
        println!("{id:12} {name} — OpenAI-compatible streaming API");
    }
    for (id, name, protocol) in [
        (
            "anthropic",
            "Anthropic",
            "Messages API + streaming tool use",
        ),
        (
            "gemini",
            "Google Gemini",
            "Generative Language API + streaming function calls",
        ),
        (
            "azure",
            "Azure OpenAI",
            "Azure deployment API + streaming tool calls",
        ),
    ] {
        println!("{id:12} {name} — {protocol}");
    }
    println!("aws-bedrock  AWS Bedrock — not implemented (SigV4 adapter required)");
}
fn redact_provider_body(body: String, secret: &str) -> String {
    if secret.is_empty() {
        body
    } else {
        body.replace(secret, "[REDACTED]")
    }
}
fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(180))
        .user_agent(concat!("ForgeCode/", env!("CARGO_PKG_VERSION")))
        .build()?)
}
async fn send_retry(request: reqwest::RequestBuilder) -> Result<reqwest::Response> {
    for attempt in 0..3u32 {
        let req = request
            .try_clone()
            .context("request cannot be safely retried")?;
        match req.send().await {
            Ok(response)
                if (response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS
                    || response.status().is_server_error())
                    && attempt < 2 =>
            {
                tokio::time::sleep(Duration::from_millis(300 * 2u64.pow(attempt))).await;
            }
            Ok(response) => return Ok(response),
            Err(error) if attempt < 2 => {
                drop(error);
                tokio::time::sleep(Duration::from_millis(300 * 2u64.pow(attempt))).await;
            }
            Err(error) => return Err(error.into()),
        }
    }
    unreachable!("retry loop always returns on final attempt")
}
pub async fn list_models() -> Result<()> {
    let provider = crate::config::provider_id();
    if provider == "aws-bedrock" {
        bail!("AWS Bedrock adapter is not implemented yet");
    }
    if ![
        "openai",
        "deepseek",
        "mistral",
        "xai",
        "openrouter",
        "groq",
        "together",
        "fireworks",
        "ollama",
        "lm-studio",
        "anthropic",
        "gemini",
        "azure",
    ]
    .contains(&provider.as_str())
    {
        bail!("Unknown provider: {provider}");
    }
    if provider == "azure" {
        bail!(
            "Azure OpenAI model discovery is not exposed by this adapter; set FORGE_MODEL to your deployment name"
        );
    }
    if provider == "anthropic" {
        return list_anthropic_models().await;
    }
    if provider == "gemini" {
        return list_gemini_models().await;
    }
    let url = format!("{}/models", crate::config::base_url().trim_end_matches('/'));
    let key = crate::config::get_key(&provider)?;
    let mut req = client()?.get(url);
    if let Some(secret) = key.as_deref() {
        req = req.bearer_auth(secret);
    }
    let r = send_retry(req).await.context("model discovery failed")?;
    let s = r.status();
    if !s.is_success() {
        let body = r.text().await.unwrap_or_default();
        bail!(
            "model discovery returned {s}: {}",
            redact_provider_body(body, key.as_deref().unwrap_or(""))
        );
    }
    let v: Value = r.json().await?;
    for m in v["data"].as_array().into_iter().flatten() {
        if let Some(id) = m["id"].as_str() {
            println!("{id}");
        }
    }
    Ok(())
}
fn apply_chunk(
    v: Value,
    content: &mut String,
    calls: &mut BTreeMap<usize, Value>,
    emit: &mut impl FnMut(&str),
) {
    let delta = &v["choices"][0]["delta"];
    if let Some(s) = delta["content"].as_str() {
        content.push_str(s);
        emit(s);
    }
    if let Some(items) = delta["tool_calls"].as_array() {
        for item in items {
            let index = item["index"].as_u64().unwrap_or(0) as usize;
            let call = calls.entry(index).or_insert_with(
                || json!({"id":"","type":"function","function":{"name":"","arguments":""}}),
            );
            if let Some(id) = item["id"].as_str() {
                call["id"] = json!(id);
            }
            if let Some(kind) = item["type"].as_str() {
                call["type"] = json!(kind);
            }
            if let Some(name) = item["function"]["name"].as_str() {
                let old = call["function"]["name"].as_str().unwrap_or("");
                call["function"]["name"] = json!(format!("{old}{name}"));
            }
            if let Some(args) = item["function"]["arguments"].as_str() {
                let old = call["function"]["arguments"].as_str().unwrap_or("");
                call["function"]["arguments"] = json!(format!("{old}{args}"));
            }
        }
    }
}
pub async fn complete(
    messages: &[Value],
    tools: &Value,
    mut emit: impl FnMut(&str),
) -> Result<Value> {
    let provider = crate::config::provider_id();
    if provider == "aws-bedrock" {
        bail!("AWS Bedrock adapter is not implemented yet");
    }
    if ![
        "openai",
        "deepseek",
        "mistral",
        "xai",
        "openrouter",
        "groq",
        "together",
        "fireworks",
        "ollama",
        "lm-studio",
        "anthropic",
        "gemini",
        "azure",
    ]
    .contains(&provider.as_str())
    {
        bail!("Unknown provider: {provider}");
    }
    if provider == "anthropic" {
        return complete_anthropic(messages, tools, &mut emit).await;
    }
    if provider == "gemini" {
        return complete_gemini(messages, tools, &mut emit).await;
    }
    if provider == "azure" {
        return complete_azure(messages, tools, &mut emit).await;
    }
    let key = crate::config::get_key(&provider)?;
    if key.is_none() && !["ollama", "lm-studio"].contains(&provider.as_str()) {
        bail!(
            "No API credential configured. Run forge auth {provider} or set its environment variable."
        );
    }
    complete_openai_compatible(
        &crate::config::base_url(),
        &crate::config::model(),
        key.as_deref(),
        messages,
        tools,
        &mut emit,
    )
    .await
}
async fn complete_openai_compatible(
    base_url: &str,
    model: &str,
    api_key: Option<&str>,
    messages: &[Value],
    tools: &Value,
    emit: &mut impl FnMut(&str),
) -> Result<Value> {
    let url = format!("{}/chat/completions", base_url.trim_end_matches('/'));
    let body =
        json!({"model":model,"messages":messages,"tools":tools,"tool_choice":"auto","stream":true});
    let mut req = client()?.post(url).json(&body);
    if let Some(key) = api_key {
        req = req.bearer_auth(key);
    }
    let response = send_retry(req).await.context("provider request failed")?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        let safe = api_key
            .map(|key| body.replace(key, "[REDACTED]"))
            .unwrap_or(body);
        bail!(
            "provider returned {status}: {}",
            safe.chars().take(4000).collect::<String>()
        );
    }
    let mut stream = response.bytes_stream();
    let mut buffer = Vec::new();
    let mut content = String::new();
    let mut calls = BTreeMap::new();
    while let Some(chunk) = stream.next().await {
        buffer.extend_from_slice(&chunk?);
        while let Some(pos) = buffer.iter().position(|b| *b == b'\n') {
            let line = buffer.drain(..=pos).collect::<Vec<_>>();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:") else {
                continue;
            };
            if data.trim() == "[DONE]" {
                continue;
            }
            if let Ok(value) = serde_json::from_str::<Value>(data.trim()) {
                apply_chunk(value, &mut content, &mut calls, emit);
            }
        }
    }
    if !buffer.is_empty() {
        let line = String::from_utf8_lossy(&buffer);
        if let Some(data) = line.trim().strip_prefix("data:")
            && let Ok(value) = serde_json::from_str::<Value>(data.trim())
        {
            apply_chunk(value, &mut content, &mut calls, emit);
        }
    }
    let tool_calls: Vec<Value> = calls.into_values().collect();
    Ok(
        json!({"choices":[{"message":{"role":"assistant","content":if content.is_empty(){Value::Null}else{json!(content)},"tool_calls":tool_calls}}]}),
    )
}

fn apply_anthropic_event(
    v: Value,
    content: &mut String,
    calls: &mut BTreeMap<usize, Value>,
    emit: &mut impl FnMut(&str),
) {
    match v["type"].as_str().unwrap_or("") {
        "content_block_start" if v["content_block"]["type"] == "tool_use" => {
            let index = v["index"].as_u64().unwrap_or(0) as usize;
            calls.insert(index,json!({"id":v["content_block"]["id"],"type":"function","function":{"name":v["content_block"]["name"],"arguments":""}}));
        }
        "content_block_delta" => {
            let index = v["index"].as_u64().unwrap_or(0) as usize;
            if let Some(text) = v["delta"]["text"].as_str() {
                content.push_str(text);
                emit(text);
            }
            if v["delta"]["type"] == "input_json_delta"
                && let Some(partial) = v["delta"]["partial_json"].as_str()
                && let Some(call) = calls.get_mut(&index)
            {
                let old = call["function"]["arguments"].as_str().unwrap_or("");
                call["function"]["arguments"] = json!(format!("{old}{partial}"));
            }
        }
        _ => {}
    }
}
fn apply_gemini_event(
    v: Value,
    content: &mut String,
    calls: &mut BTreeMap<usize, Value>,
    emit: &mut impl FnMut(&str),
) {
    for (index, part) in v["candidates"][0]["content"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if let Some(text) = part["text"].as_str() {
            content.push_str(text);
            emit(text);
        }
        if let Some(function) = part.get("functionCall") {
            let name = function["name"].as_str().unwrap_or("");
            let args = function.get("args").cloned().unwrap_or(json!({}));
            calls.insert(index,json!({"id":uuid::Uuid::new_v4().to_string(),"type":"function","function":{"name":name,"arguments":args.to_string()}}));
        }
    }
}

async fn list_anthropic_models() -> Result<()> {
    let key = crate::config::get_key("anthropic")?
        .context("Run forge auth anthropic to configure credentials")?;
    let url = format!("{}/models", crate::config::base_url().trim_end_matches('/'));
    let req = client()?
        .get(url)
        .header("x-api-key", &key)
        .header("anthropic-version", "2023-06-01");
    let response = send_retry(req)
        .await
        .context("Anthropic model discovery failed")?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        bail!(
            "Anthropic model discovery returned {status}: {}",
            redact_provider_body(body, &key)
        );
    }
    let value: Value = response.json().await?;
    for model in value["data"].as_array().into_iter().flatten() {
        if let Some(id) = model["id"].as_str() {
            println!("{id}");
        }
    }
    Ok(())
}
async fn complete_anthropic(
    messages: &[Value],
    tools: &Value,
    emit: &mut impl FnMut(&str),
) -> Result<Value> {
    let key = crate::config::get_key("anthropic")?
        .context("Run forge auth anthropic to configure credentials")?;
    let base_url = crate::config::base_url();
    let model = crate::config::model();
    complete_anthropic_with_config(&base_url, &model, &key, messages, tools, emit).await
}
async fn complete_anthropic_with_config(
    base_url: &str,
    model: &str,
    key: &str,
    messages: &[Value],
    tools: &Value,
    emit: &mut impl FnMut(&str),
) -> Result<Value> {
    let mut system = String::new();
    let mut contents: Vec<Value> = Vec::new();
    for message in messages {
        match message["role"].as_str().unwrap_or("user") {
            "system" => {
                if let Some(s) = message["content"].as_str() {
                    system.push_str(s);
                }
            }
            "user" => contents.push(json!({"role":"user","content":message["content"]})),
            "assistant" => {
                let mut blocks = Vec::new();
                if let Some(s) = message["content"].as_str()
                    && !s.is_empty()
                {
                    blocks.push(json!({"type":"text","text":s}));
                }
                for call in message["tool_calls"].as_array().into_iter().flatten() {
                    let args: Value = serde_json::from_str(
                        call["function"]["arguments"].as_str().unwrap_or("{}"),
                    )
                    .unwrap_or(json!({}));
                    blocks.push(json!({"type":"tool_use","id":call["id"],"name":call["function"]["name"],"input":args}));
                }
                contents.push(json!({"role":"assistant","content":blocks}));
            }
            "tool" => {
                let id = message["tool_call_id"].as_str().unwrap_or("");
                let result = message["content"].as_str().unwrap_or("");
                let block = json!({"type":"tool_result","tool_use_id":id,"content":result});
                if let Some(last) = contents.last_mut()
                    && last["role"] == "user"
                    && let Some(arr) = last["content"].as_array_mut()
                {
                    arr.push(block);
                    continue;
                }
                contents.push(json!({"role":"user","content":[block]}));
            }
            _ => {}
        }
    }
    let anthro_tools:Vec<Value>=tools.as_array().into_iter().flatten().map(|t|json!({"name":t["function"]["name"],"description":t["function"]["description"],"input_schema":t["function"]["parameters"]})).collect();
    let mut body = json!({"model":model,"max_tokens":8192,"stream":true,"messages":contents,"tools":anthro_tools});
    if !system.is_empty() {
        body["system"] = json!(system);
    }
    let url = format!("{}/messages", base_url.trim_end_matches('/'));
    let req = client()?
        .post(url)
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .json(&body);
    let response = send_retry(req).await.context("Anthropic request failed")?;
    let status = response.status();
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        bail!(
            "Anthropic returned {status}: {}",
            redact_provider_body(text, key)
                .chars()
                .take(4000)
                .collect::<String>()
        );
    }
    let mut stream = response.bytes_stream();
    let mut buffer = Vec::new();
    let mut content = String::new();
    let mut calls = BTreeMap::<usize, Value>::new();
    while let Some(chunk) = stream.next().await {
        buffer.extend_from_slice(&chunk?);
        while let Some(pos) = buffer.iter().position(|b| *b == b'\n') {
            let line = buffer.drain(..=pos).collect::<Vec<_>>();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:") else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(data.trim()) else {
                continue;
            };
            apply_anthropic_event(v, &mut content, &mut calls, emit);
        }
    }
    let tool_calls: Vec<Value> = calls
        .into_values()
        .map(|mut c| {
            if c["function"]["arguments"].as_str().unwrap_or("").is_empty() {
                c["function"]["arguments"] = json!("{}");
            }
            c
        })
        .collect();
    Ok(
        json!({"choices":[{"message":{"role":"assistant","content":if content.is_empty(){Value::Null}else{json!(content)},"tool_calls":tool_calls}}]}),
    )
}

async fn list_gemini_models() -> Result<()> {
    let key = crate::config::get_key("gemini")?
        .context("Run forge auth gemini to configure credentials")?;
    let url = format!("{}/models", crate::config::base_url().trim_end_matches('/'));
    let req = client()?.get(url).header("x-goog-api-key", &key);
    let response = send_retry(req)
        .await
        .context("Gemini model discovery failed")?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        bail!(
            "Gemini model discovery returned {status}: {}",
            redact_provider_body(body, &key)
        );
    }
    let value: Value = response.json().await?;
    for model in value["models"].as_array().into_iter().flatten() {
        if let Some(name) = model["name"].as_str() {
            println!("{}", name.strip_prefix("models/").unwrap_or(name));
        }
    }
    Ok(())
}
async fn complete_gemini(
    messages: &[Value],
    tools: &Value,
    emit: &mut impl FnMut(&str),
) -> Result<Value> {
    let key = crate::config::get_key("gemini")?
        .context("Run forge auth gemini to configure credentials")?;
    let base_url = crate::config::base_url();
    let model = crate::config::model();
    complete_gemini_with_config(&base_url, &model, &key, messages, tools, emit).await
}
async fn complete_gemini_with_config(
    base_url: &str,
    model: &str,
    key: &str,
    messages: &[Value],
    tools: &Value,
    emit: &mut impl FnMut(&str),
) -> Result<Value> {
    let mut system = String::new();
    let mut contents: Vec<Value> = Vec::new();
    let mut tool_names = std::collections::HashMap::<String, String>::new();
    for message in messages {
        match message["role"].as_str().unwrap_or("user") {
            "system" => {
                if let Some(s) = message["content"].as_str() {
                    system.push_str(s);
                }
            }
            "user" => contents.push(json!({"role":"user","parts":[{"text":message["content"]}]})),
            "assistant" => {
                let mut parts = Vec::new();
                if let Some(s) = message["content"].as_str()
                    && !s.is_empty()
                {
                    parts.push(json!({"text":s}));
                }
                for call in message["tool_calls"].as_array().into_iter().flatten() {
                    let name = call["function"]["name"].as_str().unwrap_or("");
                    let id = call["id"].as_str().unwrap_or("");
                    tool_names.insert(id.to_owned(), name.to_owned());
                    let args: Value = serde_json::from_str(
                        call["function"]["arguments"].as_str().unwrap_or("{}"),
                    )
                    .unwrap_or(json!({}));
                    parts.push(json!({"functionCall":{"name":name,"args":args}}));
                }
                contents.push(json!({"role":"model","parts":parts}));
            }
            "tool" => {
                let id = message["tool_call_id"].as_str().unwrap_or("");
                let name = tool_names
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| "unknown_tool".into());
                let result = message["content"].as_str().unwrap_or("");
                let part = json!({"functionResponse":{"name":name,"response":{"result":result}}});
                if let Some(last) = contents.last_mut()
                    && last["role"] == "user"
                    && let Some(parts) = last["parts"].as_array_mut()
                {
                    parts.push(part);
                    continue;
                }
                contents.push(json!({"role":"user","parts":[part]}));
            }
            _ => {}
        }
    }
    let declarations:Vec<Value>=tools.as_array().into_iter().flatten().map(|t|json!({"name":t["function"]["name"],"description":t["function"]["description"],"parameters":t["function"]["parameters"]})).collect();
    let mut body = json!({"contents":contents,"tools":[{"functionDeclarations":declarations}]});
    if !system.is_empty() {
        body["systemInstruction"] = json!({"parts":[{"text":system}]});
    }
    let model = model.to_owned();
    let url = format!(
        "{}/models/{}:streamGenerateContent",
        base_url.trim_end_matches('/'),
        model
    );
    let req = client()?
        .post(url)
        .header("x-goog-api-key", key)
        .query(&[("alt", "sse".to_owned())])
        .json(&body);
    let response = send_retry(req).await.context("Gemini request failed")?;
    let status = response.status();
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        bail!(
            "Gemini returned {status}: {}",
            redact_provider_body(text, key)
                .chars()
                .take(4000)
                .collect::<String>()
        );
    }
    let mut stream = response.bytes_stream();
    let mut buffer = Vec::new();
    let mut content = String::new();
    let mut calls = BTreeMap::<usize, Value>::new();
    while let Some(chunk) = stream.next().await {
        buffer.extend_from_slice(&chunk?);
        while let Some(pos) = buffer.iter().position(|b| *b == b'\n') {
            let line = buffer.drain(..=pos).collect::<Vec<_>>();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:") else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(data.trim()) else {
                continue;
            };
            apply_gemini_event(v, &mut content, &mut calls, emit);
        }
    }
    let tool_calls: Vec<Value> = calls.into_values().collect();
    Ok(
        json!({"choices":[{"message":{"role":"assistant","content":if content.is_empty(){Value::Null}else{json!(content)},"tool_calls":tool_calls}}]}),
    )
}

async fn complete_azure(
    messages: &[Value],
    tools: &Value,
    emit: &mut impl FnMut(&str),
) -> Result<Value> {
    let key = crate::config::get_key("azure")?
        .context("Run forge auth azure or set AZURE_OPENAI_API_KEY")?;
    let endpoint = crate::config::base_url();
    if endpoint.is_empty() {
        bail!("Set AZURE_OPENAI_ENDPOINT or FORGE_BASE_URL to the Azure deployment URL");
    }
    let model = crate::config::model();
    let api_version =
        std::env::var("AZURE_OPENAI_API_VERSION").unwrap_or_else(|_| "2024-10-21".into());
    complete_azure_with_config(&endpoint, &model, &key, &api_version, messages, tools, emit).await
}
async fn complete_azure_with_config(
    endpoint: &str,
    model: &str,
    key: &str,
    api_version: &str,
    messages: &[Value],
    tools: &Value,
    emit: &mut impl FnMut(&str),
) -> Result<Value> {
    let url = format!(
        "{}/chat/completions?api-version={api_version}",
        endpoint.trim_end_matches('/')
    );
    let body =
        json!({"model":model,"messages":messages,"tools":tools,"tool_choice":"auto","stream":true});
    let req = client()?.post(url).header("api-key", key).json(&body);
    let response = send_retry(req)
        .await
        .context("Azure OpenAI request failed")?;
    let status = response.status();
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        bail!(
            "Azure OpenAI returned {status}: {}",
            redact_provider_body(text, key)
                .chars()
                .take(4000)
                .collect::<String>()
        );
    }
    let mut stream = response.bytes_stream();
    let mut buffer = Vec::new();
    let mut content = String::new();
    let mut calls = BTreeMap::new();
    while let Some(chunk) = stream.next().await {
        buffer.extend_from_slice(&chunk?);
        while let Some(pos) = buffer.iter().position(|b| *b == b'\n') {
            let line = buffer.drain(..=pos).collect::<Vec<_>>();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:") else {
                continue;
            };
            if data.trim() == "[DONE]" {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(data.trim()) {
                apply_chunk(v, &mut content, &mut calls, emit);
            }
        }
    }
    let tool_calls: Vec<Value> = calls.into_values().collect();
    Ok(
        json!({"choices":[{"message":{"role":"assistant","content":if content.is_empty(){Value::Null}else{json!(content)},"tool_calls":tool_calls}}]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[test]
    fn accumulates_streamed_tool_call_fragments() {
        let mut content = String::new();
        let mut calls = BTreeMap::new();
        let mut emitted = String::new();
        apply_chunk(
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"read_","arguments":"{\"a\":"}}]}}]}),
            &mut content,
            &mut calls,
            &mut |s| emitted.push_str(s),
        );
        apply_chunk(
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"file","arguments":"1}"}}]}}]}),
            &mut content,
            &mut calls,
            &mut |s| emitted.push_str(s),
        );
        assert_eq!(calls[&0]["function"]["name"], "read_file");
        assert_eq!(calls[&0]["function"]["arguments"], "{\"a\":1}");
    }
    #[test]
    fn streams_content_deltas() {
        let mut content = String::new();
        let mut calls = BTreeMap::new();
        let mut emitted = String::new();
        apply_chunk(
            json!({"choices":[{"delta":{"content":"hi"}}]}),
            &mut content,
            &mut calls,
            &mut |s| emitted.push_str(s),
        );
        assert_eq!(content, "hi");
        assert_eq!(emitted, "hi");
    }

    async fn read_http_request(socket: &mut tokio::net::TcpStream) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let count = socket.read(&mut chunk).await.unwrap();
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..count]);
            if let Some(header_end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&bytes[..header_end]);
                let content_len = headers
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                if bytes.len() >= header_end + 4 + content_len {
                    break;
                }
            }
        }
        bytes
    }

    #[tokio::test]
    async fn openai_compatible_adapter_streams_text_and_reassembles_tool_calls() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let request = read_http_request(&mut socket).await;
            let request_text = String::from_utf8_lossy(&request);
            let payload = request_text.split("\r\n\r\n").nth(1).unwrap_or("");
            let request_json: Value = serde_json::from_str(payload).unwrap();
            assert_eq!(request_json["model"], "integration-test-model");
            assert!(request_json["stream"].as_bool().unwrap_or(false));
            let events = vec![
                json!({"choices":[{"delta":{"content":"hello "}}]}),
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call-1","type":"function","function":{"name":"read_","arguments":"{\"path\":"}}]}}]}),
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"file","arguments":"\"src/main.rs\"}"}}]}}]}),
            ];
            let mut body = events
                .into_iter()
                .map(|event| format!("data: {}\n\n", event))
                .collect::<String>();
            body.push_str("data: [DONE]\n\n");
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });
        let mut emitted = String::new();
        let result=complete_openai_compatible(
            &format!("http://{address}"),"integration-test-model",None,
            &[json!({"role":"user","content":"inspect the entry point"})],
            &json!([{"type":"function","function":{"name":"read_file","parameters":{"type":"object"}}}]),
            &mut |text|emitted.push_str(text)
        ).await.unwrap();
        server.await.unwrap();
        assert_eq!(emitted, "hello ");
        let message = &result["choices"][0]["message"];
        assert_eq!(message["content"], "hello ");
        assert_eq!(message["tool_calls"][0]["id"], "call-1");
        assert_eq!(message["tool_calls"][0]["function"]["name"], "read_file");
        assert_eq!(
            message["tool_calls"][0]["function"]["arguments"],
            "{\"path\":\"src/main.rs\"}"
        );
    }

    #[tokio::test]
    async fn openai_compatible_adapter_redacts_api_key_from_error_body() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let _ = read_http_request(&mut socket).await;
            let body = "credential rejected: secret-test-key";
            let response = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });
        let error = complete_openai_compatible(
            &format!("http://{address}"),
            "integration-test-model",
            Some("secret-test-key"),
            &[json!({"role":"user","content":"hello"})],
            &json!([]),
            &mut |_| {},
        )
        .await
        .unwrap_err()
        .to_string();
        server.await.unwrap();
        assert!(error.contains("[REDACTED]"));
        assert!(!error.contains("secret-test-key"));
    }

    #[tokio::test]
    async fn azure_adapter_uses_deployment_api_version_and_api_key_header() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let request = read_http_request(&mut socket).await;
            let request_text = String::from_utf8_lossy(&request);
            let lower = request_text.to_ascii_lowercase();
            assert!(
                lower.contains("post /azure-deployment/chat/completions?api-version=2024-10-21 ")
            );
            assert!(lower.contains("api-key: azure-test-secret"));
            let payload = request_text.split("\r\n\r\n").nth(1).unwrap_or("");
            let request_json: Value = serde_json::from_str(payload).unwrap();
            assert_eq!(request_json["model"], "azure-deployment");
            assert!(request_json["stream"].as_bool().unwrap_or(false));
            let events = vec![
                json!({"choices":[{"delta":{"content":"Azure response"}}]}),
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"azure-call","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"README.md\"}"}}]}}]}),
            ];
            let mut body = events
                .into_iter()
                .map(|event| format!("data: {event}\n\n"))
                .collect::<String>();
            body.push_str("data: [DONE]\n\n");
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });
        let messages = [json!({"role":"user","content":"read the README"})];
        let tools = json!([{"type":"function","function":{"name":"read_file","parameters":{"type":"object"}}}]);
        let mut emitted = String::new();
        let result = complete_azure_with_config(
            &format!("http://{address}/azure-deployment"),
            "azure-deployment",
            "azure-test-secret",
            "2024-10-21",
            &messages,
            &tools,
            &mut |text| emitted.push_str(text),
        )
        .await
        .unwrap();
        server.await.unwrap();
        let message = &result["choices"][0]["message"];
        assert_eq!(message["content"], "Azure response");
        assert_eq!(emitted, "Azure response");
        assert_eq!(message["tool_calls"][0]["id"], "azure-call");
        assert_eq!(message["tool_calls"][0]["function"]["name"], "read_file");
    }

    #[tokio::test]
    async fn anthropic_adapter_sends_messages_request_and_streams_tool_use() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let request = read_http_request(&mut socket).await;
            let request_text = String::from_utf8_lossy(&request);
            let lower = request_text.to_ascii_lowercase();
            assert!(lower.contains("post /v1/messages "));
            assert!(lower.contains("x-api-key: anthropic-test-secret"));
            assert!(lower.contains("anthropic-version: 2023-06-01"));
            let payload = request_text.split("\r\n\r\n").nth(1).unwrap_or("");
            let request_json: Value = serde_json::from_str(payload).unwrap();
            assert_eq!(request_json["model"], "claude-integration-test");
            assert!(request_json["stream"].as_bool().unwrap_or(false));
            assert_eq!(request_json["system"], "Use tools carefully.");
            assert_eq!(request_json["tools"][0]["name"], "read_file");
            let events = vec![
                json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Anthropic response"}}),
                json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_mock","name":"read_file","input":{}}}),
                json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"path\":\"README.md\"}"}}),
            ];
            let body = events
                .into_iter()
                .map(|event| format!("data: {event}\n\n"))
                .collect::<String>();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });
        let messages = [
            json!({"role":"system","content":"Use tools carefully."}),
            json!({"role":"user","content":"Read the README."}),
        ];
        let tools = json!([{"type":"function","function":{"name":"read_file","description":"Read a file","parameters":{"type":"object","properties":{"path":{"type":"string"}}}}}]);
        let mut emitted = String::new();
        let result = complete_anthropic_with_config(
            &format!("http://{address}/v1"),
            "claude-integration-test",
            "anthropic-test-secret",
            &messages,
            &tools,
            &mut |text| emitted.push_str(text),
        )
        .await
        .unwrap();
        server.await.unwrap();
        let message = &result["choices"][0]["message"];
        assert_eq!(message["content"], "Anthropic response");
        assert_eq!(emitted, "Anthropic response");
        assert_eq!(message["tool_calls"][0]["id"], "toolu_mock");
        assert_eq!(message["tool_calls"][0]["function"]["name"], "read_file");
        let args: Value = serde_json::from_str(
            message["tool_calls"][0]["function"]["arguments"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(args["path"], "README.md");
    }

    #[tokio::test]
    async fn gemini_adapter_sends_api_key_header_and_streams_function_call() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let request = read_http_request(&mut socket).await;
            let request_text = String::from_utf8_lossy(&request);
            let lower = request_text.to_ascii_lowercase();
            assert!(lower.contains(
                "post /v1beta/models/gemini-integration-test:streamgeneratecontent?alt=sse "
            ));
            assert!(lower.contains("x-goog-api-key: gemini-test-secret"));
            assert!(!lower.lines().next().unwrap_or("").contains("key="));
            let payload = request_text.split("\r\n\r\n").nth(1).unwrap_or("");
            let request_json: Value = serde_json::from_str(payload).unwrap();
            assert_eq!(
                request_json["systemInstruction"]["parts"][0]["text"],
                "Follow the system instruction."
            );
            assert_eq!(
                request_json["tools"][0]["functionDeclarations"][0]["name"],
                "read_file"
            );
            let event = json!({"candidates":[{"content":{"parts":[
                {"text":"Gemini response"},
                {"functionCall":{"name":"read_file","args":{"path":"README.md"}}}
            ]}}]});
            let body = format!("data: {event}\n\n");
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });
        let messages = [
            json!({"role":"system","content":"Follow the system instruction."}),
            json!({"role":"user","content":"Read the README."}),
        ];
        let tools = json!([{"type":"function","function":{"name":"read_file","description":"Read a file","parameters":{"type":"object","properties":{"path":{"type":"string"}}}}}]);
        let mut emitted = String::new();
        let result = complete_gemini_with_config(
            &format!("http://{address}/v1beta"),
            "gemini-integration-test",
            "gemini-test-secret",
            &messages,
            &tools,
            &mut |text| emitted.push_str(text),
        )
        .await
        .unwrap();
        server.await.unwrap();
        let message = &result["choices"][0]["message"];
        assert_eq!(message["content"], "Gemini response");
        assert_eq!(emitted, "Gemini response");
        assert_eq!(message["tool_calls"][0]["function"]["name"], "read_file");
        let args: Value = serde_json::from_str(
            message["tool_calls"][0]["function"]["arguments"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(args["path"], "README.md");
    }

    #[test]
    fn model_discovery_error_redacts_api_key() {
        let message = redact_provider_body(
            "model endpoint echoed secret-model-key".to_owned(),
            "secret-model-key",
        );
        assert!(message.contains("[REDACTED]"));
        assert!(!message.contains("secret-model-key"));
    }

    #[test]
    fn anthropic_sse_events_assemble_tool_input() {
        let mut content = String::new();
        let mut calls = BTreeMap::new();
        let mut emitted = String::new();
        apply_anthropic_event(
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"write_file"}}),
            &mut content,
            &mut calls,
            &mut |s| emitted.push_str(s),
        );
        apply_anthropic_event(
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":r#"{"path":"new.txt""#}}),
            &mut content,
            &mut calls,
            &mut |s| emitted.push_str(s),
        );
        apply_anthropic_event(
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":r#", "content":"hello"}"#}}),
            &mut content,
            &mut calls,
            &mut |s| emitted.push_str(s),
        );
        assert_eq!(calls[&1]["id"], "toolu_1");
        assert_eq!(calls[&1]["function"]["name"], "write_file");
        assert_eq!(
            calls[&1]["function"]["arguments"],
            r#"{"path":"new.txt", "content":"hello"}"#
        );
    }

    #[test]
    fn gemini_candidate_events_preserve_text_and_function_call() {
        let mut content = String::new();
        let mut calls = BTreeMap::new();
        let mut emitted = String::new();
        apply_gemini_event(
            json!({"candidates":[{"content":{"parts":[{"text":"Gemini says hi"},{"functionCall":{"name":"read_file","args":{"path":"src/lib.rs"}}}]}}]}),
            &mut content,
            &mut calls,
            &mut |s| emitted.push_str(s),
        );
        assert_eq!(content, "Gemini says hi");
        assert_eq!(emitted, "Gemini says hi");
        assert_eq!(calls[&1]["function"]["name"], "read_file");
        let args: Value =
            serde_json::from_str(calls[&1]["function"]["arguments"].as_str().unwrap()).unwrap();
        assert_eq!(args["path"], "src/lib.rs");
    }
}
