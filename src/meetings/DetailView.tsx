import React, { useCallback, useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { api, LANGUAGES } from "../api";
import { clock, meetings, parseClock, parseReport, Detail } from "./api";
import { errText, Notes, Rich, Speakers, sure, Toast, Transcript, useEvent } from "./shared";

const TABS = ["Overview", "Transcript", "AI Summary", "Action Items", "Notes", "Ask AI"] as const;
export type Tab = (typeof TABS)[number];
const SUGGESTIONS = ["Give me a 30-second summary.", "What decisions were made?", "What deadlines were mentioned?", "What did I promise to do?", "Draft a follow-up email."];

/** Reports being written, kept outside the component so switching views does not start a second one. */
const summarizing = new Set<number>();

type Props = { id: number; initialTab?: Tab; at?: number | null; autoSummarize?: boolean; toast: Toast; onBack: () => void };

export function DetailView({ id, initialTab, at, autoSummarize, toast, onBack }: Props) {
  const [data, setData] = useState<Detail | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>(initialTab ?? "Overview");
  const [focus, setFocus] = useState<{ ms: number; nonce: number } | null>(at != null ? { ms: at, nonce: 0 } : null);
  const [busy, setBusy] = useState(summarizing.has(id));
  const [reportError, setReportError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [title, setTitle] = useState<string | null>(null);
  const audio = useRef<HTMLAudioElement>(null);

  const reload = useCallback(() => {
    meetings.get(id).then((d) => { setData(d); setFailed(null); }, (e) => setFailed(errText(e)));
  }, [id]);
  useEffect(reload, [reload]);
  useEvent("meetings-changed", () => { setBusy(summarizing.has(id)); reload(); });

  const summarize = useCallback(async () => {
    if (summarizing.has(id)) return;
    summarizing.add(id);
    setBusy(true);
    setReportError(null);
    try { await meetings.summarize(id); }
    catch (e) { setReportError(errText(e)); toast(errText(e), true); }
    finally { summarizing.delete(id); setBusy(false); reload(); }
  }, [id, reload]);

  const wanted = useRef(autoSummarize);
  useEffect(() => {
    if (wanted.current && data?.segments.length && !data.meeting.report) { wanted.current = false; summarize(); }
  }, [data, summarize]);

  if (failed) return <div className="page wide"><button className="btn quiet sm" onClick={onBack}>← All meetings</button><p className="empty" role="alert">{failed}</p></div>;
  if (!data) return <p className="boot">Loading meeting…</p>;

  const { meeting, segments, speakers, notes, actions, chat } = data;
  const report = parseReport(meeting.report);
  const jump = (ms: number) => {
    setTab("Transcript");
    setQuery("");
    setFocus({ ms, nonce: Date.now() });
    if (audio.current) audio.current.currentTime = ms / 1000;
  };
  const run = async (action: () => Promise<unknown>) => {
    try { await action(); reload(); } catch (e) { toast(errText(e), true); }
  };
  const exportAs = (format: "md" | "txt") => run(async () => { const path = await meetings.export(id, format); if (path) toast(`Saved to ${path}`); });
  const saveTitle = () => {
    const next = title?.trim();
    setTitle(null);
    if (next && next !== meeting.title) run(() => meetings.rename(id, next));
  };
  const Cite = ({ time }: { time: string | null }) => (time ? <button className="stamp cite" onClick={() => jump(parseClock(time) ?? 0)}>{time}</button> : null);

  const generate = (
    <div className="empty">
      {busy ? <p role="status"><span className="spin" /> Writing the report. Long meetings can take a minute or two.</p> : (
        <>
          <p>{segments.length ? "No report yet." : "There is no transcript to summarise."}</p>
          {reportError && <p className="error-text" role="alert">{reportError}</p>}
          {segments.length > 0 && <button className="btn primary" onClick={summarize}>Generate summary</button>}
        </>
      )}
    </div>
  );

  return (
    <div className="page wide">
      <button className="btn quiet sm back" onClick={onBack}>← All meetings</button>
      <div className="detail-head">
        <input className="title-input" value={title ?? meeting.title} maxLength={200} aria-label="Meeting title"
          onChange={(e) => setTitle(e.target.value)} onBlur={saveTitle} onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); }} />
        <p className="meta">
          {new Date(meeting.started_at).toLocaleString()} · {clock(meeting.duration_ms)} · {meeting.participants} {meeting.participants === 1 ? "participant" : "participants"}
          {meeting.status === "interrupted" && <span className="tag warn">Interrupted: saved up to where it stopped</span>}
        </p>
        <div className="pair">
          <button className="btn sm" onClick={() => exportAs("md")}>Export Markdown</button>
          <button className="btn sm" disabled={!segments.length} onClick={() => exportAs("txt")}>Export transcript</button>
          <button className="btn quiet danger sm" onClick={async () => {
            if (!(await sure("Delete this meeting, its transcript, notes and recording? This cannot be undone."))) return;
            try { await meetings.remove(id); onBack(); } catch (e) { toast(errText(e), true); }
          }}>Delete</button>
        </div>
      </div>

      {meeting.audio_path && <audio ref={audio} className="player" controls preload="metadata" src={convertFileSrc(meeting.audio_path)} />}

      <div className="subtabs" role="tablist">
        {TABS.map((t) => <button key={t} role="tab" aria-selected={tab === t} onClick={() => setTab(t)}>{t}{t === "Action Items" && actions.length ? ` (${actions.length})` : ""}</button>)}
      </div>

      {tab === "Overview" && (
        <>
          <h2>Summary</h2>
          {report ? <p className="prose">{report.summary}</p> : generate}
          <h2>Speakers</h2>
          <p className="muted small">Voices are told apart, not identified. Click a label to name the person.</p>
          <Speakers meetingId={id} speakers={speakers} onRenamed={reload} toast={toast} />
          <h2>Details</h2>
          <dl className="facts">
            <dt>Language</dt><dd>{LANGUAGES.find(([v]) => v === meeting.language)?.[1] ?? meeting.language}</dd>
            <dt>Transcript lines</dt><dd>{segments.length}</dd>
            <dt>Notes and bookmarks</dt><dd>{notes.length}</dd>
            <dt>Recording</dt><dd>{meeting.audio_path ? "Saved on this computer" : "Audio was not saved"}</dd>
          </dl>
        </>
      )}

      {tab === "Transcript" && (
        <>
          <input className="input" type="search" placeholder="Search this transcript" value={query} onChange={(e) => setQuery(e.target.value)} aria-label="Search transcript" />
          {!segments.length ? <p className="empty">Nothing was transcribed in this meeting.</p> : (
            <Transcript meetingId={id} segments={segments} speakers={speakers} query={query} focus={focus} onTime={jump} onChanged={reload} toast={toast}
              onBookmark={(s) => run(async () => { await meetings.saveNote(id, null, s.text, s.start_ms, "bookmark"); toast("Bookmarked"); })} />
          )}
          {query && !segments.some((s) => s.text.toLowerCase().includes(query.toLowerCase())) && <p className="empty">No matches.</p>}
        </>
      )}

      {tab === "AI Summary" && (report && !busy ? (
        <div className="prose">
          <h2>Executive summary</h2><p>{report.summary}</p>
          <h2>Key discussion points</h2>
          {report.topics.length ? report.topics.map((t, i) => <div key={i}><h3>{t.heading}</h3><ul>{t.points.map((p, j) => <li key={j}>{p}</li>)}</ul></div>) : <p className="muted">None recorded.</p>}
          <h2>Decisions made</h2>
          {report.decisions.length ? <ul>{report.decisions.map((d, i) => <li key={i}>{d.text} <Cite time={d.at} /></li>)}</ul> : <p className="muted">No decisions were reached.</p>}
          <h2>Important questions</h2>
          {report.open_questions.length ? <ul>{report.open_questions.map((d, i) => <li key={i}>{d.text} <Cite time={d.at} /></li>)}</ul> : <p className="muted">Nothing left open.</p>}
          <h2>Follow-ups</h2>
          {report.follow_ups.length ? report.follow_ups.map((f, i) => (
            <div key={i} className="follow">
              <strong>{f.subject}</strong>
              <p className="pre">{f.body}</p>
              <button className="btn sm" onClick={() => api.copyText(`Subject: ${f.subject}\n\n${f.body}`).then(() => toast("Copied"), (e) => toast(errText(e), true))}>Copy</button>
            </div>
          )) : <p className="muted">No follow-up suggested.</p>}
          <p><button className="btn sm" onClick={summarize}>Regenerate</button> <span className="muted small">AI can make mistakes. Check the timestamps.</span></p>
        </div>
      ) : generate)}

      {tab === "Action Items" && (!report || busy ? generate : !actions.length ? <p className="empty">No action items came out of this meeting.</p> : (
        <ul className="rows actions-list">
          {actions.map((a) => (
            <li key={a.id}>
              <label>
                <input type="checkbox" checked={a.done} onChange={() => run(() => meetings.actionDone(a.id, !a.done))} />
                <span className={a.done ? "done" : ""}>
                  {a.description}
                  <span className="meta">{a.assignee ?? "Unassigned"} · {a.deadline ? `Due ${a.deadline}` : "No deadline mentioned"}</span>
                </span>
              </label>
              {a.source_ms !== null && <button className="stamp" onClick={() => jump(a.source_ms!)}>{clock(a.source_ms)}</button>}
            </li>
          ))}
        </ul>
      ))}

      {tab === "Notes" && <Notes meetingId={id} notes={notes} now={() => (audio.current?.currentTime ? audio.current.currentTime * 1000 : meeting.duration_ms)} onChanged={reload} onTime={jump} toast={toast} />}

      {tab === "Ask AI" && <Ask id={id} chat={chat} empty={!segments.length} onAnswered={reload} onTime={jump} />}
    </div>
  );
}

function Ask({ id, chat, empty, onAnswered, onTime }: { id: number; chat: Detail["chat"]; empty: boolean; onAnswered: () => void; onTime: (ms: number) => void }) {
  const [text, setText] = useState("");
  const [pending, setPending] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => { end.current?.scrollIntoView({ block: "nearest" }); }, [chat.length, pending]);

  const ask = async (question: string) => {
    if (!question.trim() || pending) return;
    setPending(question);
    setError(null);
    setText("");
    try { await meetings.ask(id, question); onAnswered(); }
    catch (e) { setError(errText(e)); setText(question); }
    finally { setPending(null); }
  };

  if (empty) return <p className="empty">There is no transcript to ask about.</p>;
  return (
    <div className="ask">
      {!chat.length && !pending && <p className="muted">Answers use only this meeting's transcript and your notes.</p>}
      {chat.map((m, i) => <div key={i} className={`bubble ${m.role}`}>{m.role === "assistant" ? <Rich text={m.content} onTime={onTime} /> : m.content}</div>)}
      {pending && <><div className="bubble user">{pending}</div><div className="bubble assistant" role="status"><span className="spin" /> Reading the meeting…</div></>}
      {error && <p className="error-text" role="alert">{error}</p>}
      <div ref={end} />
      <div className="suggestions">{SUGGESTIONS.map((s) => <button key={s} className="btn sm" disabled={!!pending} onClick={() => ask(s)}>{s}</button>)}</div>
      <form className="form" onSubmit={(e) => { e.preventDefault(); ask(text); }}>
        <input className="input" value={text} maxLength={2000} onChange={(e) => setText(e.target.value)} placeholder="Ask about this meeting" aria-label="Question" />
        <button className="btn primary" type="submit" disabled={!text.trim() || !!pending}>Ask</button>
      </form>
    </div>
  );
}
