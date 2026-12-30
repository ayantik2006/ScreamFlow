import { invoke } from "@tauri-apps/api/core";

export type Settings = {
  shortcut: string;
  trigger_mode: "hold" | "toggle";
  language: string;
  device: string | null;
  cleanup_enabled: boolean;
  tone: "neutral" | "professional" | "casual";
  custom_instructions: string;
  llm_model: string;
  insert_method: "paste" | "type";
  app_tones: Record<string, string>;
  use_context: boolean;
  voice_edit: boolean;
};
export type HistoryItem = {
  id: number; created_at: string; raw: string; text: string; app: string;
  language: string; duration_ms: number; cleaned: boolean;
};
export type DictEntry = { id: number; term: string; replacement: string | null };
export type Snippet = { id: number; trigger: string; expansion: string };
export type Usage = {
  stt_requests: number; stt_audio_seconds: number; llm_requests: number;
  llm_prompt_tokens: number; llm_completion_tokens: number; dictations: number; words: number;
};

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  setBedrockKeys: (accessKeyId: string, secretAccessKey: string, region: string) =>
    invoke<void>("set_bedrock_keys", { accessKeyId, secretAccessKey, region }),
  hasBedrockKeys: () => invoke<boolean>("has_bedrock_keys"),
  testBedrock: () => invoke<string>("test_bedrock"),
  listDevices: () => invoke<string[]>("list_devices"),
  historyList: (query: string) => invoke<HistoryItem[]>("history_list", { query }),
  historyUpdate: (id: number, text: string) => invoke<void>("history_update", { id, text }),
  historyDelete: (id: number) => invoke<void>("history_delete", { id }),
  historyClear: () => invoke<void>("history_clear"),
  copyText: (text: string) => invoke<void>("copy_text", { text }),
  dictList: () => invoke<DictEntry[]>("dict_list"),
  dictAdd: (term: string, replacement: string | null) => invoke<void>("dict_add", { term, replacement }),
  dictDelete: (id: number) => invoke<void>("dict_delete", { id }),
  snippetList: () => invoke<Snippet[]>("snippet_list"),
  snippetAdd: (trigger: string, expansion: string) => invoke<void>("snippet_add", { trigger, expansion }),
  snippetDelete: (id: number) => invoke<void>("snippet_delete", { id }),
  usage: () => invoke<Usage>("usage"),
  recStart: () => invoke<void>("rec_start"),
  recStop: () => invoke<void>("rec_stop"),
  recCancel: () => invoke<void>("rec_cancel"),
};

export const LANGUAGES: [string, string][] = [
  ["unknown", "Auto-detect"], ["en-IN", "English (India)"], ["hi-IN", "Hindi"], ["bn-IN", "Bengali"],
  ["ta-IN", "Tamil"], ["te-IN", "Telugu"], ["kn-IN", "Kannada"], ["ml-IN", "Malayalam"],
  ["mr-IN", "Marathi"], ["gu-IN", "Gujarati"], ["pa-IN", "Punjabi"], ["od-IN", "Odia"],
];
