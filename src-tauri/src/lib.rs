mod audio;
mod bedrock;
mod context;
mod db;
mod insert;
mod meeting;
mod pipeline;
mod text;
mod transcribe;

use db::{DictEntry, HistoryItem, Settings, Snippet, Usage};
use parking_lot::Mutex;
use pipeline::{AppState, Phase};
use std::sync::Arc;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Manager, State,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, ShortcutState};

type Res<T> = Result<T, String>;
fn e<E: std::fmt::Display>(x: E) -> String {
    x.to_string()
}

#[tauri::command]
fn get_settings(s: State<AppState>) -> Settings {
    s.db.settings()
}

#[tauri::command]
fn save_settings(app: AppHandle, s: State<AppState>, settings: Settings) -> Res<()> {
    let old = s.db.settings();
    s.db.save_settings(&settings).map_err(e)?;
    if old.shortcut != settings.shortcut {
        if let Err(err) = register_main_shortcut(&app, Some(&old.shortcut), &settings.shortcut) {
            // Roll back so the app never ends up with no working shortcut.
            let _ = s.db.save_settings(&old);
            let _ = register_main_shortcut(&app, None, &old.shortcut);
            return Err(format!("Cannot use shortcut '{}': {err}", settings.shortcut));
        }
    }
    Ok(())
}

#[tauri::command]
fn set_bedrock_keys(access_key_id: String, secret_access_key: String, region: String) -> Res<()> {
    bedrock::set_creds(&access_key_id, &secret_access_key, &region).map_err(e)
}

#[tauri::command]
fn has_bedrock_keys() -> bool {
    bedrock::has_creds()
}

/// Checks both services the keys are used for, so missing IAM permission shows up here.
#[tauri::command]
async fn test_bedrock(s: State<'_, AppState>) -> Res<String> {
    let creds = bedrock::get_creds().map_err(e)?;
    let set = s.db.settings();
    let (audio_tx, audio_rx) = transcribe::channel();
    let session = transcribe::Session::start(Ok(creds.clone()), set.language.clone(), audio_rx, audio::TARGET_RATE);
    let _ = audio_tx.send(vec![0.0; audio::TARGET_RATE as usize / 2]); // half a second of silence
    drop(audio_tx);
    session.finish(0.5).await.map_err(e)?;
    s.bedrock.chat(&creds, &set.llm_model, "Reply with the single word: ok", "ping").await.map_err(e)?;
    Ok("Connected to Amazon Transcribe and Bedrock".into())
}

#[tauri::command]
fn list_devices() -> Vec<String> {
    audio::list_devices()
}

#[tauri::command]
fn history_list(s: State<AppState>, query: String) -> Res<Vec<HistoryItem>> {
    s.db.history(&query, 200).map_err(e)
}
#[tauri::command]
fn history_update(s: State<AppState>, id: i64, text: String) -> Res<()> {
    s.db.update_history(id, &text).map_err(e)
}
#[tauri::command]
fn history_delete(s: State<AppState>, id: i64) -> Res<()> {
    s.db.delete_history(id).map_err(e)
}
#[tauri::command]
fn history_clear(s: State<AppState>) -> Res<()> {
    s.db.clear_history().map_err(e)
}
#[tauri::command]
fn copy_text(text: String) -> Res<()> {
    insert::copy_to_clipboard(&text).map_err(e)
}

#[tauri::command]
fn dict_list(s: State<AppState>) -> Res<Vec<DictEntry>> {
    s.db.dict().map_err(e)
}
#[tauri::command]
fn dict_add(s: State<AppState>, term: String, replacement: Option<String>) -> Res<()> {
    let t = term.trim();
    if t.is_empty() {
        return Err("Term is empty".into());
    }
    s.db.add_dict(t, replacement.as_deref().map(str::trim).filter(|r| !r.is_empty())).map_err(e)
}
#[tauri::command]
fn dict_delete(s: State<AppState>, id: i64) -> Res<()> {
    s.db.delete_dict(id).map_err(e)
}

#[tauri::command]
fn snippet_list(s: State<AppState>) -> Res<Vec<Snippet>> {
    s.db.snippets().map_err(e)
}
#[tauri::command]
fn snippet_add(s: State<AppState>, trigger: String, expansion: String) -> Res<()> {
    if trigger.trim().is_empty() || expansion.is_empty() {
        return Err("Trigger and text are required".into());
    }
    s.db.add_snippet(trigger.trim(), &expansion).map_err(e)
}
#[tauri::command]
fn snippet_delete(s: State<AppState>, id: i64) -> Res<()> {
    s.db.delete_snippet(id).map_err(e)
}

#[tauri::command]
fn usage(s: State<AppState>) -> Res<Usage> {
    s.db.usage().map_err(e)
}

#[tauri::command]
fn phase(s: State<AppState>) -> Phase {
    *s.phase.lock()
}

#[tauri::command]
fn rec_start(app: AppHandle) {
    pipeline::start(&app);
}
#[tauri::command]
async fn rec_stop(app: AppHandle) {
    pipeline::stop(app).await;
}
#[tauri::command]
fn rec_cancel(app: AppHandle) {
    pipeline::cancel(&app);
}

fn register_main_shortcut(app: &AppHandle, old: Option<&str>, new: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    // Register the new one first so a bad string leaves the old one intact.
    gs.register(new).map_err(e)?;
    if let Some(o) = old {
        if o != new {
            let _ = gs.unregister(o);
        }
    }
    Ok(())
}

/// Exits, after saving a meeting that is still being recorded.
fn quit_app(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(err) = meeting::stop_active(&app).await {
            eprintln!("saving meeting on quit: {err}");
        }
        app.exit(0);
    });
}

#[tauri::command]
fn show_window(app: AppHandle) {
    show_main(&app);
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    let st = app.state::<AppState>();
                    if shortcut.matches(Modifiers::empty(), Code::Escape) {
                        if event.state() == ShortcutState::Pressed {
                            pipeline::cancel(app);
                        }
                        return;
                    }
                    let mode = st.db.settings().trigger_mode;
                    let app = app.clone();
                    match (mode.as_str(), event.state()) {
                        ("hold", ShortcutState::Pressed) => pipeline::start(&app),
                        ("hold", ShortcutState::Released) => {
                            tauri::async_runtime::spawn(pipeline::stop(app));
                        }
                        (_, ShortcutState::Pressed) => {
                            let p = *st.phase.lock();
                            if p == Phase::Recording {
                                tauri::async_runtime::spawn(pipeline::stop(app));
                            } else {
                                pipeline::start(&app);
                            }
                        }
                        _ => {}
                    }
                })
                .build(),
        )
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db = Arc::new(db::Db::open(&dir.join("voxflow.db"))?);
            let shortcut = db.settings().shortcut;
            if let Err(err) = db.recover_meetings() {
                eprintln!("meeting recovery: {err}");
            }
            app.manage(meeting::Meetings::default());
            app.manage(AppState {
                db,
                phase: Mutex::new(Phase::Idle),
                recorder: Mutex::new(None),
                started: Mutex::new(None),
                target: Mutex::new(context::Context::default()),
                session: Mutex::new(None),
                bedrock: bedrock::Bedrock::new(),
            });
            // The main window is created only now, after AppState exists. Its UI calls commands that
            // need that state; building it from config at startup raced with this setup and could
            // leave the UI on "Loading..." until a manual reload.
            let main_cfg = app.config().app.windows.iter().find(|w| w.label == "main").cloned().ok_or("missing main window config")?;
            tauri::WebviewWindowBuilder::from_config(app.handle(), &main_cfg)?.build()?;
            if let Err(err) = register_main_shortcut(app.handle(), None, &shortcut) {
                eprintln!("could not register shortcut '{shortcut}': {err}");
            }

            let open = MenuItem::with_id(app, "open", "Open ScreamFlow", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &quit])?;
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().ok_or("missing icon")?)
                .tooltip("ScreamFlow")
                .menu(&menu)
                .on_menu_event(|app, ev| match ev.id.as_ref() {
                    "open" => show_main(app),
                    "quit" => quit_app(app),
                    _ => {}
                })
                .on_tray_icon_event(|tray, ev| {
                    if let tauri::tray::TrayIconEvent::DoubleClick { .. } = ev {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;
            insert::request_permissions();
            show_main(app.handle());
            Ok(())
        })
        .on_window_event(|w, ev| {
            // Closing the main window hides it to the tray; dictation keeps working.
            if w.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = ev {
                    api.prevent_close();
                    let _ = w.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings, save_settings, list_devices,
            set_bedrock_keys, has_bedrock_keys, test_bedrock,
            history_list, history_update, history_delete, history_clear, copy_text,
            dict_list, dict_add, dict_delete, snippet_list, snippet_add, snippet_delete,
            usage, phase, rec_start, rec_stop, rec_cancel, show_window,
            meeting::meeting_start, meeting::meeting_pause, meeting::meeting_resume, meeting::meeting_stop, meeting::meeting_active,
            meeting::meeting_list, meeting::meeting_get, meeting::meeting_rename, meeting::meeting_delete, meeting::meeting_rename_speaker,
            meeting::meeting_highlight, meeting::meeting_save_note, meeting::meeting_delete_note, meeting::meeting_action_done,
            meeting::meeting_search, meeting::meeting_summarize, meeting::meeting_ask, meeting::meeting_export
        ])
        .build(tauri::generate_context!())
        .expect("error while running ScreamFlow")
        .run(|_app, _event| {
            // Quitting mid-meeting (Cmd+Q, system menu) saves the recording first.
            if let tauri::RunEvent::ExitRequested { api, code, .. } = &_event {
                if code.is_none() && meeting::is_recording(_app) {
                    api.prevent_exit();
                    quit_app(_app);
                }
            }
            // Clicking the Dock icon brings back the window that closing only hid.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                show_main(_app);
            }
        });
}
