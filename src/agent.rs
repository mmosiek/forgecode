use anyhow::Result;
use serde_json::{Value,json};
use std::io::{self,Write};
use std::path::Path;
use crate::{database::History,tools::Workspace};
pub async fn interactive(path:&Path)->Result<()>{let ws=Workspace::new(path)?;let db=History::open(&crate::config::database_path()?)?;let id=db.conversation("ForgeCode chat")?;let mut messages:Vec<Value>=Vec::new();println!("ForgeCode · {} files · /exit to quit",ws.list()?.len());loop{print!("\n> ");io::stdout().flush()?;let mut input=String::new();if io::stdin().read_line(&mut input)?==0{break;}let text=input.trim();if text=="/exit"||text=="/quit"{break;}if text.is_empty(){continue;}messages.push(json!({"role":"user","content":text}));db.add(&id,messages.last().unwrap())?;let response=crate::provider::chat(&messages,ws.root()).await?;messages.push(json!({"role":"assistant","content":response}));db.add(&id,messages.last().unwrap())?;}Ok(())}
pub async fn run_once(path:&Path,prompt:&str)->Result<()>{let ws=Workspace::new(path)?;let messages=vec![json!({"role":"user","content":prompt})];crate::provider::chat(&messages,ws.root()).await?;Ok(())}
