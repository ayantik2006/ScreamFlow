import React, { useCallback, useEffect, useRef, useState } from "react";
import { clock, meetings, Detail, Live, Segment, SourceName, SourceStatus } from "./api";
import { errText, Notes, Speakers, Toast, Transcript, useEvent } from "./shared";

const BARS = 40;
const LABEL: Record<SourceName, string> = { mic: "Microphone", system: "System audio" };

function Meter({ source, device, stt, paused }: { source: SourceName; device?: SourceStatus; stt?: SourceStatus; paused: boolean }) {
  const bars = useRef<(HTMLElement | null)[]>([]);
  const history = useRef<number[]>(Array(BARS).fill(0));
  useEvent<[number, number]>("meeting-level", ([mic, system]) => {
    history.current.push(source === "mic" ? mic : system);
    history.current.shift();
    bars.current.forEach((el, i) => { if (el) el.style.transform = `scaleY(${0.08 + history.current[i] * 0.92})`; });
  });
  const problem = device && !device.ok ? device.message : stt && !stt.ok ? stt.message : null;
  return (
    <div className={`meter ${problem ? "bad" : ""}`}>
      <div className="meter-head">
        <strong>{LABEL[source]}</strong>
        <span className="muted small">{!device ? "Off" : problem ? "Problem" : paused ? "Paused" : device.message}</span>
      </div>
      <div className={`wave ${paused || !device ? "still" : ""}`} aria-hidden>
        {Array.from({ length: BARS }, (_, i) => <i key={i} ref={(el) => { bars.current[i] = el; }} />)}
      </div>
      {problem && <p className="meter-problem" role="alert">{problem}</p>}
    </div>
  );
}

export function Recording({ live, toast, onStopped }: { live: Live; toast: Toast; onStopped: (id: number) => void }) {
  const [data, setData] = useState<Detail | null>(null);
  const [partial, setPartial] = useState<Partial<Record<SourceName, string>>>({});
  const [devices, setDevices] = useState<SourceStatus[]>(live.devices);
  const [stt, setStt] = useState<SourceStatus[]>(live.transcription);
  const [busy, setBusy] = useState(false);
  const elapsed = useRef(live.elapsed_ms);
  elapsed.current = live.elapsed_ms;
  const scroller = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const id = live.id;

  const reload = useCallback(() => { meetings.get(id).then(setData, (e) => toast(errText(e), true)); }, [id]);
  useEffect(reload, [reload]);
  const merge = (list: SourceStatus[], s: SourceStatus) => [...list.filter((x) => x.source !== s.source), s];
  useEvent<SourceStatus>("meeting-device", (s) => setDevices((l) => merge(l, s)));
  useEvent<SourceStatus>("meeting-stt", (s) => setStt((l) => merge(l, s)));
  useEvent<Segment>("meeting-segment", (s) => { if (s.meeting_id === id) reload(); });
  useEvent<number>("meeting-segment-removed", reload);
  useEvent<{ meeting_id: number; source: SourceName; text: string }>("meeting-partial", (p) => { if (p.meeting_id === id) setPartial((o) => ({ ...o, [p.source]: p.text })); });
  useEvent<number>("meeting-stopping", () => setBusy(true));
  // Statuses sent before this view subscribed.
  useEffect(() => { setDevices((l) => live.devices.reduce(merge, l)); }, [live.devices.length]);

  useEffect(() => {
    const el = scroller.current;
    if (el && following.current) el.scrollTop = el.scrollHeight;
  }, [data?.segments.length, partial]);

  const run = async (action: () => Promise<unknown>) => {
    try { await action(); } catch (e) { toast(errText(e), true); }
  };
  const stop = async () => {
    setBusy(true);
    try { const done = await meetings.stop(); if (done !== null) onStopped(done); }
    catch (e) { toast(errText(e), true); setBusy(false); }
  };
  const bookmark = (ts: number, text: string) => run(async () => { await meetings.saveNote(id, null, text, ts, "bookmark"); reload(); });
  const find = (list: SourceStatus[], source: SourceName) => list.find((s) => s.source === source);

  return (
    <div className="recording">
      <header className="rec-bar">
        <span className={`rec-dot ${live.paused ? "off" : ""}`} aria-hidden />
        <div className="rec-title">
          <strong>{data?.meeting.title ?? "Meeting"}</strong>
          <span className="small muted" role="status">{busy ? "Saving and finishing the transcript…" : live.paused ? "Paused, nothing is being recorded" : "Recording"}</span>
        </div>
        <span className="rec-time">{clock(live.elapsed_ms)}</span>
        <button className="btn" disabled={busy} onClick={() => bookmark(elapsed.current, "Bookmarked moment")}>Bookmark</button>
        <button className="btn" disabled={busy} onClick={() => run(live.paused ? meetings.resume : meetings.pause)}>{live.paused ? "Resume" : "Pause"}</button>
        <button className="btn stop" disabled={busy} onClick={stop}>{busy ? "Stopping…" : "Stop and save"}</button>
      </header>

      <div className="meters">
        <Meter source="mic" device={find(devices, "mic")} stt={find(stt, "mic")} paused={live.paused} />
        <Meter source="system" device={find(devices, "system")} stt={find(stt, "system")} paused={live.paused} />
      </div>

      <div className="rec-columns">
        <section className="panel-box" aria-label="Live transcript">
          <div className="panel-head">
            <h2>Live transcript</h2>
            {data && <Speakers meetingId={id} speakers={data.speakers} onRenamed={reload} toast={toast} />}
          </div>
          <div className="scroll" ref={scroller} onScroll={(e) => { const el = e.currentTarget; following.current = el.scrollHeight - el.scrollTop - el.clientHeight < 60; }}>
            {data && <Transcript meetingId={id} segments={data.segments} speakers={data.speakers} onChanged={reload} toast={toast}
              onBookmark={(s) => bookmark(s.start_ms, s.text)} />}
            {(["mic", "system"] as const).map((s) => partial[s] && <p key={s} className="partial"><span>{LABEL[s]}</span>{partial[s]}</p>)}
            {data && !data.segments.length && !partial.mic && !partial.system && <p className="empty">Words appear here a few seconds after they are spoken.</p>}
          </div>
        </section>
        <section className="panel-box" aria-label="Your notes">
          <div className="panel-head"><h2>Your notes</h2></div>
          <div className="scroll">
            {data && <Notes meetingId={id} notes={data.notes} now={() => elapsed.current} onChanged={reload} toast={toast} />}
          </div>
        </section>
      </div>
    </div>
  );
}
