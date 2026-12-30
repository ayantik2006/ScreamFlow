//! Meeting persistence, in the app's existing SQLite database.
use crate::db::Db;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

/// Full-text rows use `rowid = id * KINDS + kind`, so a trigger can replace exactly its own row.
pub fn init(c: &Connection) -> Result<()> {
    c.execute_batch(
        "PRAGMA foreign_keys=ON;
         CREATE TABLE IF NOT EXISTS meetings(id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL,
           started_at TEXT NOT NULL, ended_at TEXT, duration_ms INTEGER NOT NULL DEFAULT 0, status TEXT NOT NULL,
           language TEXT NOT NULL, audio_path TEXT, report TEXT, report_text TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS segments(id INTEGER PRIMARY KEY AUTOINCREMENT,
           meeting_id INTEGER NOT NULL REFERENCES meetings(id) ON DELETE CASCADE, speaker_id TEXT NOT NULL,
           start_ms INTEGER NOT NULL, end_ms INTEGER NOT NULL, text TEXT NOT NULL, confidence REAL,
           highlighted INTEGER NOT NULL DEFAULT 0);
         CREATE INDEX IF NOT EXISTS segments_meeting ON segments(meeting_id, start_ms);
         CREATE TABLE IF NOT EXISTS speakers(id INTEGER PRIMARY KEY AUTOINCREMENT,
           meeting_id INTEGER NOT NULL REFERENCES meetings(id) ON DELETE CASCADE, speaker_id TEXT NOT NULL,
           name TEXT NOT NULL, UNIQUE(meeting_id, speaker_id));
         CREATE TABLE IF NOT EXISTS meeting_notes(id INTEGER PRIMARY KEY AUTOINCREMENT,
           meeting_id INTEGER NOT NULL REFERENCES meetings(id) ON DELETE CASCADE, content TEXT NOT NULL,
           ts_ms INTEGER NOT NULL, kind TEXT NOT NULL DEFAULT 'note', created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS action_items(id INTEGER PRIMARY KEY AUTOINCREMENT,
           meeting_id INTEGER NOT NULL REFERENCES meetings(id) ON DELETE CASCADE, description TEXT NOT NULL,
           assignee TEXT, deadline TEXT, source_ms INTEGER, done INTEGER NOT NULL DEFAULT 0);
         CREATE TABLE IF NOT EXISTS meeting_chat(id INTEGER PRIMARY KEY AUTOINCREMENT,
           meeting_id INTEGER NOT NULL REFERENCES meetings(id) ON DELETE CASCADE, role TEXT NOT NULL,
           content TEXT NOT NULL, created_at TEXT NOT NULL);
         CREATE VIRTUAL TABLE IF NOT EXISTS meeting_fts USING fts5(text, meeting_id UNINDEXED, kind UNINDEXED,
           ts_ms UNINDEXED, tokenize=\"unicode61 remove_diacritics 2 categories 'L* M* N* Co'\");",
    )?;
    // (table, kind, meeting id, text, timestamp)
    for (table, kind, meeting, text, ts) in [
        ("meetings", 0, "id", "title || ' ' || report_text", "NULL"),
        ("segments", 1, "meeting_id", "text", "start_ms"),
        ("meeting_notes", 2, "meeting_id", "content", "ts_ms"),
        ("action_items", 3, "meeting_id", "description || ' ' || COALESCE(assignee,'') || ' ' || COALESCE(deadline,'')", "source_ms"),
        ("speakers", 4, "meeting_id", "name", "NULL"),
    ] {
        let new = |col: &str| col.split(" || ").map(|p| p.replace("title", "new.title").replace("report_text", "new.report_text")).collect::<Vec<_>>().join(" || ");
        let value = match table {
            "meetings" => new(text),
            "segments" => "new.text".into(),
            "meeting_notes" => "new.content".into(),
            "action_items" => "new.description || ' ' || COALESCE(new.assignee,'') || ' ' || COALESCE(new.deadline,'')".into(),
            _ => "new.name".into(),
        };
        let ts = if ts == "NULL" { ts.to_string() } else { format!("new.{ts}") };
        let insert = format!("INSERT INTO meeting_fts(rowid,text,meeting_id,kind,ts_ms) VALUES(new.id*8+{kind}, {value}, new.{meeting}, {kind}, {ts});");
        let delete = format!("DELETE FROM meeting_fts WHERE rowid = old.id*8+{kind};");
        c.execute_batch(&format!(
            "CREATE TRIGGER IF NOT EXISTS {table}_fts_i AFTER INSERT ON {table} BEGIN {insert} END;
             CREATE TRIGGER IF NOT EXISTS {table}_fts_u AFTER UPDATE ON {table} BEGIN {delete} {insert} END;
             CREATE TRIGGER IF NOT EXISTS {table}_fts_d AFTER DELETE ON {table} BEGIN {delete} END;"
        ))?;
    }
    Ok(())
}

#[derive(Serialize, Clone, Debug)]
pub struct Meeting {
    pub id: i64,
    pub title: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub duration_ms: i64,
    /// recording | completed | interrupted
    pub status: String,
    pub language: String,
    pub audio_path: Option<String>,
    /// The AI report as JSON.
    pub report: Option<String>,
    pub participants: i64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Segment {
    pub id: i64,
    pub meeting_id: i64,
    pub speaker_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub confidence: Option<f64>,
    pub highlighted: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct Speaker {
    pub speaker_id: String,
    pub name: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Note {
    pub id: i64,
    pub content: String,
    pub ts_ms: i64,
    /// note | bookmark
    pub kind: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct ActionItem {
    pub id: i64,
    pub description: String,
    pub assignee: Option<String>,
    pub deadline: Option<String>,
    pub source_ms: Option<i64>,
    pub done: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct ChatMessage {
    /// user | assistant
    pub role: String,
    pub content: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct SearchHit {
    pub meeting_id: i64,
    pub title: String,
    pub started_at: String,
    /// title | transcript | note | action | speaker
    pub kind: &'static str,
    pub ts_ms: Option<i64>,
    pub snippet: String,
}

const MEETING_COLS: &str = "m.id,m.title,m.started_at,m.ended_at,m.duration_ms,m.status,m.language,m.audio_path,m.report,
    (SELECT COUNT(DISTINCT speaker_id) FROM segments s WHERE s.meeting_id=m.id)";

fn meeting_row(r: &Row) -> rusqlite::Result<Meeting> {
    Ok(Meeting {
        id: r.get(0)?,
        title: r.get(1)?,
        started_at: r.get(2)?,
        ended_at: r.get(3)?,
        duration_ms: r.get(4)?,
        status: r.get(5)?,
        language: r.get(6)?,
        audio_path: r.get(7)?,
        report: r.get(8)?,
        participants: r.get(9)?,
    })
}

fn segment_row(r: &Row) -> rusqlite::Result<Segment> {
    Ok(Segment {
        id: r.get(0)?,
        meeting_id: r.get(1)?,
        speaker_id: r.get(2)?,
        start_ms: r.get(3)?,
        end_ms: r.get(4)?,
        text: r.get(5)?,
        confidence: r.get(6)?,
        highlighted: r.get::<_, i64>(7)? != 0,
    })
}

const SEGMENT_COLS: &str = "id,meeting_id,speaker_id,start_ms,end_ms,text,confidence,highlighted";

fn now() -> String {
    chrono::Local::now().to_rfc3339()
}

/// Turns free text into an FTS5 query: every word must match, as a prefix, and nothing is syntax.
pub fn fts_query(q: &str) -> String {
    q.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).map(|w| format!("\"{}\"*", w.replace('"', "\"\""))).collect::<Vec<_>>().join(" ")
}

impl Db {
    pub fn create_meeting(&self, title: &str, language: &str) -> Result<i64> {
        let c = self.conn();
        c.execute(
            "INSERT INTO meetings(title,started_at,status,language,created_at) VALUES(?1,?2,'recording',?3,?2)",
            params![title, now(), language],
        )?;
        Ok(c.last_insert_rowid())
    }

    pub fn set_audio_path(&self, id: i64, path: &str) -> Result<()> {
        self.conn().execute("UPDATE meetings SET audio_path=?2 WHERE id=?1", params![id, path])?;
        Ok(())
    }

    pub fn set_duration(&self, id: i64, duration_ms: i64) -> Result<()> {
        self.conn().execute("UPDATE meetings SET duration_ms=?2 WHERE id=?1", params![id, duration_ms])?;
        Ok(())
    }

    pub fn finish_meeting(&self, id: i64, duration_ms: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE meetings SET status='completed', ended_at=?2, duration_ms=?3 WHERE id=?1",
            params![id, now(), duration_ms],
        )?;
        Ok(())
    }

    /// Meetings still marked as recording at startup were cut off by a crash or shutdown.
    pub fn recover_meetings(&self) -> Result<usize> {
        Ok(self.conn().execute(
            "UPDATE meetings SET status='interrupted',
               duration_ms=MAX(duration_ms, COALESCE((SELECT MAX(end_ms) FROM segments s WHERE s.meeting_id=meetings.id),0))
             WHERE status='recording'",
            [],
        )?)
    }

    pub fn meetings(&self) -> Result<Vec<Meeting>> {
        let c = self.conn();
        let mut st = c.prepare(&format!("SELECT {MEETING_COLS} FROM meetings m ORDER BY m.id DESC"))?;
        let rows = st.query_map([], meeting_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn meeting(&self, id: i64) -> Result<Meeting> {
        let c = self.conn();
        c.query_row(&format!("SELECT {MEETING_COLS} FROM meetings m WHERE m.id=?1"), [id], meeting_row)
            .optional()?
            .ok_or_else(|| anyhow::anyhow!("That meeting no longer exists."))
    }

    pub fn rename_meeting(&self, id: i64, title: &str) -> Result<()> {
        self.conn().execute("UPDATE meetings SET title=?2 WHERE id=?1", params![id, title])?;
        Ok(())
    }

    pub fn delete_meeting(&self, id: i64) -> Result<()> {
        self.conn().execute("DELETE FROM meetings WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn add_segment(&self, meeting_id: i64, speaker_id: &str, start_ms: i64, end_ms: i64, text: &str, confidence: Option<f64>) -> Result<Segment> {
        let c = self.conn();
        // Every new voice gets a neutral "Speaker N" until the user names it.
        c.execute(
            "INSERT OR IGNORE INTO speakers(meeting_id,speaker_id,name)
             VALUES(?1,?2,'Speaker ' || (1 + (SELECT COUNT(*) FROM speakers WHERE meeting_id=?1)))",
            params![meeting_id, speaker_id],
        )?;
        c.execute(
            "INSERT INTO segments(meeting_id,speaker_id,start_ms,end_ms,text,confidence) VALUES(?1,?2,?3,?4,?5,?6)",
            params![meeting_id, speaker_id, start_ms, end_ms, text, confidence],
        )?;
        Ok(Segment { id: c.last_insert_rowid(), meeting_id, speaker_id: speaker_id.into(), start_ms, end_ms, text: text.into(), confidence, highlighted: false })
    }

    pub fn segments(&self, meeting_id: i64) -> Result<Vec<Segment>> {
        let c = self.conn();
        let mut st = c.prepare(&format!("SELECT {SEGMENT_COLS} FROM segments WHERE meeting_id=?1 ORDER BY start_ms,id"))?;
        let rows = st.query_map([meeting_id], segment_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Segments from one audio source ("mic" or "system") that overlap a time range.
    pub fn overlapping(&self, meeting_id: i64, source: &str, start_ms: i64, end_ms: i64) -> Result<Vec<Segment>> {
        let c = self.conn();
        let mut st = c.prepare(&format!(
            "SELECT {SEGMENT_COLS} FROM segments WHERE meeting_id=?1 AND speaker_id LIKE ?2 || '-%' AND start_ms < ?4 AND end_ms > ?3 ORDER BY start_ms"
        ))?;
        let rows = st.query_map(params![meeting_id, source, start_ms, end_ms], segment_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn delete_segment(&self, id: i64) -> Result<()> {
        let c = self.conn();
        c.execute("DELETE FROM segments WHERE id=?1", [id])?;
        // A speaker whose every line was an echo should not stay listed.
        c.execute("DELETE FROM speakers WHERE NOT EXISTS (SELECT 1 FROM segments s WHERE s.meeting_id=speakers.meeting_id AND s.speaker_id=speakers.speaker_id)", [])?;
        Ok(())
    }

    pub fn set_highlight(&self, segment_id: i64, on: bool) -> Result<()> {
        self.conn().execute("UPDATE segments SET highlighted=?2 WHERE id=?1", params![segment_id, on as i64])?;
        Ok(())
    }

    pub fn speakers(&self, meeting_id: i64) -> Result<Vec<Speaker>> {
        let c = self.conn();
        let mut st = c.prepare("SELECT speaker_id,name FROM speakers WHERE meeting_id=?1 ORDER BY id")?;
        let rows = st.query_map([meeting_id], |r| Ok(Speaker { speaker_id: r.get(0)?, name: r.get(1)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn rename_speaker(&self, meeting_id: i64, speaker_id: &str, name: &str) -> Result<()> {
        self.conn().execute("UPDATE speakers SET name=?3 WHERE meeting_id=?1 AND speaker_id=?2", params![meeting_id, speaker_id, name])?;
        Ok(())
    }

    pub fn notes(&self, meeting_id: i64) -> Result<Vec<Note>> {
        let c = self.conn();
        let mut st = c.prepare("SELECT id,content,ts_ms,kind,created_at,updated_at FROM meeting_notes WHERE meeting_id=?1 ORDER BY ts_ms,id")?;
        let rows = st.query_map([meeting_id], |r| {
            Ok(Note { id: r.get(0)?, content: r.get(1)?, ts_ms: r.get(2)?, kind: r.get(3)?, created_at: r.get(4)?, updated_at: r.get(5)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Creates a note (`id` None) or updates its text. Returns the note id.
    pub fn save_note(&self, meeting_id: i64, id: Option<i64>, content: &str, ts_ms: i64, kind: &str) -> Result<i64> {
        let c = self.conn();
        match id {
            Some(id) => {
                c.execute("UPDATE meeting_notes SET content=?3, updated_at=?4 WHERE id=?1 AND meeting_id=?2", params![id, meeting_id, content, now()])?;
                Ok(id)
            }
            None => {
                c.execute(
                    "INSERT INTO meeting_notes(meeting_id,content,ts_ms,kind,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?5)",
                    params![meeting_id, content, ts_ms, kind, now()],
                )?;
                Ok(c.last_insert_rowid())
            }
        }
    }

    pub fn delete_note(&self, id: i64) -> Result<()> {
        self.conn().execute("DELETE FROM meeting_notes WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn actions(&self, meeting_id: i64) -> Result<Vec<ActionItem>> {
        let c = self.conn();
        let mut st = c.prepare("SELECT id,description,assignee,deadline,source_ms,done FROM action_items WHERE meeting_id=?1 ORDER BY id")?;
        let rows = st.query_map([meeting_id], |r| {
            Ok(ActionItem { id: r.get(0)?, description: r.get(1)?, assignee: r.get(2)?, deadline: r.get(3)?, source_ms: r.get(4)?, done: r.get::<_, i64>(5)? != 0 })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_action_done(&self, id: i64, done: bool) -> Result<()> {
        self.conn().execute("UPDATE action_items SET done=?2 WHERE id=?1", params![id, done as i64])?;
        Ok(())
    }

    /// Stores a generated report and its action items in one transaction. Items already ticked off
    /// stay ticked when the report is regenerated.
    pub fn save_report(&self, meeting_id: i64, title: Option<&str>, report: &str, search_text: &str, actions: &[ActionItem]) -> Result<()> {
        let done: Vec<String> = self.actions(meeting_id)?.into_iter().filter(|a| a.done).map(|a| a.description.to_lowercase()).collect();
        let mut c = self.conn();
        let tx = c.transaction()?;
        tx.execute("UPDATE meetings SET report=?2, report_text=?3, title=COALESCE(?4,title) WHERE id=?1", params![meeting_id, report, search_text, title])?;
        tx.execute("DELETE FROM action_items WHERE meeting_id=?1", [meeting_id])?;
        for a in actions {
            tx.execute(
                "INSERT INTO action_items(meeting_id,description,assignee,deadline,source_ms,done) VALUES(?1,?2,?3,?4,?5,?6)",
                params![meeting_id, a.description, a.assignee, a.deadline, a.source_ms, done.contains(&a.description.to_lowercase()) as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn chat_history(&self, meeting_id: i64) -> Result<Vec<ChatMessage>> {
        let c = self.conn();
        let mut st = c.prepare("SELECT role,content FROM meeting_chat WHERE meeting_id=?1 ORDER BY id")?;
        let rows = st.query_map([meeting_id], |r| Ok(ChatMessage { role: r.get(0)?, content: r.get(1)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_chat(&self, meeting_id: i64, question: &str, answer: &str) -> Result<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        for (role, content) in [("user", question), ("assistant", answer)] {
            tx.execute("INSERT INTO meeting_chat(meeting_id,role,content,created_at) VALUES(?1,?2,?3,?4)", params![meeting_id, role, content, now()])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn search_meetings(&self, query: &str) -> Result<Vec<SearchHit>> {
        let q = fts_query(query);
        if q.is_empty() {
            return Ok(vec![]);
        }
        let c = self.conn();
        let mut st = c.prepare(
            "SELECT f.meeting_id, m.title, m.started_at, f.kind, f.ts_ms, snippet(meeting_fts, 0, '', '', '…', 14)
             FROM meeting_fts f JOIN meetings m ON m.id = f.meeting_id
             WHERE meeting_fts MATCH ?1 ORDER BY f.meeting_id DESC, f.kind, f.ts_ms LIMIT 200",
        )?;
        let rows = st.query_map([q], |r| {
            let kind = match r.get::<_, i64>(3)? {
                0 => "title",
                1 => "transcript",
                2 => "note",
                3 => "action",
                _ => "speaker",
            };
            Ok(SearchHit { meeting_id: r.get(0)?, title: r.get(1)?, started_at: r.get(2)?, kind, ts_ms: r.get(4)?, snippet: r.get(5)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(name: &str) -> Db {
        let p = std::env::temp_dir().join(format!("voxflow-meet-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap()
    }

    #[test]
    fn segments_speakers_and_cascade_delete() {
        let db = db("cascade");
        let m = db.create_meeting("Launch sync", "unknown").unwrap();
        db.add_segment(m, "mic-0", 0, 1000, "We ship the product on Friday", Some(0.9)).unwrap();
        db.add_segment(m, "system-0", 1000, 2000, "कल बैठक है", None).unwrap();
        db.add_segment(m, "mic-0", 2000, 3000, "Budget approved", None).unwrap();
        assert_eq!(db.speakers(m).unwrap().iter().map(|s| s.name.clone()).collect::<Vec<_>>(), ["Speaker 1", "Speaker 2"]);
        assert_eq!(db.meeting(m).unwrap().participants, 2);
        db.rename_speaker(m, "mic-0", "Ayantik").unwrap();

        for (q, kind) in [("launch", "title"), ("prod fri", "transcript"), ("कल बैठक", "transcript"), ("ayantik", "speaker")] {
            let hits = db.search_meetings(q).unwrap();
            assert!(hits.iter().any(|h| h.kind == kind), "{q}: {hits:?}");
        }
        assert!(db.search_meetings("\"unbalanced AND (").is_ok(), "user text is never query syntax");

        db.delete_meeting(m).unwrap();
        assert!(db.segments(m).unwrap().is_empty());
        assert!(db.search_meetings("budget").unwrap().is_empty(), "search index follows the delete");
    }

    #[test]
    fn notes_report_and_done_state_survive_regeneration() {
        let db = db("report");
        let m = db.create_meeting("Weekly", "unknown").unwrap();
        let n = db.save_note(m, None, "check pricing", 500, "note").unwrap();
        db.save_note(m, Some(n), "check enterprise pricing", 999, "note").unwrap();
        let notes = db.notes(m).unwrap();
        assert_eq!((notes.len(), notes[0].ts_ms, notes[0].content.as_str()), (1, 500, "check enterprise pricing"));
        assert_eq!(db.search_meetings("enterprise").unwrap()[0].kind, "note");

        let item = ActionItem { id: 0, description: "Send deck".into(), assignee: Some("Priya".into()), deadline: None, source_ms: Some(10), done: false };
        db.save_report(m, Some("Pricing review"), "{}", "decided on tiered plans", std::slice::from_ref(&item)).unwrap();
        db.set_action_done(db.actions(m).unwrap()[0].id, true).unwrap();
        db.save_report(m, None, "{}", "decided on tiered plans", &[item]).unwrap();
        assert!(db.actions(m).unwrap()[0].done);
        assert_eq!(db.meeting(m).unwrap().title, "Pricing review");
        assert!(!db.search_meetings("tiered").unwrap().is_empty());
        assert!(!db.search_meetings("priya deck").unwrap().is_empty());
    }

    #[test]
    fn interrupted_recordings_are_recovered() {
        let db = db("recover");
        let m = db.create_meeting("Crashed", "unknown").unwrap();
        db.add_segment(m, "mic-0", 0, 65_000, "hello", None).unwrap();
        assert_eq!(db.recover_meetings().unwrap(), 1);
        let meeting = db.meeting(m).unwrap();
        assert_eq!((meeting.status.as_str(), meeting.duration_ms), ("interrupted", 65_000));
    }
}
