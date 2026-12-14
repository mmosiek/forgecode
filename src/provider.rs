use anyhow::{Context,Result,bail};
use futures_util::StreamExt;
use serde_json::{json,Value};
use std::{collections::BTreeMap,time::Duration};
pub fn print_catalog(){for(id,name)in[("openai","OpenAI"),("deepseek","DeepSeek"),("mistral","Mistral"),("xai","xAI"),("openrouter","OpenRouter"),("groq","Groq"),("together","Together AI"),("fireworks","Fireworks AI"),("ollama","Ollama"),("lm-studio","LM Studio")]{println!("{id:12} {name} (OpenAI-compatible Chat Completions)");}println!("Anthropic, Gemini, Azure OpenAI and Bedrock need dedicated adapters and are not implemented.");}
fn client()->Result<reqwest::Client>{Ok(reqwest::Client::builder().connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(180)).user_agent(concat!("ForgeCode/",env!("CARGO_PKG_VERSION"))).build()?)}
pub async fn list_models()->Result<()>{let provider=crate::config::provider_id();let url=format!("{}/models",crate::config::base_url().trim_end_matches('/'));let mut req=client()?.get(url);if let Some(k)=crate::config::get_key(&provider)?{req=req.bearer_auth(k);}let r=req.send().await.context("model discovery failed")?;let s=r.status();if !s.is_success(){bail!("model discovery returned {s}: {}",r.text().await.unwrap_or_default());}let v:Value=r.json().await?;for m in v["data"].as_array().into_iter().flatten(){if let Some(id)=m["id"].as_str(){println!("{id}");}}Ok(())}
fn apply_chunk(v:Value,content:&mut String,calls:&mut BTreeMap<usize,Value>,emit:&mut impl FnMut(&str)){let delta=&v["choices"][0]["delta"];if let Some(s)=delta["content"].as_str(){content.push_str(s);emit(s);}if let Some(items)=delta["tool_calls"].as_array(){for item in items{let index=item["index"].as_u64().unwrap_or(0) as usize;let call=calls.entry(index).or_insert_with(||json!({"id":"","type":"function","function":{"name":"","arguments":""}}));if let Some(id)=item["id"].as_str(){call["id"]=json!(id);}if let Some(kind)=item["type"].as_str(){call["type"]=json!(kind);}if let Some(name)=item["function"]["name"].as_str(){let old=call["function"]["name"].as_str().unwrap_or("");call["function"]["name"]=json!(format!("{old}{name}"));}if let Some(args)=item["function"]["arguments"].as_str(){let old=call["function"]["arguments"].as_str().unwrap_or("");call["function"]["arguments"]=json!(format!("{old}{args}"));}}}}
pub async fn complete(messages:&[Value],tools:&Value,mut emit:impl FnMut(&str))->Result<Value>{let provider=crate::config::provider_id();let url=format!("{}/chat/completions",crate::config::base_url().trim_end_matches('/'));let body=json!({"model":crate::config::model(),"messages":messages,"tools":tools,"tool_choice":"auto","stream":true});let mut req=client()?.post(url).json(&body);if let Some(k)=crate::config::get_key(&provider)?{req=req.bearer_auth(k);}else if !["ollama","lm-studio"].contains(&provider.as_str()){bail!("No API credential configured. Run forge auth {provider} or set its environment variable.");}let response=req.send().await.context("provider request failed")?;let status=response.status();if !status.is_success(){let body=response.text().await.unwrap_or_default();let secret=crate::config::get_key(&provider)?.unwrap_or_default();let safe=if secret.is_empty(){body}else{body.replace(&secret,"[REDACTED]")};bail!("provider returned {status}: {}",safe.chars().take(4000).collect::<String>());}let mut stream=response.bytes_stream();let mut buffer=Vec::new();let mut content=String::new();let mut calls=BTreeMap::new();while let Some(chunk)=stream.next().await{buffer.extend_from_slice(&chunk?);while let Some(pos)=buffer.iter().position(|b|*b==b'\n'){let line=buffer.drain(..=pos).collect::<Vec<_>>();let line=String::from_utf8_lossy(&line);let Some(data)=line.trim().strip_prefix("data:")else{continue};if data.trim()=="[DONE]"{break;}if let Ok(v)=serde_json::from_str::<Value>(data.trim()){apply_chunk(v,&mut content,&mut calls,&mut emit);}}}if !buffer.is_empty(){let line=String::from_utf8_lossy(&buffer);if let Some(data)=line.trim().strip_prefix("data:"){if let Ok(v)=serde_json::from_str::<Value>(data.trim()){apply_chunk(v,&mut content,&mut calls,&mut emit);}}}let tool_calls:Vec<Value>=calls.into_values().collect();Ok(json!({"choices":[{"message":{"role":"assistant","content":if content.is_empty(){Value::Null}else{json!(content)},"tool_calls":tool_calls}}]}))}

#[cfg(test)]
mod tests{
 use super::*;
 #[test]
 fn accumulates_streamed_tool_call_fragments(){
  let mut content=String::new();let mut calls=BTreeMap::new();let mut emitted=String::new();
  apply_chunk(json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_","type":"function","function":{"name":"read_","arguments":"{\\"path\\""}}]}}]}),&mut content,&mut calls,&mut |s|emitted.push_str(s));
  apply_chunk(json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"file","arguments":":\\"src/lib.rs\\"}"}}]}}]}),&mut content,&mut calls,&mut |s|emitted.push_str(s));
  assert_eq!(calls[&0]["function"]["name"],"read_file");
  assert_eq!(calls[&0]["function"]["arguments"],"{\\"path\\":\\"src/lib.rs\\"}");
 }
 #[test]
 fn streams_content_deltas(){
  let mut content=String::new();let mut calls=BTreeMap::new();let mut emitted=String::new();
  apply_chunk(json!({"choices":[{"delta":{"content":"hi"}}]}),&mut content,&mut calls,&mut |s|emitted.push_str(s));
  assert_eq!(content,"hi");assert_eq!(emitted,"hi");
 }
}
