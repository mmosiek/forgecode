use anyhow::{Context, Result, bail};
use ignore::WalkBuilder;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;
pub struct Workspace {
    root: PathBuf,
}
impl Workspace {
    pub fn new(path: &Path) -> Result<Self> {
        let root = path.canonicalize().context("workspace must exist")?;
        anyhow::ensure!(root.is_dir(), "workspace must be a directory");
        Ok(Self { root })
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn resolve(&self, relative: &str) -> Result<PathBuf> {
        let rel = Path::new(relative);
        if rel.is_absolute()
            || rel.components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            bail!("path must be workspace-relative and may not traverse parents");
        }
        let target = self.root.join(rel);
        let mut ancestor = target.as_path();
        while !ancestor.exists() {
            ancestor = ancestor.parent().context("invalid path")?;
        }
        let canonical = ancestor.canonicalize()?;
        anyhow::ensure!(
            canonical.starts_with(&self.root),
            "path escapes workspace through symlink"
        );
        Ok(canonical.join(target.strip_prefix(ancestor)?))
    }
    pub fn read(&self, relative: &str) -> Result<String> {
        let p = self.resolve(relative)?;
        let m = std::fs::metadata(&p)?;
        anyhow::ensure!(
            m.is_file() && m.len() <= 1_000_000,
            "not a regular file or exceeds 1 MB"
        );
        Ok(std::fs::read_to_string(p)?)
    }
    pub fn list(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for e in WalkBuilder::new(&self.root)
            .hidden(false)
            .max_depth(Some(6))
            .build()
        {
            let e = e?;
            if e.file_type().is_some_and(|t| t.is_file()) {
                out.push(e.path().strip_prefix(&self.root)?.display().to_string());
                if out.len() >= 500 {
                    break;
                }
            }
        }
        out.sort();
        Ok(out)
    }
    pub async fn write_approved(&self, relative: &str, content: &str) -> Result<()> {
        let p = self.resolve(relative)?;
        anyhow::ensure!(
            confirm_cli(&format!(
                "Allow writing {} ({} bytes)?",
                p.display(),
                content.len()
            ))?,
            "write denied"
        );
        self.write_file(relative, content).await
    }
    pub async fn write_file(&self, relative: &str, content: &str) -> Result<()> {
        anyhow::ensure!(content.len() <= 2_000_000, "file write exceeds 2 MB limit");
        let p = self.resolve(relative)?;
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let safe = self.resolve(relative)?;
        std::fs::write(safe, content)?;
        Ok(())
    }
    pub async fn command_approved(&self, program: &str, args: &[String]) -> Result<()> {
        anyhow::ensure!(
            confirm_cli(&format!("Run process: {} {}?", program, args.join(" ")))?,
            "command denied"
        );
        self.run_command(program, args).await.map(|_| ())
    }
    pub async fn run_command(&self, program: &str, args: &[String]) -> Result<String> {
        anyhow::ensure!(!program.trim().is_empty(), "empty executable");
        let out = tokio::time::timeout(
            std::time::Duration::from_secs(90),
            Command::new(program)
                .args(args)
                .current_dir(&self.root)
                .env_clear()
                .envs(std::env::vars().filter(|(key, _)| !is_sensitive_env(key)))
                .stdin(Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await
        .context("command timed out")??;
        let stdout = redact_secrets(String::from_utf8_lossy(&out.stdout).into_owned());
        let stderr = redact_secrets(String::from_utf8_lossy(&out.stderr).into_owned());
        anyhow::ensure!(
            out.status.success(),
            "command exited with {}: {}",
            out.status,
            stderr
        );
        Ok(format!("{stdout}{stderr}"))
    }
}
pub fn confirm_cli(q: &str) -> Result<bool> {
    use std::io::{self, Write};
    print!("{q} [y/N] ");
    io::stdout().flush()?;
    let mut s = String::new();
    io::stdin().read_line(&mut s)?;
    Ok(matches!(
        s.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_parent_traversal() {
        let temp = std::env::temp_dir().join(format!("forge-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp).unwrap();
        let workspace = Workspace::new(&temp).unwrap();
        assert!(workspace.resolve("../outside").is_err());
        std::fs::remove_dir_all(temp).unwrap();
    }
    #[test]
    fn resolves_workspace_relative_paths() {
        let temp = std::env::temp_dir().join(format!("forge-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp).unwrap();
        let workspace = Workspace::new(&temp).unwrap();
        assert!(
            workspace
                .resolve("src/main.rs")
                .unwrap()
                .starts_with(workspace.root())
        );
        std::fs::remove_dir_all(temp).unwrap();
    }
}

#[cfg(test)]
mod boundary_tests {
    use super::*;
    #[test]
    fn rejects_symlink_escape_when_supported() {
        let base = std::env::temp_dir().join(format!("forge-link-{}", uuid::Uuid::new_v4()));
        let root = base.join("root");
        let outside = base.join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, root.join("escape")).unwrap();
            let ws = Workspace::new(&root).unwrap();
            assert!(ws.resolve("escape/secret.txt").is_err());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::symlink_dir;
            if symlink_dir(&outside, root.join("escape")).is_ok() {
                let ws = Workspace::new(&root).unwrap();
                assert!(ws.resolve("escape/secret.txt").is_err());
            }
        }
        std::fs::remove_dir_all(base).unwrap();
    }
}
fn is_sensitive_env(name: &str) -> bool {
    let key = name.to_ascii_uppercase();
    [
        "API_KEY",
        "ACCESS_KEY",
        "PRIVATE_KEY",
        "SESSION",
        "COOKIE",
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "CREDENTIAL",
        "AUTH",
    ]
    .iter()
    .any(|needle| key.contains(needle))
}
fn redact_secrets(text: String) -> String {
    redact_values(
        text,
        std::env::vars()
            .filter(|(name, _)| is_sensitive_env(name))
            .map(|(_, value)| value),
    )
}
fn redact_values(mut text: String, secrets: impl Iterator<Item = String>) -> String {
    for value in secrets {
        if !value.is_empty() {
            text = text.replace(&value, "[REDACTED]");
        }
    }
    text
}
#[cfg(test)]
mod security_tests {
    use super::*;
    #[test]
    fn filters_secret_environment_names() {
        assert!(is_sensitive_env("OPENAI_API_KEY"));
        assert!(is_sensitive_env("GITHUB_TOKEN"));
        assert!(is_sensitive_env("AWS_ACCESS_KEY_ID"));
        assert!(is_sensitive_env("SSH_PRIVATE_KEY"));
        assert!(is_sensitive_env("CI_PASSWORD"));
        assert!(!is_sensitive_env("PATH"));
        assert!(!is_sensitive_env("RUST_LOG"));
    }
    #[test]
    fn redacts_multiple_secret_values_from_output() {
        let output = redact_values(
            "token=abc password=xyz".into(),
            vec!["abc".into(), "xyz".into()].into_iter(),
        );
        assert_eq!(output, "token=[REDACTED] password=[REDACTED]");
    }
    #[tokio::test]
    async fn subprocess_does_not_inherit_secret_environment_variables() {
        let root = std::env::temp_dir().join(format!("forge-env-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        #[cfg(unix)]
        let (program, args) = (
            "sh",
            vec![
                "-c".into(),
                "test -z \"$FORGE_TEST_SECRET_SENTINEL\"".into(),
            ],
        );
        #[cfg(windows)]
        let (program, args) = (
            "cmd",
            vec![
                "/C".into(),
                "if defined FORGE_TEST_SECRET_SENTINEL exit /b 1".into(),
            ],
        );
        workspace.run_command(program, &args).await.unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn rejects_oversized_write_before_creating_file() {
        let root = std::env::temp_dir().join(format!("forge-size-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let ws = Workspace::new(&root).unwrap();
        let oversized = "x".repeat(2_000_001);
        assert!(ws.write_file("oversized.txt", &oversized).await.is_err());
        assert!(!root.join("oversized.txt").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
