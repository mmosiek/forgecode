use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;
pub fn output(action: &str, workspace: &Path) -> Result<String> {
    let root = workspace.canonicalize()?;
    anyhow::ensure!(root.is_dir(), "workspace must be a directory");
    let args: &[&str] = match action {
        "status" => &["status", "--short", "--branch"],
        "diff" => &["diff", "--no-ext-diff", "--"],
        "history" => &["log", "-n", "20", "--oneline", "--decorate"],
        "branch" => &["branch", "--show-current"],
        _ => bail!("unsupported git action"),
    };
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .context("could not start git")?;
    if !out.status.success() {
        bail!("git: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
pub fn run(action: &str, workspace: &Path) -> Result<()> {
    print!("{}", output(action, workspace)?);
    Ok(())
}
pub async fn commit(workspace: &Path, message: &str) -> Result<()> {
    anyhow::ensure!(!message.trim().is_empty(), "commit message cannot be empty");
    anyhow::ensure!(
        crate::tools::confirm_cli(&format!(
            "Create Git commit from currently staged changes with message {message:?}?"
        ))?,
        "commit denied"
    );
    let ws = crate::tools::Workspace::new(workspace)?;
    let result = ws
        .run_command("git", &["commit".into(), "-m".into(), message.into()])
        .await?;
    print!("{result}");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_non_repository() {
        let p = std::env::temp_dir().join(format!("forge-git-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&p).unwrap();
        assert!(output("status", &p).is_err());
        std::fs::remove_dir_all(p).unwrap();
    }
}
