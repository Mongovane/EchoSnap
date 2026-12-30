use parking_lot::Mutex;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Position, Size};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_global_shortcut::ShortcutState;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;
use echosnap_core::selector::ShuffleBag;
use echosnap_core::sender::SendCoordinator;
use echosnap_core::storage::{
    load_history, load_or_init_library, load_settings, save_history, save_library,
    save_settings_sparse, StoragePaths, MAX_HISTORY_ITEMS,
};
use echosnap_core::{
    AppSettings, HistoryItem, HistorySource, HotkeyStatus, HudPayload, HudPosition, HudState,
    WordsLibrary, CUSTOM_CATEGORY_NAME, DEFAULT_CATEGORY_NAME,
};
use echosnap_platform::capture::CapturedFrame;

mod commands;
mod hotkeys;
mod overlay;
mod tray;

pub const SEED_LIBRARY_JSON: &str = include_str!("../assets/wordsLibrary.json");

pub struct AppState {
    pub paths: StoragePaths,
    pub settings: Mutex<AppSettings>,
    pub library: Mutex<WordsLibrary>,
    pub history: Mutex<Vec<HistoryItem>>,
    pub selector: Mutex<ShuffleBag>,
    pub coordinator: SendCoordinator,
    pub hotkey_statuses: Mutex<Vec<HotkeyStatus>>,
    pub active_frame: Mutex<Option<CapturedFrame>>,
    pub last_hud: Mutex<Option<HudPayload>>,
    pub last_candidates: Mutex<Vec<String>>,
    pub pending_notice: Mutex<Option<String>>,
    pub tray_handles: Mutex<Option<tray::TrayHandles>>,
}

impl AppState {
    pub fn record_history(&self, item: HistoryItem) {
        let mut hist = self.history.lock();
        hist.insert(0, item);
        if hist.len() > MAX_HISTORY_ITEMS {
            hist.truncate(MAX_HISTORY_ITEMS);
        }
        let _ = save_history(&self.paths, &hist);
    }

    pub fn persist_library(&self) -> Result<(), String> {
        let lib = self.library.lock().clone();
        save_library(&self.paths, &lib).map_err(|e| e.to_string())
    }

    pub fn persist_settings(&self) -> Result<(), String> {
        let s = self.settings.lock().clone();
        save_settings_sparse(&self.paths, &s).map_err(|e| e.to_string())
    }
}

/// Applies non-activating, click-through styles so the HUD never eats game clicks or steals focus.
pub fn configure_hud_window(app: &AppHandle) {
    if let Some(hud) = app.get_webview_window("hud") {
        let _ = hud.set_ignore_cursor_events(true);
        #[cfg(windows)]
        if let Ok(hwnd) = hud.hwnd() {
            echosnap_platform::elevation::apply_hud_exstyle(hwnd.0 as isize);
        }
    }
}

pub fn emit_hud(app: &AppHandle, payload: HudPayload) {
    let (show_hud, hud_pos) = app
        .try_state::<Arc<AppState>>()
        .map(|s| {
            *s.last_hud.lock() = Some(payload.clone());
            let cfg = s.settings.lock();
            (cfg.show_hud_on_action, cfg.hud_position)
        })
        .unwrap_or((true, HudPosition::TopRight));

    if !show_hud {
        return;
    }

    if let Some(hud) = app.get_webview_window("hud") {
        configure_hud_window(app);
        if let Ok(Some(monitor)) = hud.primary_monitor() {
            let scale = monitor.scale_factor();
            let size = monitor.size();
            let pos = monitor.position();
            let w_px = (400.0 * scale) as i32;
            let h_px = ((if payload.candidates.len() > 1 {
                200.0
            } else {
                138.0
            }) * scale) as i32;
            let margin = (20.0 * scale) as i32;

            let (x, y) = match hud_pos {
                // Default top-right keeps League of Legends' bottom-right minimap completely clear.
                HudPosition::TopRight => (
                    pos.x + (size.width as i32) - w_px - margin,
                    pos.y + margin,
                ),
                HudPosition::TopCenter => (
                    pos.x + ((size.width as i32) - w_px) / 2,
                    pos.y + margin,
                ),
                HudPosition::BottomLeft => (
                    pos.x + margin,
                    pos.y + (size.height as i32) - h_px - (margin * 2),
                ),
            };
            let _ = hud.set_size(Size::Physical(PhysicalSize::new(w_px as u32, h_px as u32)));
            let _ = hud.set_position(Position::Physical(PhysicalPosition::new(x, y)));
        }
        let _ = hud.show();
        let _ = hud.emit("hud-update", &payload);
    }
}

pub fn emit_state_changed(app: &AppHandle) {
    let _ = app.emit("state-changed", ());
    if let Some(state) = app.try_state::<Arc<AppState>>() {
        tray::sync_tray_checks(&state);
    }
}

pub fn trigger_library_send(app: AppHandle, category_name: &str, source: HistorySource) {
    let state = match app.try_state::<Arc<AppState>>() {
        Some(s) => s.inner().clone(),
        None => return,
    };

    let settings = state.settings.lock().clone();
    let Some(guard) = state.coordinator.try_acquire(settings.send.cooldown_ms) else {
        return;
    };

    let phrase = {
        let lib = state.library.lock();
        let Some(cat) = lib.find_category(category_name) else {
            emit_hud(
                &app,
                HudPayload {
                    state: HudState::Warn,
                    title: "未找到词库".to_string(),
                    detail: format!("词库「{category_name}」不存在"),
                    ocr_text: None,
                    reply_text: None,
                    candidates: Vec::new(),
                    auto_hide_ms: 2200,
                },
            );
            return;
        };
        let mut selector = state.selector.lock();
        selector.next_phrase(cat, settings.send.no_repeat_shuffle)
    };

    let Some(text) = phrase else {
        emit_hud(
            &app,
            HudPayload {
                state: HudState::Warn,
                title: format!("{category_name}为空"),
                detail: "请先在主界面添加或批量粘贴词条".to_string(),
                ocr_text: None,
                reply_text: None,
                candidates: Vec::new(),
                auto_hide_ms: 2600,
            },
        );
        return;
    };

    std::thread::spawn(move || {
        let _guard = guard;
        emit_hud(
            &app,
            HudPayload {
                state: HudState::Working,
                title: if settings.send.is_per_word {
                    "逐字发送中…".to_string()
                } else {
                    "发送中…".to_string()
                },
                detail: if settings.send.is_all_chat {
                    "所有人频道".to_string()
                } else {
                    "队伍频道".to_string()
                },
                ocr_text: None,
                reply_text: Some(text.clone()),
                candidates: Vec::new(),
                auto_hide_ms: 0,
            },
        );

        let result = echosnap_platform::input::dispatch_chat_message(
            &text,
            &settings.send,
            &state.coordinator,
        );

        match result {
            Ok(_) => {
                state.record_history(HistoryItem {
                    id: uuid::Uuid::new_v4().to_string(),
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    source,
                    ocr_text: None,
                    reply_text: text.clone(),
                    all_chat: settings.send.is_all_chat,
                    success: true,
                    error: None,
                });
                emit_hud(
                    &app,
                    HudPayload {
                        state: HudState::Ok,
                        title: "已发送".to_string(),
                        detail: if settings.send.is_all_chat {
                            "所有人频道".to_string()
                        } else {
                            "当前聊天框".to_string()
                        },
                        ocr_text: None,
                        reply_text: Some(text),
                        candidates: Vec::new(),
                        auto_hide_ms: 1600,
                    },
                );
            }
            Err(echosnap_platform::PlatformError::Cancelled) => {
                emit_hud(
                    &app,
                    HudPayload {
                        state: HudState::Warn,
                        title: "已紧急停止".to_string(),
                        detail: "发送队列已中止".to_string(),
                        ocr_text: None,
                        reply_text: None,
                        candidates: Vec::new(),
                        auto_hide_ms: 1600,
                    },
                );
            }
            Err(err) => {
                warn!(%err, "消息发送失败");
                let msg = err.to_string();
                state.record_history(HistoryItem {
                    id: uuid::Uuid::new_v4().to_string(),
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    source,
                    ocr_text: None,
                    reply_text: text,
                    all_chat: settings.send.is_all_chat,
                    success: false,
                    error: Some(msg.clone()),
                });
                emit_hud(
                    &app,
                    HudPayload {
                        state: HudState::Error,
                        title: "发送失败".to_string(),
                        detail: msg,
                        ocr_text: None,
                        reply_text: None,
                        candidates: Vec::new(),
                        auto_hide_ms: 3400,
                    },
                );
            }
        }
        emit_state_changed(&app);
    });
}

pub fn handle_shortcut_action(app: &AppHandle, action_id: &str) {
    let Some(state) = app.try_state::<Arc<AppState>>() else {
        return;
    };

    // Emergency stop always executes regardless of window title filter.
    if action_id != "emergency_stop"
        && action_id != "toggle_all_chat"
        && action_id != "toggle_per_word"
    {
        let filter = state.settings.lock().window_title_filter.clone();
        if !echosnap_platform::elevation::matches_window_filter(&filter) {
            info!(action_id, "当前前台窗口不在白名单内，已跳过热键触发");
            return;
        }
    }

    match action_id {
        "primary_f2" => {
            let mode = state.settings.lock().f2_mode;
            match mode {
                echosnap_core::F2Mode::DefaultLibrary => {
                    trigger_library_send(
                        app.clone(),
                        DEFAULT_CATEGORY_NAME,
                        HistorySource::DefaultLibrary,
                    );
                }
                echosnap_core::F2Mode::AiSnip => {
                    overlay::open_snipping_overlay_async(app.clone());
                }
            }
        }
        "custom_library" => {
            trigger_library_send(
                app.clone(),
                CUSTOM_CATEGORY_NAME,
                HistorySource::CustomLibrary,
            );
        }
        "ai_snip" => {
            overlay::open_snipping_overlay_async(app.clone());
        }
        "quick_resnip" => {
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = overlay::quick_resnip_last_region(handle).await;
            });
        }
        "toggle_all_chat" => {
            let next = {
                let mut s = state.settings.lock();
                s.send.is_all_chat = !s.send.is_all_chat;
                s.send.is_all_chat
            };
            let _ = state.persist_settings();
            emit_hud(
                app,
                HudPayload {
                    state: HudState::Ok,
                    title: if next {
                        "已开启所有人模式".to_string()
                    } else {
                        "已切回队伍频道".to_string()
                    },
                    detail: if next {
                        "发送内容将自动加上所有人前缀".to_string()
                    } else {
                        "仅发送给当前队伍".to_string()
                    },
                    ocr_text: None,
                    reply_text: None,
                    candidates: Vec::new(),
                    auto_hide_ms: 1500,
                },
            );
            emit_state_changed(app);
        }
        "toggle_per_word" => {
            let next = {
                let mut s = state.settings.lock();
                s.send.is_per_word = !s.send.is_per_word;
                s.send.is_per_word
            };
            let _ = state.persist_settings();
            emit_hud(
                app,
                HudPayload {
                    state: HudState::Ok,
                    title: if next {
                        "已开启逐字发送".to_string()
                    } else {
                        "已切回整句发送".to_string()
                    },
                    detail: if next {
                        "可用紧急停止快捷键随时中断".to_string()
                    } else {
                        "一次发送完整词条".to_string()
                    },
                    ocr_text: None,
                    reply_text: None,
                    candidates: Vec::new(),
                    auto_hide_ms: 1500,
                },
            );
            emit_state_changed(app);
        }
        "emergency_stop" => {
            state.coordinator.request_stop();
            overlay::close_snipping_overlay(app);
            emit_hud(
                app,
                HudPayload {
                    state: HudState::Warn,
                    title: "已触发紧急停止".to_string(),
                    detail: "已请求中止发送 / AI 请求 / 截图遮罩".to_string(),
                    ocr_text: None,
                    reply_text: None,
                    candidates: Vec::new(),
                    auto_hide_ms: 1600,
                },
            );
        }
        _ => {}
    }
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let paths = StoragePaths::resolve().expect("failed to resolve EchoSnap data directory");
    let (library, lib_notice) = load_or_init_library(&paths, Some(SEED_LIBRARY_JSON))
        .expect("failed to load word library");
    let (settings, set_notice) = load_settings(&paths);
    let history = load_history(&paths);
    let pending_notice = match (lib_notice, set_notice) {
        (Some(a), Some(b)) => Some(format!("{a}；{b}")),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };

    let state = Arc::new(AppState {
        paths,
        settings: Mutex::new(settings),
        library: Mutex::new(library),
        history: Mutex::new(history),
        selector: Mutex::new(ShuffleBag::new()),
        coordinator: SendCoordinator::new(),
        hotkey_statuses: Mutex::new(Vec::new()),
        active_frame: Mutex::new(None),
        last_hud: Mutex::new(None),
        last_candidates: Mutex::new(Vec::new()),
        pending_notice: Mutex::new(pending_notice),
        tray_handles: Mutex::new(None),
    });

    let app_state_for_setup = state.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state != ShortcutState::Pressed {
                        return;
                    }
                    if let Some(action_id) = hotkeys::resolve_action_id(app, shortcut) {
                        handle_shortcut_action(app, &action_id);
                    }
                })
                .build(),
        )
        .manage(state)
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    let minimize = window
                        .app_handle()
                        .try_state::<Arc<AppState>>()
                        .map(|s| s.settings.lock().minimize_to_tray)
                        .unwrap_or(true);
                    if minimize {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .setup(move |app| {
            info!("EchoSnap v{} starting", env!("CARGO_PKG_VERSION"));
            configure_hud_window(app.handle());

            let handles = tray::setup_tray(app.handle())?;
            *app_state_for_setup.tray_handles.lock() = Some(handles);

            let statuses =
                hotkeys::reregister_all(app.handle(), &app_state_for_setup.settings.lock().hotkeys);
            *app_state_for_setup.hotkey_statuses.lock() = statuses;

            if app_state_for_setup.settings.lock().check_updates_on_start {
                let repo = app_state_for_setup.settings.lock().github_repo.clone();
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(info) = echosnap_core::updater::check_github_update(
                        &repo,
                        env!("CARGO_PKG_VERSION"),
                    )
                    .await
                    {
                        if info.has_update {
                            let _ = handle.emit("update-available", &info);
                        }
                    } else {
                        warn!("启动检查更新失败（已忽略，不影响使用）");
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap,
            commands::save_settings,
            commands::set_api_key,
            commands::delete_api_key,
            commands::test_ai_connection,
            commands::add_category,
            commands::rename_category,
            commands::delete_category,
            commands::add_word,
            commands::update_word,
            commands::delete_word,
            commands::copy_word_to_category,
            commands::batch_import_words,
            commands::export_library_json,
            commands::import_library_json,
            commands::trigger_send_phrase,
            commands::trigger_category_random,
            commands::start_ai_snip,
            commands::quick_resnip,
            commands::get_overlay_frame,
            commands::show_overlay_window,
            commands::submit_overlay_crop,
            commands::cancel_overlay,
            commands::get_last_hud,
            commands::get_autostart,
            commands::set_autostart,
            commands::emergency_stop,
            commands::clear_history,
            commands::check_updates,
            commands::get_diagnostics,
        ])
        .run(tauri::generate_context!())
        .expect("error while running EchoSnap");
}
