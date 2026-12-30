import React, { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./styles/overlay.css";

type PhaseEvt = { phase: "idle" | "recording" | "processing"; message: string | null; error: boolean };

function Overlay() {
  const [evt, setEvt] = useState<PhaseEvt>({ phase: "idle", message: null, error: false });
  const bars = useRef<HTMLDivElement[]>([]);
  const level = useRef(0);

  useEffect(() => {
    const un1 = listen<PhaseEvt>("phase", (e) => setEvt(e.payload));
    const un2 = listen<number>("level", (e) => { level.current = Math.max(level.current * 0.6, e.payload); });
    let raf = 0;
    const tick = (t: number) => {
      level.current *= 0.92;
      bars.current.forEach((el, i) => {
        if (!el) return;
        const wave = 0.55 + 0.45 * Math.sin(t / 140 + i * 0.9);
        el.style.transform = `scaleY(${0.18 + Math.min(1, level.current) * wave * 0.82})`;
      });
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => { cancelAnimationFrame(raf); un1.then((f) => f()); un2.then((f) => f()); };
  }, []);

  const label = evt.message ?? (evt.phase === "recording" ? "Listening…" : evt.phase === "processing" ? "Working…" : "");
  return (
    <div className={`pill ${evt.phase} ${evt.error ? "error" : ""}`} role="status" aria-live="polite">
      {evt.phase === "recording" && (
        <div className="bars">{[0, 1, 2, 3, 4, 5, 6].map((i) => <div key={i} ref={(el) => { if (el) bars.current[i] = el; }} className="bar" />)}</div>
      )}
      {evt.phase === "processing" && <div className="spinner" />}
      <span className="label" key={label}>{label}</span>
    </div>
  );
}

/** Always-on-top reminder that a meeting is being recorded. Clicking it opens the app. */
function RecordingBadge() {
  const [state, setState] = useState<{ paused: boolean; elapsed_ms: number } | null>(null);
  useEffect(() => {
    const read = () => invoke<typeof state>("meeting_active").then(setState, () => {});
    read();
    const t = window.setInterval(read, 1000);
    return () => window.clearInterval(t);
  }, []);
  const s = Math.floor((state?.elapsed_ms ?? 0) / 1000);
  return (
    <button className={`pill badge ${state?.paused ? "" : "error"}`} onClick={() => invoke("show_window")}>
      <span className="rec-dot" />
      {state?.paused ? "Paused" : "Recording"} {String(Math.floor(s / 60)).padStart(2, "0")}:{String(s % 60).padStart(2, "0")}
    </button>
  );
}

createRoot(document.getElementById("root")!).render(getCurrentWindow().label === "recbadge" ? <RecordingBadge /> : <Overlay />);
