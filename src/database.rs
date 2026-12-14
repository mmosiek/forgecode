use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use serde_json::Value;
use std::path::Path;
pub struct History(Connection);
impl History {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let db = Connection::open(path)?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; CREATE TABLE IF NOT EXISTS conversations(id TEXT PRIMARY KEY,title TEXT NOT NULL,updated INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS messages(id INTEGER PRIMARY KEY,conversation TEXT NOT NULL REFERENCES conversations(id),payload TEXT NOT NULL,created INTEGER NOT NULL);")?;
        Ok(Self(db))
    }
    pub fn conversation(&self, title: &str) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        self.0.execute(
            "INSERT INTO conversations VALUES (?1,?2,unixepoch())",
            params![id, title],
        )?;
        Ok(id)
    }
    pub fn add(&self, id: &str, message: &Value) -> Result<()> {
        self.0
            .execute(
                "INSERT INTO messages(conversation,payload,created) VALUES (?1,?2,unixepoch())",
                params![id, message.to_string()],
            )
            .context("could not persist message")?;
        Ok(())
    }
}
