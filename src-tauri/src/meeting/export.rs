//! Meeting export as Markdown (report, notes, transcript) or plain-text transcript.
use super::ai::{clock, speaker_name, transcript_text, Report};
use super::store::{ActionItem, Meeting, Note, Segment, Speaker};

pub fn markdown(m: &Meeting, segments: &[Segment], speakers: &[Speaker], notes: &[Note], actions: &[ActionItem]) -> String {
    let mut out = format!("# {}\n\n{} · {} · {} participant(s)\n", m.title, m.started_at.get(..16).unwrap_or(&m.started_at).replace('T', " "), clock(m.duration_ms), m.participants);
    let report: Option<Report> = m.report.as_deref().and_then(|r| serde_json::from_str(r).ok());
    let at = |a: &Option<String>| a.as_ref().map(|a| format!(" [{a}]")).unwrap_or_default();
    if let Some(r) = &report {
        out.push_str(&format!("\n## Executive summary\n\n{}\n", r.summary));
        if !r.topics.is_empty() {
            out.push_str("\n## Key discussion points\n");
            for t in &r.topics {
                out.push_str(&format!("\n### {}\n\n", t.heading));
                t.points.iter().for_each(|p| out.push_str(&format!("- {p}\n")));
            }
        }
        for (heading, points) in [("Decisions", &r.decisions), ("Open questions", &r.open_questions)] {
            if !points.is_empty() {
                out.push_str(&format!("\n## {heading}\n\n"));
                points.iter().for_each(|p| out.push_str(&format!("- {}{}\n", p.text, at(&p.at))));
            }
        }
    }
    if !actions.is_empty() {
        out.push_str("\n## Action items\n\n");
        for a in actions {
            let who = a.assignee.as_deref().map(|x| format!(" — {x}")).unwrap_or_default();
            let due = a.deadline.as_deref().map(|x| format!(" (due {x})")).unwrap_or_default();
            out.push_str(&format!("- [{}] {}{who}{due}\n", if a.done { "x" } else { " " }, a.description));
        }
    }
    if let Some(r) = report.filter(|r| !r.follow_ups.is_empty()) {
        out.push_str("\n## Follow-ups\n");
        r.follow_ups.iter().for_each(|f| out.push_str(&format!("\n### {}\n\n{}\n", f.subject, f.body)));
    }
    if !notes.is_empty() {
        out.push_str("\n## Notes\n\n");
        notes.iter().for_each(|n| out.push_str(&format!("- [{}] {}\n", clock(n.ts_ms), n.content)));
    }
    out.push_str("\n## Transcript\n\n");
    for s in segments {
        out.push_str(&format!("**{}** [{}]: {}\n\n", speaker_name(speakers, &s.speaker_id), clock(s.start_ms), s.text));
    }
    out
}

pub fn text(segments: &[Segment], speakers: &[Speaker]) -> String {
    transcript_text(segments, speakers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_has_report_actions_notes_and_transcript() {
        let meeting = Meeting { id: 1, title: "Sync".into(), started_at: "2026-12-30T10:00:00+05:30".into(), ended_at: None, duration_ms: 65_000, status: "completed".into(), language: "en-IN".into(), audio_path: None, report: Some(r#"{"summary":"We agreed.","decisions":[{"text":"Ship","at":"00:05"}]}"#.into()), participants: 1 };
        let speakers = [Speaker { speaker_id: "mic-0".into(), name: "Ayantik".into() }];
        let segments = [Segment { id: 1, meeting_id: 1, speaker_id: "mic-0".into(), start_ms: 5000, end_ms: 6000, text: "Ship it".into(), confidence: None, highlighted: false }];
        let notes = [Note { id: 1, content: "ask legal".into(), ts_ms: 7000, kind: "note".into(), created_at: String::new(), updated_at: String::new() }];
        let actions = [ActionItem { id: 1, description: "Send deck".into(), assignee: Some("Ayantik".into()), deadline: Some("Friday".into()), source_ms: None, done: true }];
        let md = markdown(&meeting, &segments, &speakers, &notes, &actions);
        for part in ["# Sync", "01:05", "We agreed.", "- Ship [00:05]", "- [x] Send deck — Ayantik (due Friday)", "- [00:07] ask legal", "**Ayantik** [00:05]: Ship it"] {
            assert!(md.contains(part), "missing {part}\n{md}");
        }
    }
}
