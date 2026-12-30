import React, { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { clock, meetings, parseClock, Live, Note, Segment, Speaker } from "./api";

export type Toast = (text: string, error?: boolean) => void;
export const errText = (e: unknown) => (typeof e === "string" ? e : (e as Error)?.message ?? String(e));
/** The dialog plugin turns `confirm` into a promise, so it must always be awaited. */
export const sure = async (message: string) => Boolean(await window.confirm(message));

/** Subscribes to a backend event for the life of the component. */
export function useEvent<T>(name: string, handler: (payload: T) => void) {
  const ref = useRef(handler);
  ref.current = handler;
  useEffect(() => {
    const un = listen<T>(name, (e) => ref.current(e.payload));
    return () => { un.then((f) => f()); };
  }, [name]);
}

/** The recording in progress, if any. Polled only while one exists, for the timer. */
export function useLive(): Live | null {
  const [live, setLive] = useState<Live | null>(null);
  const refresh = useCallback(() => { meetings.active().then(setLive, () => {}); }, []);
  useEffect(refresh, [refresh]);
  useEvent("meetings-changed", refresh);
  const recording = live !== null;
  useEffect(() => {
    if (!recording) return;
    const t = window.setInterval(refresh, 500);
    return () => window.clearInterval(t);
  }, [recording, refresh]);
  return live;
}

const colour = (speakerId: string, speakers: Speaker[]) => `c${Math.max(0, speakers.findIndex((s) => s.speaker_id === speakerId)) % 6}`;

function SpeakerName({ meetingId, speaker, className, onRenamed, toast }: { meetingId: number; speaker: Speaker; className: string; onRenamed: () => void; toast: Toast }) {
  const [draft, setDraft] = useState<string | null>(null);
  const save = async () => {
    const name = draft?.trim();
    setDraft(null);
    if (!name || name === speaker.name) return;
    try { await meetings.renameSpeaker(meetingId, speaker.speaker_id, name); onRenamed(); } catch (e) { toast(errText(e), true); }
  };
  const source = speaker.speaker_id.startsWith("mic") ? "Heard on your microphone" : "Heard in system audio";
  return draft === null ? (
    <button className={`who ${className}`} title={`${source}. Click to rename.`} onClick={() => setDraft(speaker.name)}>{speaker.name}</button>
  ) : (
    <input className="input who-edit" autoFocus maxLength={60} value={draft} aria-label="Speaker name"
      onChange={(e) => setDraft(e.target.value)} onBlur={save}
      onKeyDown={(e) => { if (e.key === "Enter") save(); if (e.key === "Escape") setDraft(null); }} />
  );
}

export function Speakers({ meetingId, speakers, onRenamed, toast }: { meetingId: number; speakers: Speaker[]; onRenamed: () => void; toast: Toast }) {
  if (!speakers.length) return <p className="muted small">No voices identified yet.</p>;
  return (
    <div className="speakers">
      {speakers.map((s) => <SpeakerName key={s.speaker_id} meetingId={meetingId} speaker={s} className={colour(s.speaker_id, speakers)} onRenamed={onRenamed} toast={toast} />)}
    </div>
  );
}

const marked = (text: string, query: string) => {
  if (!query) return text;
  const parts = text.split(new RegExp(`(${query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")})`, "gi"));
  return parts.map((p, i) => (i % 2 ? <mark key={i}>{p}</mark> : p));
};

type TranscriptProps = {
  meetingId: number; segments: Segment[]; speakers: Speaker[]; query?: string;
  /** Timestamp to scroll to; `nonce` makes a repeat click scroll again. */
  focus?: { ms: number; nonce: number } | null;
  onTime?: (ms: number) => void; onBookmark: (s: Segment) => void; onChanged: () => void; toast: Toast;
};

export function Transcript({ meetingId, segments, speakers, query = "", focus, onTime, onBookmark, onChanged, toast }: TranscriptProps) {
  const rows = useRef(new Map<number, HTMLLIElement>());
  const [flash, setFlash] = useState<number | null>(null);
  const shown = query ? segments.filter((s) => s.text.toLowerCase().includes(query.toLowerCase())) : segments;

  useEffect(() => {
    if (!focus) return;
    // Cited times are whole seconds: take the last line starting at or before the end of that second.
    const hit = [...segments].reverse().find((s) => s.start_ms < focus.ms + 1000) ?? segments[0];
    if (!hit) return;
    rows.current.get(hit.id)?.scrollIntoView({ block: "center" });
    setFlash(hit.id);
    const t = window.setTimeout(() => setFlash(null), 1800);
    return () => window.clearTimeout(t);
  }, [focus, segments.length > 0]);

  const toggle = async (s: Segment) => {
    try { await meetings.highlight(s.id, !s.highlighted); onChanged(); } catch (e) { toast(errText(e), true); }
  };

  return (
    <ul className="transcript">
      {shown.map((s) => {
        const speaker = speakers.find((p) => p.speaker_id === s.speaker_id) ?? { speaker_id: s.speaker_id, name: "Speaker" };
        return (
          <li key={s.id} ref={(el) => { if (el) rows.current.set(s.id, el); else rows.current.delete(s.id); }} className={`${s.highlighted ? "lit" : ""} ${flash === s.id ? "flash" : ""}`}>
            <div className="line-head">
              <SpeakerName meetingId={meetingId} speaker={speaker} className={colour(s.speaker_id, speakers)} onRenamed={onChanged} toast={toast} />
              <button className="stamp" onClick={() => onTime?.(s.start_ms)} disabled={!onTime}>{clock(s.start_ms)}</button>
              {s.confidence !== null && s.confidence < 0.6 && <span className="muted small" title="The transcription engine was unsure here">low confidence</span>}
              <span className="line-tools">
                <button aria-pressed={s.highlighted} onClick={() => toggle(s)}>{s.highlighted ? "Highlighted" : "Highlight"}</button>
                <button onClick={() => onBookmark(s)}>Bookmark</button>
              </span>
            </div>
            <p>{marked(s.text, query)}</p>
          </li>
        );
      })}
    </ul>
  );
}

/** A note that saves itself shortly after typing stops, and on leaving the field. */
function NoteRow({ meetingId, note, onChanged, onTime, toast }: { meetingId: number; note: Note; onChanged: () => void; onTime?: (ms: number) => void; toast: Toast }) {
  const [text, setText] = useState(note.content);
  const saved = useRef(note.content);
  const latest = useRef(text);
  latest.current = text;
  const save = useCallback(async () => {
    const value = latest.current.trim();
    if (!value || value === saved.current) return;
    saved.current = value;
    try { await meetings.saveNote(meetingId, note.id, value, note.ts_ms, note.kind); onChanged(); }
    catch (e) { saved.current = ""; toast(errText(e), true); }
  }, [meetingId, note.id]);
  useEffect(() => { const t = window.setTimeout(save, 700); return () => window.clearTimeout(t); }, [text, save]);
  useEffect(() => () => { save(); }, [save]);
  return (
    <li>
      <div className="line-head">
        <button className="stamp" onClick={() => onTime?.(note.ts_ms)} disabled={!onTime}>{clock(note.ts_ms)}</button>
        {note.kind === "bookmark" && <span className="tag">Bookmark</span>}
        <span className="line-tools">
          <button onClick={async () => { try { saved.current = latest.current.trim(); await meetings.deleteNote(note.id); onChanged(); } catch (e) { toast(errText(e), true); } }}>Delete</button>
        </span>
      </div>
      <textarea className="note-text" rows={Math.max(1, text.split("\n").length)} value={text} aria-label={`Note at ${clock(note.ts_ms)}`} onChange={(e) => setText(e.target.value)} onBlur={save} />
    </li>
  );
}

/**
 * New-note box. The note is created as soon as typing pauses, so nothing is lost if the app closes,
 * and Enter starts the next one. Its timestamp is when typing began.
 */
function Composer({ meetingId, now, onDraft, onChanged, toast }: { meetingId: number; now: () => number; onDraft: (id: number | null) => void; onChanged: () => void; toast: Toast }) {
  const [text, setText] = useState("");
  const draft = useRef<{ id: number | null; ts: number; text: string }>({ id: null, ts: 0, text: "" });
  // Saves run one after another, so a note is never created twice.
  const queue = useRef(Promise.resolve());

  const flush = useCallback((note: { id: number | null; ts: number; text: string }) => {
    queue.current = queue.current.then(async () => {
      const value = note.text.trim();
      if (!value) return;
      try {
        note.id = await meetings.saveNote(meetingId, note.id, value, note.ts, "note");
        if (draft.current === note) onDraft(note.id);
        onChanged();
      }
      catch (e) { toast(errText(e), true); }
    });
  }, [meetingId]);

  useEffect(() => { const t = window.setTimeout(() => flush(draft.current), 700); return () => window.clearTimeout(t); }, [text, flush]);
  useEffect(() => () => flush(draft.current), [flush]);

  return (
    <textarea className="input composer" rows={3} value={text} placeholder="Write a note. Enter saves it and starts another." aria-label="New note"
      onChange={(e) => {
        if (!draft.current.text) draft.current.ts = now();
        draft.current.text = e.target.value;
        setText(e.target.value);
      }}
      onKeyDown={(e) => {
        if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
        e.preventDefault();
        if (!draft.current.text.trim()) return;
        flush(draft.current);
        draft.current = { id: null, ts: 0, text: "" };
        onDraft(null);
        setText("");
      }} />
  );
}

export function Notes({ meetingId, notes, now, onChanged, onTime, toast }: { meetingId: number; notes: Note[]; now: () => number; onChanged: () => void; onTime?: (ms: number) => void; toast: Toast }) {
  // The note still being typed lives in the composer, not in the list.
  const [draftId, setDraftId] = useState<number | null>(null);
  return (
    <div>
      <Composer meetingId={meetingId} now={now} onDraft={setDraftId} onChanged={onChanged} toast={toast} />
      <ul className="note-list">
        {notes.filter((n) => n.id !== draftId).map((n) => <NoteRow key={n.id} meetingId={meetingId} note={n} onChanged={onChanged} onTime={onTime} toast={toast} />)}
      </ul>
    </div>
  );
}

/** Bold and clickable [mm:ss] citations; everything else stays plain text. */
export function Rich({ text, onTime }: { text: string; onTime: (ms: number) => void }) {
  const parts = text.split(/(\*\*[^*\n]+\*\*|\[\d{1,2}(?::\d{2}){1,2}(?:\s*[,–-]\s*\d{1,2}(?::\d{2}){1,2})*\])/g);
  return (
    <>
      {parts.map((p, i) => {
        if (i % 2 === 0) return p;
        if (p.startsWith("**")) return <strong key={i}>{p.slice(2, -2)}</strong>;
        return (
          <React.Fragment key={i}>
            {(p.match(/\d{1,2}(?::\d{2}){1,2}/g) ?? []).map((t, j) => <button key={j} className="stamp cite" onClick={() => onTime(parseClock(t) ?? 0)}>{t}</button>)}
          </React.Fragment>
        );
      })}
    </>
  );
}
