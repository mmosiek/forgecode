use anyhow::{Context, Result, bail};
use directories::ProjectDirs;
use std::sync::{OnceLock, RwLock};
static RUNTIME: OnceLock<RwLock<Option<(String, String)>>> = OnceLock::new();
pub fn set_runtime(provider: &str, model: &str) {
    let lock = RUNTIME.get_or_init(|| RwLock::new(None));
    if let Ok(mut value) = lock.write() {
        *value = Some((provider.to_owned(), model.to_owned()));
    }
}
fn runtime() -> Option<(String, String)> {
    RUNTIME
        .get()
        .and_then(|v| v.read().ok().and_then(|g| g.clone()))
}
pub fn database_path() -> Result<std::path::PathBuf> {
    Ok(ProjectDirs::from("dev", "ForgeCode", "ForgeCode")
        .context("application data directory unavailable")?
        .data_dir()
        .join("forgecode.sqlite3"))
}
pub fn provider_id() -> String {
    runtime()
        .map(|v| v.0)
        .or_else(|| std::env::var("FORGE_PROVIDER").ok())
        .unwrap_or_else(|| "openai".into())
}
pub fn model() -> String {
    runtime()
        .map(|v| v.1)
        .or_else(|| std::env::var("FORGE_MODEL").ok())
        .unwrap_or_else(|| {
            match provider_id().as_str() {
                "anthropic" => "claude-sonnet-4-5",
                "gemini" => "gemini-2.5-flash",
                _ => "gpt-4.1",
            }
            .into()
        })
}
pub fn base_url() -> String {
    if let Ok(url) = std::env::var("FORGE_BASE_URL") {
        return url;
    }
    let p = provider_id();
    if p == "azure" {
        return std::env::var("AZURE_OPENAI_ENDPOINT").unwrap_or_default();
    }
    match p.as_str() {
        "openai" => "https://api.openai.com/v1",
        "deepseek" => "https://api.deepseek.com/v1",
        "mistral" => "https://api.mistral.ai/v1",
        "xai" => "https://api.x.ai/v1",
        "openrouter" => "https://openrouter.ai/api/v1",
        "groq" => "https://api.groq.com/openai/v1",
        "together" => "https://api.together.xyz/v1",
        "fireworks" => "https://api.fireworks.ai/inference/v1",
        "ollama" => "http://127.0.0.1:11434/v1",
        "lm-studio" => "http://127.0.0.1:1234/v1",
        "anthropic" => "https://api.anthropic.com/v1",
        "gemini" => "https://generativelanguage.googleapis.com/v1beta",
        _ => "https://api.openai.com/v1",
    }
    .into()
}
pub fn get_key(id: &str) -> Result<Option<String>> {
    if ["ollama", "lm-studio"].contains(&id) {
        return Ok(None);
    }
    let env = if id == "azure" {
        "AZURE_OPENAI_API_KEY".to_owned()
    } else {
        format!("{}_API_KEY", id.to_ascii_uppercase().replace("-", "_"))
    };
    if let Ok(v) = std::env::var(env)
        && !v.is_empty()
    {
        return Ok(Some(v));
    }
    let entry = keyring::Entry::new("forgecode", id).context("could not open OS keychain")?;
    match entry.get_password() {
        Ok(v) => Ok(Some(v)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e).context("could not read credential"),
    }
}
pub fn store_key(id: &str, key: &mut String) -> Result<()> {
    if key.trim().is_empty() {
        bail!("API key may not be empty");
    }
    let result = keyring::Entry::new("forgecode", id).and_then(|entry| entry.set_password(key));
    zeroize::Zeroize::zeroize(key);
    result.context("could not store credential in OS keychain")?;
    Ok(())
}
pub fn save_key(id: &str) -> Result<()> {
    let mut key = rpassword::prompt_password(format!("API key for {id} (hidden): "))?;
    store_key(id, &mut key)?;
    println!("Credential stored in OS keychain.");
    Ok(())
}
pub fn print_config() -> Result<()> {
    println!("Provider: {}", provider_id());
    println!("Model: {}", model());
    println!("Base URL: {}", base_url());
    println!(
        "Credential: {}",
        if get_key(&provider_id())?.is_some() {
            "available (hidden)"
        } else {
            "not configured"
        }
    );
    println!("Database: {}", database_path()?.display());
    Ok(())
}
pub fn doctor() -> Result<()> {
    println!("ForgeCode {}", env!("CARGO_PKG_VERSION"));
    println!(
        "Git: {}",
        if std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_ok()
        {
            "available"
        } else {
            "missing"
        }
    );
    println!("Provider: {}", provider_id());
    println!(
        "Credential: {}",
        if get_key(&provider_id())?.is_some() {
            "configured"
        } else if ["ollama", "lm-studio"].contains(&provider_id().as_str()) {
            "optional for local endpoint"
        } else {
            "missing"
        }
    );
    std::fs::create_dir_all(database_path()?.parent().unwrap())?;
    println!("Data directory: writable");
    Ok(())
}
