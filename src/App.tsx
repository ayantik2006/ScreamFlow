import React, { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Select } from "./components/Select";
import { api, DictEntry, HistoryItem, LANGUAGES, Settings, Snippet, Usage } from "./api";
import { clock } from "./meetings/api";
import { Meetings, View } from "./meetings/Meetings";
import { sure, useLive } from "./meetings/shared";

type Tab = "home" | "meetings" | "history" | "vocab" | "settings";
const TABS: [Tab, string][] = [["home", "Home"], ["meetings", "Meetings"], ["history", "History"], ["vocab", "Vocabulary"], ["settings", "Settings"]];
type Toast = (text: string, error?: boolean) => void;
const TONES = [
  { value: "neutral", label: "Keep my tone" },
  { value: "professional", label: "Professional" },
  { value: "casual", label: "Casual" },
];

const IS_MAC = navigator.userAgent.includes("Mac");
const KEY_NAMES: Record<string, string> = IS_MAC ? { Alt: "Option", Super: "Cmd" } : {};
const errText = (e: unknown) => (typeof e === "string" ? e : (e as Error)?.message ?? String(e));

function useToast() {
  const [msg, setMsg] = useState<{ text: string; error: boolean; leaving: boolean } | null>(null);
  const timers = useRef<number[]>([]);
  const show: Toast = useCallback((text, error = false) => {
    timers.current.forEach(clearTimeout);
    const life = error ? 6000 : 2500;
    setMsg({ text, error, leaving: false });
    timers.current = [
      window.setTimeout(() => setMsg((m) => (m ? { ...m, leaving: true } : m)), life - 200),
      window.setTimeout(() => setMsg(null), life),
    ];
  }, []);
  return { msg, show };
}

export default function App() {
  const [tab, setTab] = useState<Tab>("home");
  const [settings, setSettings] = useState<Settings | null>(null);
  const [hasKey, setHasKey] = useState(true);
  const toast = useToast();
  const live = useLive();
  // Held here so switching tabs returns to the same meeting.
  const [meetingView, setMeetingView] = useState<View>({ name: "list" });
  const contentRef = useRef<HTMLElement>(null);
  useEffect(() => { contentRef.current?.scrollTo(0, 0); }, [tab]);

  const refreshKey = useCallback(() => api.hasBedrockKeys().then(setHasKey).catch(() => {}), []);
  // Retry briefly instead of trusting the first call: if the backend is a beat behind, a single
  // failure must not strand the UI on "Loading...".
  const [loadError, setLoadError] = useState<string | null>(null);
  const load = useCallback(async () => {
    setLoadError(null);
    for (let i = 0; i < 8; i++) {
      try { setSettings(await api.getSettings()); refreshKey(); return; }
      catch (e) {
        if (i === 7) { setLoadError(errText(e)); return; }
        await new Promise((r) => setTimeout(r, 150 * (i + 1)));
      }
    }
  }, [refreshKey]);
  useEffect(() => {
    load();
    const un = listen<string>("notice", (e) => toast.show(e.payload, true));
    return () => { un.then((f) => f()); };
  }, []);

  const update = async (patch: Partial<Settings>) => {
    if (!settings) return;
    const next = { ...settings, ...patch };
    try { await api.saveSettings(next); setSettings(next); } catch (e) { toast.show(errText(e), true); }
  };

  if (!settings) {
    return loadError
      ? <div className="boot" role="alert">Couldn't load your settings: {loadError} <button className="btn" onClick={load}>Try again</button></div>
      : <div className="boot">Loading…</div>;
  }
  return (
    <div className="shell">
      {!hasKey && (
        <div className="notice" role="status">
          Add your AWS keys to start dictating.
          <button onClick={() => setTab("settings")}>Open settings</button>
        </div>
      )}
      <header className="topbar">
        <div className="brand"><Mark /><span className="wordmark">ScreamFlow.</span></div>
        <nav className="tabs" aria-label="Sections">
          {TABS.map(([id, label]) => (
            <button key={id} onClick={() => setTab(id)} aria-current={tab === id ? "page" : undefined}>{label}</button>
          ))}
        </nav>
      </header>
      {live && !(tab === "meetings" && meetingView.name === "live") && (
        <div className="rec-banner" role="status">
          {live.paused ? "Meeting recording paused" : "Recording a meeting"} · {clock(live.elapsed_ms)}
          <button onClick={() => { setTab("meetings"); setMeetingView({ name: "live" }); }}>Open</button>
        </div>
      )}
      <main className="content" ref={contentRef}>
        <div className="page" key={tab}>
          {tab === "home" && <Home settings={settings} hasKey={hasKey} goSettings={() => setTab("settings")} />}
          {tab === "meetings" && <Meetings view={meetingView} setView={setMeetingView} live={live} settings={settings} hasKey={hasKey} goSettings={() => setTab("settings")} toast={toast.show} />}
          {tab === "history" && <History toast={toast.show} />}
          {tab === "vocab" && <Vocab toast={toast.show} />}
          {tab === "settings" && <SettingsView settings={settings} update={update} hasKey={hasKey} refreshKey={refreshKey} toast={toast.show} />}
        </div>
      </main>
      {toast.msg && <div className={`toast ${toast.msg.error ? "error" : ""} ${toast.msg.leaving ? "leaving" : ""}`} role="alert">{toast.msg.text}</div>}
    </div>
  );
}

const Mark = () => (
  <svg className="mark" viewBox="0 0 22 22" aria-hidden>
    <rect width="22" height="22" rx="6" fill="#064e3f" />
    <rect x="5" y="6" width="12" height="2" rx="1" fill="#fffeea" />
    <rect x="5" y="10" width="8" height="2" rx="1" fill="#fffeea" />
    <rect x="5" y="14" width="10" height="2" rx="1" fill="#fffeea" />
  </svg>
);

const Keys = ({ combo, big }: { combo: string; big?: boolean }) => (
  <span className={`keys ${big ? "big" : ""}`}>{combo.split("+").map((k) => <kbd key={k}>{KEY_NAMES[k] ?? k}</kbd>)}</span>
);

function Home({ settings, hasKey, goSettings }: { settings: Settings; hasKey: boolean; goSettings: () => void }) {
  const [usage, setUsage] = useState<Usage | null>(null);
  useEffect(() => {
    const load = () => api.usage().then(setUsage).catch(() => {});
    load();
    const u = listen("history-changed", load);
    return () => { u.then((f) => f()); };
  }, []);
  const hold = settings.trigger_mode === "hold";
  return (
    <>
      <p className="eyebrow">Dictation</p>
      <h1>Speak, and it <em>types</em> where your cursor is.</h1>
      <p className="lead">ScreamFlow turns speech into clean text in any app. Speech is transcribed by Amazon Transcribe; text is cleaned up by Claude on AWS Bedrock.</p>
      <Keys combo={settings.shortcut} big />
      <p className="muted small" style={{ margin: "12px 0 var(--s6)" }}>
        {hold ? "Hold to talk, release to insert." : "Press to start, press again to insert."} Esc cancels.
      </p>

      <ol className="steps">
        <li className={hasKey ? "done" : ""}>
          <span className="grow">{hasKey ? "AWS keys saved" : "Add your AWS keys"}</span>
          {!hasKey && <button className="btn primary sm" onClick={goSettings}>Add keys</button>}
        </li>
        <li><span className="grow">Click into any text field</span></li>
        <li><span className="grow">{hold ? "Hold the shortcut, speak, then release" : "Press the shortcut, speak, then press again"}</span></li>
      </ol>

      <h2>Usage</h2>
      {usage && (
        <div className="stats">
          <Stat label="Dictations" value={usage.dictations} />
          <Stat label="Words" value={usage.words} />
          <Stat label="Audio sent" value={`${usage.stt_audio_seconds.toFixed(0)} s`} />
          <Stat label="Speech requests" value={usage.stt_requests} />
          <Stat label="Cleanup requests" value={usage.llm_requests} />
          <Stat label="Cleanup tokens" value={usage.llm_prompt_tokens + usage.llm_completion_tokens} />
        </div>
      )}
    </>
  );
}
const Stat = ({ label, value }: { label: string; value: React.ReactNode }) => (
  <div className="stat"><div className="v">{value}</div><div className="k">{label}</div></div>
);

function History({ toast }: { toast: Toast }) {
  const [q, setQ] = useState("");
  const [items, setItems] = useState<HistoryItem[]>([]);
  const [editing, setEditing] = useState<{ id: number; text: string } | null>(null);
  const load = useCallback(() => api.historyList(q).then(setItems).catch((e) => toast(errText(e), true)), [q]);
  useEffect(() => { load(); const u = listen("history-changed", load); return () => { u.then((f) => f()); }; }, [load]);
  return (
    <>
      <p className="eyebrow">Transcripts</p>
      <h1>History</h1>
      <div className="search">
        <input className="input" type="search" placeholder="Search transcripts" value={q} onChange={(e) => setQ(e.target.value)} aria-label="Search history" />
        <button className="btn quiet danger" disabled={!items.length} onClick={async () => {
          if (await sure("Delete ALL history? This cannot be undone.")) { await api.historyClear(); load(); }
        }}>Delete all</button>
      </div>
      {!items.length && <p className="empty">{q ? "No matches." : "Nothing yet. Your dictations will appear here."}</p>}
      <ul className="rows entries">
        {items.map((h) => (
          <li key={h.id}>
            <span className="meta">{new Date(h.created_at).toLocaleString()} · {h.app || "Unknown app"}{h.language ? ` · ${h.language}` : ""}{h.cleaned ? " · Cleaned" : ""}</span>
            {editing?.id === h.id ? (
              <>
                <textarea className="input" value={editing.text} onChange={(e) => setEditing({ id: h.id, text: e.target.value })} rows={4} />
                <div className="pair">
                  <button className="btn primary sm" onClick={async () => { await api.historyUpdate(h.id, editing.text); setEditing(null); load(); }}>Save</button>
                  <button className="btn sm" onClick={() => setEditing(null)}>Cancel</button>
                </div>
              </>
            ) : (
              <>
                <p className="entry-text">{h.text}</p>
                <div className="actions">
                  <button className="btn quiet sm" onClick={() => api.copyText(h.text).then(() => toast("Copied"), (e) => toast(errText(e), true))}>Copy</button>
                  <button className="btn quiet sm" onClick={() => setEditing({ id: h.id, text: h.text })}>Edit</button>
                  <button className="btn quiet danger sm" onClick={async () => { await api.historyDelete(h.id); load(); }}>Delete</button>
                </div>
              </>
            )}
          </li>
        ))}
      </ul>
    </>
  );
}

function Vocab({ toast }: { toast: Toast }) {
  const [dict, setDict] = useState<DictEntry[]>([]);
  const [snips, setSnips] = useState<Snippet[]>([]);
  const [term, setTerm] = useState(""); const [rep, setRep] = useState("");
  const [trig, setTrig] = useState(""); const [exp, setExp] = useState("");
  const load = () => { api.dictList().then(setDict); api.snippetList().then(setSnips); };
  useEffect(load, []);
  const guard = (p: Promise<unknown>) => p.then(load).catch((e) => toast(errText(e), true));
  return (
    <>
      <p className="eyebrow">Personalisation</p>
      <h1>Vocabulary</h1>
      <p className="lead">Names and technical terms improve recognition. Add a replacement to also rewrite the term in the transcript.</p>
      <form className="form" onSubmit={(e) => { e.preventDefault(); guard(api.dictAdd(term, rep || null)); setTerm(""); setRep(""); }}>
        <input className="input" placeholder="Word or name" value={term} onChange={(e) => setTerm(e.target.value)} aria-label="Term" />
        <input className="input" placeholder="Replace with (optional)" value={rep} onChange={(e) => setRep(e.target.value)} aria-label="Replacement" />
        <button className="btn primary" type="submit" disabled={!term.trim()}>Add</button>
      </form>
      {dict.length === 0 ? <p className="empty">No terms yet.</p> : (
        <ul className="rows">{dict.map((d) => (
          <li key={d.id}>
            <span>{d.term}{d.replacement && <><span className="arrow"> → </span>{d.replacement}</>}</span>
            <button className="btn quiet sm" onClick={() => guard(api.dictDelete(d.id))}>Remove</button>
          </li>
        ))}</ul>
      )}

      <h2>Snippets</h2>
      <p className="lead">Say a trigger phrase on its own to insert saved text. No AI request is made.</p>
      <form className="form" onSubmit={(e) => { e.preventDefault(); guard(api.snippetAdd(trig, exp)); setTrig(""); setExp(""); }}>
        <input className="input" placeholder="Trigger phrase" value={trig} onChange={(e) => setTrig(e.target.value)} aria-label="Trigger" />
        <input className="input" placeholder="Text to insert" value={exp} onChange={(e) => setExp(e.target.value)} aria-label="Expansion" />
        <button className="btn primary" type="submit" disabled={!trig.trim() || !exp}>Add</button>
      </form>
      {snips.length === 0 ? <p className="empty">No snippets yet.</p> : (
        <ul className="rows">{snips.map((s) => (
          <li key={s.id}>
            <span><b>{s.trigger}</b><span className="arrow"> → </span>{s.expansion}</span>
            <button className="btn quiet sm" onClick={() => guard(api.snippetDelete(s.id))}>Remove</button>
          </li>
        ))}</ul>
      )}
    </>
  );
}

function BedrockKeys({ toast, onChange }: { toast: Toast; onChange: () => void }) {
  const [id, setId] = useState("");
  const [secret, setSecret] = useState("");
  const [region, setRegion] = useState("us-west-2");
  const [saved, setSaved] = useState(false);
  const refresh = () => api.hasBedrockKeys().then(setSaved).catch(() => {});
  useEffect(() => { refresh(); }, []);
  const save = async () => {
    try {
      await api.setBedrockKeys(id, secret, region);
      setId(""); setSecret(""); refresh(); onChange();
      toast(id.trim() || secret.trim() ? "Keys saved" : "Keys removed");
    } catch (e) { toast(errText(e), true); }
  };
  return (
    <Setting title="Access keys" desc={`Used for Amazon Transcribe (speech-to-text) and Claude on Bedrock (cleanup and voice editing). Stored in ${IS_MAC ? "the macOS Keychain" : "Windows Credential Manager"}. Save with both keys empty to remove them.`} wide>
      <div className="keys">
        {saved && <p className="meta">Keys are saved. To replace them, paste both again and press Save.</p>}
        <label>Access key ID
          <input className="input" type="password" placeholder={saved ? "Saved" : "Paste here"} value={id} onChange={(e) => setId(e.target.value)} />
        </label>
        <label>Secret access key
          <input className="input" type="password" placeholder={saved ? "Saved" : "Paste here"} value={secret} onChange={(e) => setSecret(e.target.value)} />
        </label>
        <label>Region
          <input className="input" placeholder="us-west-2" value={region} onChange={(e) => setRegion(e.target.value)} />
        </label>
        <div className="keys-actions">
          <button className="btn primary" onClick={save}>Save</button>
          <button className="btn" disabled={!saved} onClick={() => api.testBedrock().then((m) => toast(m), (e) => toast(errText(e), true))}>Test</button>
        </div>
      </div>
    </Setting>
  );
}

function SettingsView(p: { settings: Settings; update: (s: Partial<Settings>) => void; hasKey: boolean; refreshKey: () => void; toast: Toast }) {
  const { settings: s, update, toast } = p;
  const [devices, setDevices] = useState<string[]>([]);
  const [shortcut, setShortcut] = useState(s.shortcut);
  const [instr, setInstr] = useState(s.custom_instructions);
  useEffect(() => { api.listDevices().then(setDevices); }, []);

  const captureShortcut = (e: React.KeyboardEvent) => {
    e.preventDefault();
    if (["Control", "Alt", "Shift", "Meta"].includes(e.key)) return;
    const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean) as string[];
    if (!mods.length) { toast("Include at least one modifier (Ctrl, Alt or Shift)", true); return; }
    const k = e.code.startsWith("Key") ? e.code.slice(3) : e.code.startsWith("Digit") ? e.code.slice(5) : e.code;
    const next = [...mods, k].join("+");
    setShortcut(next);
    update({ shortcut: next });
  };

  return (
    <>
      <p className="eyebrow">Preferences</p>
      <h1>Settings</h1>

      <h2>AWS</h2>
      <div className="group">
        <BedrockKeys toast={toast} onChange={p.refreshKey} />
      </div>

      <h2>Dictation</h2>
      <div className="group">
        <Setting title="Shortcut" desc="Click the field, then press the new combination.">
          <input className="input" readOnly value={shortcut} onKeyDown={captureShortcut} aria-label="Shortcut" />
        </Setting>
        <Setting title="Trigger" desc="How the shortcut starts and stops recording.">
          <Select label="Trigger" value={s.trigger_mode} onChange={(v) => update({ trigger_mode: v as Settings["trigger_mode"] })}
            options={[{ value: "hold", label: "Hold to talk" }, { value: "toggle", label: "Press to start and stop" }]} />
        </Setting>
        <Setting title="Microphone">
          <Select label="Microphone" value={s.device ?? ""} onChange={(v) => update({ device: v || null })}
            options={[{ value: "", label: "System default" }, ...devices.map((d) => ({ value: d, label: d }))]} />
        </Setting>
        <Setting title="Language" desc="Pick one language for best accuracy, or let it detect.">
          <Select label="Language" value={s.language} onChange={(v) => update({ language: v })}
            options={LANGUAGES.map(([value, label]) => ({ value, label }))} />
        </Setting>
        <Setting title="Insert method" desc="Use typing for apps that block paste.">
          <Select label="Insert method" value={s.insert_method} onChange={(v) => update({ insert_method: v as Settings["insert_method"] })}
            options={[{ value: "paste", label: "Paste (restores clipboard)" }, { value: "type", label: "Type characters" }]} />
        </Setting>
      </div>

      <h2>Writing</h2>
      <div className="group">
        <Setting title="Clean up with AI" desc="Fix grammar, spelling and punctuation, apply your mid-sentence corrections, tidy sentences and format for the app. Adds one request per dictation. “Um” and “uh” are removed even when this is off.">
          <button role="switch" aria-checked={s.cleanup_enabled} aria-label="Clean up with AI" className="switch" onClick={() => update({ cleanup_enabled: !s.cleanup_enabled })} />
        </Setting>
        <Setting title="Adapt to the app" desc="Write like a chat message in WhatsApp or Slack, a proper email in Gmail or Outlook, a code comment in an editor. Only the kind of app is sent to the AI, never the window title.">
          <button role="switch" aria-checked={s.use_context} aria-label="Adapt to the app" className="switch" disabled={!s.cleanup_enabled} onClick={() => update({ use_context: !s.use_context })} />
        </Setting>
        <Setting title="Voice editing" desc="Select text, hold the shortcut and say what to do: “make this shorter”, “translate to Hindi”, “fix the grammar”. Briefly copies your selection to read it, then restores your clipboard. Not available in terminals and code editors. Sends the selected text to the AI.">
          <button role="switch" aria-checked={s.voice_edit} aria-label="Voice editing" className="switch" onClick={() => update({ voice_edit: !s.voice_edit })} />
        </Setting>
        <Setting title="Tone" desc={s.use_context ? "Chat apps default to casual and email to professional while this is Keep my tone." : undefined}>
          <Select label="Tone" value={s.tone} disabled={!s.cleanup_enabled} onChange={(v) => update({ tone: v as Settings["tone"] })}
            options={TONES} />
        </Setting>
        <Setting title="Custom instructions" desc="Applied to every cleanup." wide>
          <textarea className="input" rows={3} value={instr} disabled={!s.cleanup_enabled} placeholder="For example: use British spelling and keep messages short."
            onChange={(e) => setInstr(e.target.value)} onBlur={() => instr !== s.custom_instructions && update({ custom_instructions: instr })} />
        </Setting>
        <AppTones settings={s} update={update} toast={toast} />
      </div>

      <h2>Models</h2>
      <div className="group">
        <Setting title="Text model"><input className="input" value={s.llm_model} onChange={(e) => update({ llm_model: e.target.value })} /></Setting>
      </div>
    </>
  );
}

function AppTones({ settings, update, toast }: { settings: Settings; update: (s: Partial<Settings>) => void; toast: Toast }) {
  const [exe, setExe] = useState(""); const [tone, setTone] = useState("professional");
  const entries = Object.entries(settings.app_tones);
  return (
    <Setting title="Tone by app" desc={IS_MAC ? "Match the app's name, for example slack." : "Match the app's process name, for example slack.exe."} wide>
      <input className="input" placeholder={IS_MAC ? "slack" : "slack.exe"} value={exe} onChange={(e) => setExe(e.target.value)} aria-label="Process name" />
      <Select label="Tone" style={{ maxWidth: 180 }} value={tone} onChange={setTone} options={TONES} />
      <button className="btn" onClick={() => { const k = exe.trim().toLowerCase(); if (!k) return toast("Enter a process name", true); update({ app_tones: { ...settings.app_tones, [k]: tone } }); setExe(""); }}>Add</button>
      {entries.length > 0 && (
        <ul className="rows" style={{ flexBasis: "100%", marginTop: 8 }}>
          {entries.map(([k, v]) => (
            <li key={k}><span>{k}<span className="arrow"> → </span>{v}</span>
              <button className="btn quiet sm" onClick={() => { const { [k]: _, ...rest } = settings.app_tones; update({ app_tones: rest }); }}>Remove</button></li>
          ))}
        </ul>
      )}
    </Setting>
  );
}

function Setting({ title, desc, wide, children }: { title: string; desc?: string; wide?: boolean; children: React.ReactNode }) {
  return (
    <div className={`setting ${wide ? "wide" : ""}`}>
      <div><div className="t">{title}</div>{desc && <div className="d">{desc}</div>}</div>
      <div className="ctl" style={wide ? { flexWrap: "wrap" } : undefined}>{children}</div>
    </div>
  );
}
