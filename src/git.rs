use anyhow::{Context,Result,bail};
use std::path::Path;
use std::process::Command;
pub fn run(action:&str,workspace:&Path)->Result<()>{let root=workspace.canonicalize()?;anyhow::ensure!(root.is_dir(),"workspace must be a directory");let args:&[&str]=match action{"status"=>&["status","--short","--branch"],"diff"=>&["diff","--no-ext-diff","--"],"history"=>&["log","-n","20","--oneline","--decorate"],_=>bail!("unsupported git action")};let out=Command::new("git").args(args).current_dir(root).output().context("could not start git")?;if !out.status.success(){bail!("git: {}",String::from_utf8_lossy(&out.stderr).trim());}print!("{}",String::from_utf8_lossy(&out.stdout));Ok(())}
