import { invoke } from "@tauri-apps/api/core";

export type MeetingStatus = "recording" | "completed" | "interrupted";
export type Meeting = {
  id: number; title: string; started_at: string; ended_at: string | null; duration_ms: number;
  status: MeetingStatus; language: string; audio_path: string | null; report: string | null; participants: number;
};
export type Segment = {
  id: number; meeting_id: number; speaker_id: string; start_ms: number; end_ms: number;
  text: string; confidence: number | null; highlighted: boolean;
};
export type Speaker = { speaker_id: string; name: string };
export type Note = { id: number; content: string; ts_ms: number; kind: "note" | "bookmark"; created_at: string; updated_at: string };
export type ActionItem = { id: number; description: string; assignee: string | null; deadline: string | null; source_ms: number | null; done: boolean };
export type ChatMessage = { role: "user" | "assistant"; content: string };
export type Detail = { meeting: Meeting; segments: Segment[]; speakers: Speaker[]; notes: Note[]; actions: ActionItem[]; chat: ChatMessage[] };
export type SearchHit = { meeting_id: number; title: string; started_at: string; kind: "title" | "transcript" | "note" | "action" | "speaker"; ts_ms: number | null; snippet: string };
export type SourceName = "mic" | "system";
export type SourceStatus = { source: SourceName; ok: boolean; message: string };
export type Live = { id: number; paused: boolean; elapsed_ms: number; devices: SourceStatus[]; transcription: SourceStatus[] };
export type Report = {
  title: string; summary: string;
  topics: { heading: string; points: string[] }[];
  decisions: { text: string; at: string | null }[];
  open_questions: { text: string; at: string | null }[];
  follow_ups: { subject: string; body: string }[];
};
export type StartOptions = { title: string; language: string; device: string | null; system_audio: boolean; save_audio: boolean; consent: boolean };

export const meetings = {
  start: (options: StartOptions) => invoke<number>("meeting_start", { options }),
  pause: () => invoke<void>("meeting_pause"),
  resume: () => invoke<void>("meeting_resume"),
  stop: () => invoke<number | null>("meeting_stop"),
  active: () => invoke<Live | null>("meeting_active"),
  list: () => invoke<Meeting[]>("meeting_list"),
  get: (id: number) => invoke<Detail>("meeting_get", { id }),
  rename: (id: number, title: string) => invoke<void>("meeting_rename", { id, title }),
  remove: (id: number) => invoke<void>("meeting_delete", { id }),
  renameSpeaker: (id: number, speakerId: string, name: string) => invoke<void>("meeting_rename_speaker", { id, speakerId, name }),
  highlight: (segmentId: number, on: boolean) => invoke<void>("meeting_highlight", { segmentId, on }),
  saveNote: (meetingId: number, noteId: number | null, content: string, tsMs: number, kind: Note["kind"]) =>
    invoke<number>("meeting_save_note", { meetingId, noteId, content, tsMs: Math.round(tsMs), kind }),
  deleteNote: (id: number) => invoke<void>("meeting_delete_note", { id }),
  actionDone: (id: number, done: boolean) => invoke<void>("meeting_action_done", { id, done }),
  search: (query: string) => invoke<SearchHit[]>("meeting_search", { query }),
  summarize: (id: number) => invoke<void>("meeting_summarize", { id }),
  ask: (id: number, question: string) => invoke<string>("meeting_ask", { id, question }),
  export: (id: number, format: "md" | "txt") => invoke<string | null>("meeting_export", { id, format }),
};

export const clock = (ms: number) => {
  const s = Math.max(0, Math.floor(ms / 1000));
  const two = (n: number) => String(n).padStart(2, "0");
  return s >= 3600 ? `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}` : `${two(Math.floor(s / 60))}:${two(s % 60)}`;
};

export const parseClock = (value: string): number | null => {
  const p = value.split(":").map(Number);
  if (p.some(Number.isNaN) || p.length < 2 || p.length > 3) return null;
  return p.reduce((total, n) => total * 60 + n, 0) * 1000;
};

export const parseReport = (raw: string | null): Report | null => {
  if (!raw) return null;
  try { return JSON.parse(raw) as Report; } catch { return null; }
};
