//! SQLite persistence: settings, history, dictionary, snippets and usage.
use anyhow::Result;
use parking_lot::Mutex;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub shortcut: String,
    /// "hold" (push-to-talk) or "toggle"
    pub trigger_mode: String,
    /// BCP-47 code, or "unknown" for auto-detect
    pub language: String,
    pub device: Option<String>,
    pub cleanup_enabled: bool,
    /// neutral | professional | casual
    pub tone: String,
    pub custom_instructions: String,
    pub llm_model: String,
    /// paste | type
    pub insert_method: String,
    /// lower-cased process name (e.g. "slack.exe") -> tone
    pub app_tones: HashMap<String, String>,
    /// Adapt tone and writing conventions to the focused app (chat, email, code...).
    pub use_context: bool,
    /// With text selected, treat the dictation as an editing instruction ("make this shorter").
    pub voice_edit: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            // Ctrl+Option+Space switches input source on macOS.
            shortcut: if cfg!(target_os = "macos") { "Ctrl+Shift+Space" } else { "Ctrl+Alt+Space" }.into(),
            trigger_mode: "hold".into(),
            language: "unknown".into(),
            device: None,
            cleanup_enabled: true,
            tone: "neutral".into(),
            custom_instructions: String::new(),
            llm_model: crate::bedrock::DEFAULT_MODEL.into(),
            insert_method: "paste".into(),
            app_tones: HashMap::new(),
            use_context: true,
            voice_edit: true,
        }
    }
}

#[derive(Serialize, Clone)]
pub struct HistoryItem {
    pub id: i64,
    pub created_at: String,
    pub raw: String,
    pub text: String,
    pub app: String,
    pub language: String,
    pub duration_ms: i64,
    pub cleaned: bool,
}

#[derive(Serialize, Clone)]
pub struct DictEntry {
    pub id: i64,
    pub term: String,
    pub replacement: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct Snippet {
    pub id: i64,
    pub trigger: String,
    pub expansion: String,
}

#[derive(Serialize, Default)]
pub struct Usage {
    pub stt_requests: i64,
    pub stt_audio_seconds: f64,
    pub llm_requests: i64,
    pub llm_prompt_tokens: i64,
    pub llm_completion_tokens: i64,
    pub dictations: i64,
    pub words: i64,
}

pub struct Db(Mutex<Connection>);

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let c = Connection::open(path)?;
        c.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS history(id INTEGER PRIMARY KEY AUTOINCREMENT, created_at TEXT NOT NULL,
               raw TEXT NOT NULL, text TEXT NOT NULL, app TEXT NOT NULL DEFAULT '', language TEXT NOT NULL DEFAULT '',
               duration_ms INTEGER NOT NULL DEFAULT 0, cleaned INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS dictionary(id INTEGER PRIMARY KEY AUTOINCREMENT, term TEXT NOT NULL UNIQUE, replacement TEXT);
             CREATE TABLE IF NOT EXISTS snippets(id INTEGER PRIMARY KEY AUTOINCREMENT, trigger TEXT NOT NULL UNIQUE, expansion TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS usage(id INTEGER PRIMARY KEY AUTOINCREMENT, ts TEXT NOT NULL, kind TEXT NOT NULL,
               audio_s REAL NOT NULL DEFAULT 0, tokens_in INTEGER NOT NULL DEFAULT 0, tokens_out INTEGER NOT NULL DEFAULT 0);",
        )?;
        crate::meeting::store::init(&c)?;
        Ok(Self(Mutex::new(c)))
    }

    pub(crate) fn conn(&self) -> parking_lot::MutexGuard<'_, Connection> {
        self.0.lock()
    }

    pub fn settings(&self) -> Settings {
        let c = self.0.lock();
        c.query_row("SELECT value FROM kv WHERE key='settings'", [], |r| r.get::<_, String>(0))
            .ok()
            .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
            .map(|mut s| {
                // Settings saved before the move to Bedrock still name a Sarvam LLM.
                if s.llm_model.starts_with("sarvam") {
                    s.llm_model = crate::bedrock::DEFAULT_MODEL.into();
                }
                s
            })
            .unwrap_or_default()
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        self.0.lock().execute(
            "INSERT INTO kv(key,value) VALUES('settings',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![serde_json::to_string(s)?],
        )?;
        Ok(())
    }

    pub fn add_history(&self, raw: &str, text: &str, app: &str, lang: &str, dur_ms: i64, cleaned: bool) -> Result<i64> {
        let c = self.0.lock();
        c.execute(
            "INSERT INTO history(created_at,raw,text,app,language,duration_ms,cleaned) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![chrono::Local::now().to_rfc3339(), raw, text, app, lang, dur_ms, cleaned as i32],
        )?;
        Ok(c.last_insert_rowid())
    }

    pub fn history(&self, query: &str, limit: i64) -> Result<Vec<HistoryItem>> {
        let c = self.0.lock();
        let mut st = c.prepare(
            "SELECT id,created_at,raw,text,app,language,duration_ms,cleaned FROM history
             WHERE text LIKE ?1 ESCAPE '\\' OR raw LIKE ?1 ESCAPE '\\' ORDER BY id DESC LIMIT ?2",
        )?;
        let pat = format!("%{}%", query.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let rows = st.query_map(params![pat, limit], |r| {
            Ok(HistoryItem {
                id: r.get(0)?,
                created_at: r.get(1)?,
                raw: r.get(2)?,
                text: r.get(3)?,
                app: r.get(4)?,
                language: r.get(5)?,
                duration_ms: r.get(6)?,
                cleaned: r.get::<_, i32>(7)? != 0,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn update_history(&self, id: i64, text: &str) -> Result<()> {
        self.0.lock().execute("UPDATE history SET text=?1 WHERE id=?2", params![text, id])?;
        Ok(())
    }
    pub fn delete_history(&self, id: i64) -> Result<()> {
        self.0.lock().execute("DELETE FROM history WHERE id=?1", params![id])?;
        Ok(())
    }
    pub fn clear_history(&self) -> Result<()> {
        self.0.lock().execute("DELETE FROM history", [])?;
        Ok(())
    }

    pub fn dict(&self) -> Result<Vec<DictEntry>> {
        let c = self.0.lock();
        let mut st = c.prepare("SELECT id,term,replacement FROM dictionary ORDER BY term COLLATE NOCASE")?;
        let r = st.query_map([], |r| Ok(DictEntry { id: r.get(0)?, term: r.get(1)?, replacement: r.get(2)? }))?;
        Ok(r.collect::<std::result::Result<_, _>>()?)
    }
    pub fn add_dict(&self, term: &str, replacement: Option<&str>) -> Result<()> {
        self.0.lock().execute(
            "INSERT INTO dictionary(term,replacement) VALUES(?1,?2) ON CONFLICT(term) DO UPDATE SET replacement=excluded.replacement",
            params![term, replacement],
        )?;
        Ok(())
    }
    pub fn delete_dict(&self, id: i64) -> Result<()> {
        self.0.lock().execute("DELETE FROM dictionary WHERE id=?1", params![id])?;
        Ok(())
    }

    pub fn snippets(&self) -> Result<Vec<Snippet>> {
        let c = self.0.lock();
        let mut st = c.prepare("SELECT id,trigger,expansion FROM snippets ORDER BY trigger COLLATE NOCASE")?;
        let r = st.query_map([], |r| Ok(Snippet { id: r.get(0)?, trigger: r.get(1)?, expansion: r.get(2)? }))?;
        Ok(r.collect::<std::result::Result<_, _>>()?)
    }
    pub fn add_snippet(&self, trigger: &str, expansion: &str) -> Result<()> {
        self.0.lock().execute(
            "INSERT INTO snippets(trigger,expansion) VALUES(?1,?2) ON CONFLICT(trigger) DO UPDATE SET expansion=excluded.expansion",
            params![trigger, expansion],
        )?;
        Ok(())
    }
    pub fn delete_snippet(&self, id: i64) -> Result<()> {
        self.0.lock().execute("DELETE FROM snippets WHERE id=?1", params![id])?;
        Ok(())
    }

    pub fn log_usage(&self, kind: &str, audio_s: f64, tin: i64, tout: i64) {
        // Usage tracking is best-effort; a failed insert must not fail a dictation.
        let _ = self.0.lock().execute(
            "INSERT INTO usage(ts,kind,audio_s,tokens_in,tokens_out) VALUES(?1,?2,?3,?4,?5)",
            params![chrono::Local::now().to_rfc3339(), kind, audio_s, tin, tout],
        );
    }

    pub fn usage(&self) -> Result<Usage> {
        let c = self.0.lock();
        let mut u = Usage::default();
        c.query_row("SELECT COUNT(*),COALESCE(SUM(audio_s),0) FROM usage WHERE kind='stt'", [], |r| {
            u.stt_requests = r.get(0)?;
            u.stt_audio_seconds = r.get(1)?;
            Ok(())
        })?;
        c.query_row(
            "SELECT COUNT(*),COALESCE(SUM(tokens_in),0),COALESCE(SUM(tokens_out),0) FROM usage WHERE kind='llm'",
            [],
            |r| {
                u.llm_requests = r.get(0)?;
                u.llm_prompt_tokens = r.get(1)?;
                u.llm_completion_tokens = r.get(2)?;
                Ok(())
            },
        )?;
        c.query_row(
            "SELECT COUNT(*),COALESCE(SUM(LENGTH(text)-LENGTH(REPLACE(text,' ',''))+1),0) FROM history",
            [],
            |r| {
                u.dictations = r.get(0)?;
                u.words = r.get(1)?;
                Ok(())
            },
        )?;
        Ok(u)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Db {
        let p = std::env::temp_dir().join(format!("voxflow-test-{}.db", rand_id()));
        Db::open(&p).unwrap()
    }
    fn rand_id() -> u128 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    }

    #[test]
    fn settings_roundtrip_and_defaults() {
        let db = mem();
        assert_eq!(db.settings().shortcut, if cfg!(target_os = "macos") { "Ctrl+Shift+Space" } else { "Ctrl+Alt+Space" });
        let mut s = db.settings();
        s.tone = "casual".into();
        db.save_settings(&s).unwrap();
        assert_eq!(db.settings().tone, "casual");
        assert!(db.settings().use_context);
    }

    #[test]
    fn history_search_edit_delete() {
        let db = mem();
        let id = db.add_history("um hello 100% world", "Hello 100% world.", "code.exe", "en-IN", 900, true).unwrap();
        db.add_history("other", "Other.", "", "", 1, false).unwrap();
        assert_eq!(db.history("100%", 10).unwrap().len(), 1, "% must be escaped, not a wildcard");
        db.update_history(id, "Edited").unwrap();
        assert_eq!(db.history("edited", 10).unwrap()[0].text, "Edited");
        db.delete_history(id).unwrap();
        assert_eq!(db.history("", 10).unwrap().len(), 1);
        db.clear_history().unwrap();
        assert!(db.history("", 10).unwrap().is_empty());
    }

    #[test]
    fn dictionary_upsert() {
        let db = mem();
        db.add_dict("Sarvam", None).unwrap();
        db.add_dict("Sarvam", Some("Sarvam AI")).unwrap();
        let d = db.dict().unwrap();
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].replacement.as_deref(), Some("Sarvam AI"));
    }
}
