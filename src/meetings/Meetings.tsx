import React, { useCallback, useEffect, useRef, useState } from "react";
import { api, LANGUAGES, Settings } from "../api";
import { Select } from "../components/Select";
import { clock, meetings, parseReport, Live, Meeting, SearchHit } from "./api";
import { DetailView, Tab } from "./DetailView";
import { Recording } from "./Recording";
import { errText, Toast, useEvent } from "./shared";

export type View = { name: "list" } | { name: "live" } | { name: "detail"; id: number; tab?: Tab; at?: number | null; autoSummarize?: boolean };

const DATES = [{ value: "all", label: "Any date" }, { value: "1", label: "Today" }, { value: "7", label: "Last 7 days" }, { value: "30", label: "Last 30 days" }];
const STATUSES = [{ value: "all", label: "Any status" }, { value: "completed", label: "Completed" }, { value: "interrupted", label: "Interrupted" }, { value: "recording", label: "Recording" }];
const HIT: Record<SearchHit["kind"], string> = { title: "Title or summary", transcript: "Transcript", note: "Note", action: "Action item", speaker: "Speaker" };

const within = (startedAt: string, days: string) => {
  if (days === "all") return true;
  const from = new Date();
  from.setHours(0, 0, 0, 0);
  from.setDate(from.getDate() - (Number(days) - 1));
  return new Date(startedAt) >= from;
};

type Props = { view: View; setView: (v: View) => void; live: Live | null; settings: Settings; hasKey: boolean; goSettings: () => void; toast: Toast };

export function Meetings({ view, setView, live, settings, hasKey, goSettings, toast }: Props) {
  if (live && view.name === "live") {
    return <Recording key={live.id} live={live} toast={toast} onStopped={(id) => setView({ name: "detail", id, autoSummarize: true })} />;
  }
  if (view.name === "detail") {
    return <DetailView key={view.id} id={view.id} initialTab={view.tab} at={view.at} autoSummarize={view.autoSummarize} toast={toast} onBack={() => setView({ name: "list" })} />;
  }
  return <Dashboard setView={setView} live={live} settings={settings} hasKey={hasKey} goSettings={goSettings} toast={toast} />;
}

function Dashboard({ setView, live, settings, hasKey, goSettings, toast }: Omit<Props, "view">) {
  const [list, setList] = useState<Meeting[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<SearchHit[] | null>(null);
  const [date, setDate] = useState("all");
  const [status, setStatus] = useState("all");
  const [creating, setCreating] = useState(false);

  const load = useCallback(() => { meetings.list().then((l) => { setList(l); setError(null); }, (e) => setError(errText(e))); }, []);
  useEffect(load, [load]);
  useEvent("meetings-changed", load);

  useEffect(() => {
    if (!query.trim()) { setHits(null); return; }
    let current = true;
    const t = window.setTimeout(() => meetings.search(query).then((h) => { if (current) setHits(h); }, (e) => toast(errText(e), true)), 200);
    return () => { current = false; window.clearTimeout(t); };
  }, [query]);

  const open = (m: { id: number; status?: string }, hit?: SearchHit) => {
    if (live?.id === m.id) return setView({ name: "live" });
    const tab: Tab | undefined = hit?.kind === "transcript" ? "Transcript" : hit?.kind === "note" ? "Notes" : hit?.kind === "action" ? "Action Items" : undefined;
    setView({ name: "detail", id: m.id, tab, at: hit?.ts_ms });
  };

  const shown = (list ?? []).filter((m) => within(m.started_at, date) && (status === "all" || m.status === status));
  const matches = hits?.filter((h) => shown.some((m) => m.id === h.meeting_id));
  const grouped = matches && shown.map((m) => ({ meeting: m, hits: matches.filter((h) => h.meeting_id === m.id) })).filter((g) => g.hits.length);

  return (
    <div className="page wide">
      <div className="dash-head">
        <div>
          <p className="eyebrow">Notetaker</p>
          <h1>Meetings</h1>
        </div>
        {live ? <button className="btn primary" onClick={() => setView({ name: "live" })}>Return to recording</button>
          : <button className="btn primary" disabled={!hasKey} onClick={() => setCreating(true)}>Start new meeting</button>}
      </div>
      {!hasKey && <p className="empty">Meetings use the same AWS keys as dictation. <button className="btn sm" onClick={goSettings}>Add keys</button></p>}

      <div className="filters">
        <input className="input" type="search" placeholder="Search titles, transcripts, speakers, decisions, actions and notes" value={query} onChange={(e) => setQuery(e.target.value)} aria-label="Search meetings" />
        <Select label="Date" value={date} onChange={setDate} options={DATES} />
        <Select label="Status" value={status} onChange={setStatus} options={STATUSES} />
      </div>

      {error && <p className="error-text" role="alert">{error} <button className="btn sm" onClick={load}>Try again</button></p>}
      {!list && !error && <p className="empty">Loading meetings…</p>}
      {list && !list.length && (
        <div className="blank">
          <h3>No meetings yet</h3>
          <p>Start a meeting to get a live transcript with speaker labels, your own notes beside it, and a summary with decisions and action items afterwards.</p>
        </div>
      )}
      {list && list.length > 0 && !grouped && !shown.length && <p className="empty">No meetings match these filters.</p>}
      {grouped && !grouped.length && <p className="empty">Nothing found for “{query}”.</p>}

      <ul className="meeting-list">
        {grouped ? grouped.map(({ meeting, hits }) => (
          <li key={meeting.id}>
            <button className="card-main" onClick={() => open(meeting)}><strong>{meeting.title}</strong><span className="meta">{new Date(meeting.started_at).toLocaleString()}</span></button>
            {hits.slice(0, 4).map((h, i) => (
              <button key={i} className="hit" onClick={() => open(meeting, h)}>
                <span className="tag">{HIT[h.kind]}{h.ts_ms !== null ? ` ${clock(h.ts_ms)}` : ""}</span>{h.snippet}
              </button>
            ))}
          </li>
        )) : shown.map((m) => {
          const recording = live?.id === m.id;
          return (
            <li key={m.id}>
              <button className="card-main" onClick={() => open(m)}>
                <span className="card-title">
                  <strong>{m.title}</strong>
                  <span className={`tag ${recording ? "rec" : m.status === "interrupted" ? "warn" : ""}`}>{recording ? (live!.paused ? "Paused" : "Recording") : m.status === "interrupted" ? "Interrupted" : "Completed"}</span>
                </span>
                <span className="meta">{new Date(m.started_at).toLocaleString()} · {clock(recording ? live!.elapsed_ms : m.duration_ms)} · {m.participants} {m.participants === 1 ? "participant" : "participants"}</span>
                <span className="preview">{parseReport(m.report)?.summary ?? (recording ? "In progress" : "No summary yet")}</span>
              </button>
            </li>
          );
        })}
      </ul>

      {creating && <NewMeeting settings={settings} toast={toast} onClose={() => setCreating(false)} onStarted={() => { setCreating(false); setView({ name: "live" }); }} />}
    </div>
  );
}

function NewMeeting({ settings, toast, onClose, onStarted }: { settings: Settings; toast: Toast; onClose: () => void; onStarted: () => void }) {
  const [title, setTitle] = useState("");
  const [language, setLanguage] = useState(settings.language);
  const [device, setDevice] = useState(settings.device ?? "");
  const [devices, setDevices] = useState<string[]>([]);
  const [system, setSystem] = useState(true);
  const [save, setSave] = useState(false);
  const [consent, setConsent] = useState(false);
  const [busy, setBusy] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); api.listDevices().then(setDevices, () => {}); }, []);

  const start = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      await meetings.start({ title, language, device: device || null, system_audio: system, save_audio: save, consent });
      onStarted();
    } catch (err) { toast(errText(err), true); setBusy(false); }
  };
  const toggle = (label: string, help: string, on: boolean, set: (v: boolean) => void) => (
    <div className="setting">
      <div><div className="t">{label}</div><div className="d">{help}</div></div>
      <div className="ctl"><button type="button" role="switch" aria-checked={on} aria-label={label} className="switch" onClick={() => set(!on)} /></div>
    </div>
  );

  return (
    <dialog ref={dialog} className="modal" onCancel={(e) => { e.preventDefault(); if (!busy) onClose(); }}>
      <form onSubmit={start}>
        <h2>New meeting</h2>
        <input className="input" autoFocus placeholder="Title (optional)" maxLength={200} value={title} onChange={(e) => setTitle(e.target.value)} aria-label="Meeting title" />
        <div className="setting">
          <div><div className="t">Language</div><div className="d">Auto-detect covers Indian English and Hindi.</div></div>
          <div className="ctl"><Select label="Language" value={language} onChange={setLanguage} options={LANGUAGES.map(([value, label]) => ({ value, label }))} /></div>
        </div>
        <div className="setting">
          <div><div className="t">Microphone</div></div>
          <div className="ctl"><Select label="Microphone" value={device} onChange={setDevice} options={[{ value: "", label: "System default" }, ...devices.map((d) => ({ value: d, label: d }))]} /></div>
        </div>
        {toggle("Capture system audio", "The other people on your call. Use headphones for the cleanest result.", system, setSystem)}
        {toggle("Save the recording", "Keeps the audio on this computer for playback, about 115 MB per hour.", save, setSave)}
        <label className="consent">
          <input type="checkbox" checked={consent} onChange={(e) => setConsent(e.target.checked)} />
          <span>I have told everyone in this meeting that it is being recorded and transcribed, and they agree. Audio is sent to Amazon Transcribe.</span>
        </label>
        <div className="pair end">
          <button type="button" className="btn" disabled={busy} onClick={onClose}>Cancel</button>
          <button type="submit" className="btn primary" disabled={!consent || busy}>{busy ? "Starting…" : "Start recording"}</button>
        </div>
      </form>
    </dialog>
  );
}
