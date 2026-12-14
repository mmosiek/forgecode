mod agent;
#[cfg(feature = "desktop")]
mod app;
mod config;
mod database;
mod git;
mod provider;
pub mod tools;
use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
#[derive(Parser)]
#[command(
    name = "forge",
    version,
    about = "ForgeCode — a native Rust AI coding agent"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}
#[derive(Subcommand)]
enum Command {
    Chat {
        #[arg(default_value = ".")]
        workspace: PathBuf,
    },
    Run {
        prompt: String,
        #[arg(default_value = ".")]
        workspace: PathBuf,
    },
    Models,
    Providers,
    Config,
    Doctor,
    Auth {
        provider: String,
    },
    Workspace {
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    Git {
        #[arg(value_parser=["status","diff","history","branch","commit"])]
        action: String,
        #[arg(short, long)]
        message: Option<String>,
        #[arg(default_value = ".")]
        workspace: PathBuf,
    },
    Version,
}
#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .init();
    match Cli::parse().command {
        None => {
            #[cfg(feature = "desktop")]
            eframe::run_native(
                "ForgeCode",
                eframe::NativeOptions::default(),
                Box::new(|cc| Ok(Box::new(app::ForgeApp::new(cc)))),
            )
            .map_err(|e| anyhow::anyhow!("desktop startup failed: {e}"))?;
            #[cfg(not(feature = "desktop"))]
            println!("ForgeCode CLI. Use forge --help.");
        }
        Some(Command::Version) => println!("ForgeCode {}", env!("CARGO_PKG_VERSION")),
        Some(Command::Providers) => provider::print_catalog(),
        Some(Command::Config) => config::print_config()?,
        Some(Command::Doctor) => config::doctor()?,
        Some(Command::Auth { provider }) => config::save_key(&provider)?,
        Some(Command::Workspace { path }) => {
            let p = path.canonicalize()?;
            anyhow::ensure!(p.is_dir(), "workspace must be a directory");
            println!("{}", p.display());
        }
        Some(Command::Models) => provider::list_models().await?,
        Some(Command::Git {
            action,
            message,
            workspace,
        }) => {
            if action == "commit" {
                git::commit(
                    &workspace,
                    message
                        .as_deref()
                        .context("git commit requires --message")?,
                )
                .await?
            } else {
                git::run(&action, &workspace)?
            }
        }
        Some(Command::Chat { workspace }) => agent::interactive(&workspace).await?,
        Some(Command::Run { prompt, workspace }) => agent::run_once(&workspace, &prompt).await?,
    }
    Ok(())
}
