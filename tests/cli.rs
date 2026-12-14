use std::{path::PathBuf, process::Command};
fn forge() -> Command {
    Command::new(env!("CARGO_BIN_EXE_forge"))
}
#[test]
fn version_command_succeeds() {
    let out = forge().arg("version").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("ForgeCode"));
}
#[test]
fn workspace_command_resolves_existing_directory() {
    let root = std::env::temp_dir().join(format!("forge-cli-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let out = forge().arg("workspace").arg(&root).output().unwrap();
    assert!(out.status.success());
    let actual = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    assert_eq!(actual, root.canonicalize().unwrap());
    std::fs::remove_dir_all(root).unwrap();
}
