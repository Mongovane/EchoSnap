use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;
use echosnap_core::storage::{batch_import_into_category, parse_library_json, save_history};
use echosnap_core::validation::{validate_api_base_url, validate_category_name, validate_phrase};
use echosnap_core::{
    AppSettings, DiagnosticsInfo, HistoryItem, HistorySource, HotkeyStatus, HudPayload,
    ImportReport, UpdateInfo, WordCategory, WordEntry, WordsLibrary,
};
use echosnap_platform::capture::{encode_preview_data_url, is_mostly_black, NormalizedRect};

use crate::{emit_state_changed, hotkeys, overlay, trigger_library_send, AppState};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPayload {
    pub settings: AppSettings,
    pub library: WordsLibrary,
    pub history: Vec<HistoryItem>,
    pub hotkeys: Vec<HotkeyStatus>,
    pub last_candidates: Vec<String>,
    pub has_api_key: bool,
    pub autostart: bool,
    pub notice: Option<String>,
    pub diagnostics: DiagnosticsInfo,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayFramePayload {
    pub data_url: String,
    pub black_warning: bool,
    pub monitor_name: String,
}

fn build_diagnostics(state: &AppState) -> DiagnosticsInfo {
    DiagnosticsInfo {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        data_dir: state.paths.data_dir.display().to_string(),
        settings_path: state.paths.settings_path.display().to_string(),
        library_path: state.paths.library_path.display().to_string(),
        is_elevated: echosnap_platform::elevation::is_process_elevated(),
        foreground_blocked_by_uipi: echosnap_platform::elevation::foreground_likely_blocked_by_uipi(),
        ocr_backend: echosnap_platform::ocr::backend_name(),
        ocr_languages: echosnap_platform::ocr::available_languages(),
        secret_backend: echosnap_platform::secrets::backend_name(),
        has_api_key: echosnap_platform::secrets::has_api_key(),
        input_backend: echosnap_platform::input::backend_name(),
    }
}

#[tauri::command]
pub fn get_bootstrap(app: AppHandle, state: State<'_, Arc<AppState>>) -> BootstrapPayload {
    let notice = state.pending_notice.lock().take();
    BootstrapPayload {
        settings: state.settings.lock().clone(),
        library: state.library.lock().clone(),
        history: state.history.lock().clone(),
        hotkeys: state.hotkey_statuses.lock().clone(),
        last_candidates: state.last_candidates.lock().clone(),
        has_api_key: echosnap_platform::secrets::has_api_key(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        notice,
        diagnostics: build_diagnostics(&state),
    }
}

#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    mut settings: AppSettings,
) -> Result<Vec<HotkeyStatus>, String> {
    settings.ai.base_url = validate_api_base_url(&settings.ai.base_url).map_err(|e| e.to_string())?;
    settings.ai.model = settings.ai.model.trim().to_string();
    if settings.ai.model.is_empty() {
        return Err("AI 模型名称不能为空".to_string());
    }
    settings.ai.timeout_secs = settings.ai.timeout_secs.clamp(3, 60);
    settings.ai.max_tokens = settings.ai.max_tokens.clamp(16, 512);
    settings.ai.temperature_percent = settings.ai.temperature_percent.min(150);
    settings.ai.candidates_count = settings.ai.candidates_count.clamp(1, 3);
    settings.ocr.min_chars = settings.ocr.min_chars.clamp(1, 50);

    settings.send.open_chat_delay_ms = settings.send.open_chat_delay_ms.min(2000);
    settings.send.before_enter_delay_ms = settings.send.before_enter_delay_ms.min(2000);
    settings.send.per_word_delay_ms = settings.send.per_word_delay_ms.clamp(20, 5000);
    settings.send.clipboard_restore_delay_ms = settings.send.clipboard_restore_delay_ms.clamp(40, 1000);
    settings.send.cooldown_ms = settings.send.cooldown_ms.min(5000);

    let hotkeys_changed = state.settings.lock().hotkeys != settings.hotkeys;
    let has_unregistered = state.hotkey_statuses.lock().iter().any(|h| !h.registered);
    *state.settings.lock() = settings.clone();
    state.persist_settings()?;

    let statuses = if hotkeys_changed || has_unregistered {
        hotkeys::reregister_all(&app, &settings.hotkeys)
    } else {
        state.hotkey_statuses.lock().clone()
    };

    emit_state_changed(&app);
    Ok(statuses)
}

#[tauri::command]
pub fn set_api_key(app: AppHandle, api_key: String) -> Result<bool, String> {
    echosnap_platform::secrets::save_api_key(&api_key).map_err(|e| e.to_string())?;
    emit_state_changed(&app);
    Ok(echosnap_platform::secrets::has_api_key())
}

#[tauri::command]
pub fn delete_api_key(app: AppHandle) -> Result<(), String> {
    echosnap_platform::secrets::delete_api_key().map_err(|e| e.to_string())?;
    emit_state_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn test_ai_connection(state: State<'_, Arc<AppState>>) -> Result<String, String> {
    let ai_cfg = state.settings.lock().ai.clone();
    let key = echosnap_platform::secrets::get_api_key()
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    echosnap_core::ai::generate_reply(&ai_cfg, &key, "对方说：这把稳住，慢慢发育")
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn add_category(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<WordCategory, String> {
    let cleaned = validate_category_name(&name).map_err(|e| e.to_string())?;
    let cat = {
        let mut lib = state.library.lock();
        if lib.categories.iter().any(|c| c.name == cleaned) {
            return Err(format!("分类「{cleaned}」已存在"));
        }
        let c = WordCategory::new(cleaned, Vec::new());
        lib.categories.push(c.clone());
        c
    };
    state.persist_library()?;
    emit_state_changed(&app);
    Ok(cat)
}

#[tauri::command]
pub fn rename_category(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    category_id: String,
    new_name: String,
) -> Result<(), String> {
    let cleaned = validate_category_name(&new_name).map_err(|e| e.to_string())?;
    {
        let mut lib = state.library.lock();
        if lib
            .categories
            .iter()
            .any(|c| c.id != category_id && c.name == cleaned)
        {
            return Err(format!("分类「{cleaned}」已存在"));
        }
        let cat = lib
            .categories
            .iter_mut()
            .find(|c| c.id == category_id)
            .ok_or_else(|| "分类不存在".to_string())?;
        cat.name = cleaned;
    }
    state.persist_library()?;
    emit_state_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn delete_category(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    category_id: String,
) -> Result<(), String> {
    {
        let mut lib = state.library.lock();
        let idx = lib
            .categories
            .iter()
            .position(|c| c.id == category_id)
            .ok_or_else(|| "分类不存在".to_string())?;
        let name = &lib.categories[idx].name;
        if name == echosnap_core::DEFAULT_CATEGORY_NAME || name == echosnap_core::CUSTOM_CATEGORY_NAME {
            return Err("默认词库与自定义词库为系统内置分类，不能删除".to_string());
        }
        lib.categories.remove(idx);
    }
    state.selector.lock().invalidate(&category_id);
    state.persist_library()?;
    emit_state_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn add_word(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    category_id: String,
    content: String,
) -> Result<WordEntry, String> {
    let cleaned = validate_phrase(&content).map_err(|e| e.to_string())?;
    let entry = {
        let mut lib = state.library.lock();
        let cat = lib
            .find_category_mut(&category_id)
            .ok_or_else(|| "分类不存在".to_string())?;
        if cat.words.iter().any(|w| w.content == cleaned) {
            return Err("该词条已存在于当前分类".to_string());
        }
        let w = WordEntry::new(cleaned);
        cat.words.insert(0, w.clone());
        w
    };
    state.selector.lock().invalidate(&category_id);
    state.persist_library()?;
    emit_state_changed(&app);
    Ok(entry)
}

#[tauri::command]
pub fn update_word(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    category_id: String,
    word_id: String,
    content: String,
) -> Result<(), String> {
    let cleaned = validate_phrase(&content).map_err(|e| e.to_string())?;
    {
        let mut lib = state.library.lock();
        let cat = lib
            .find_category_mut(&category_id)
            .ok_or_else(|| "分类不存在".to_string())?;
        if cat
            .words
            .iter()
            .any(|w| w.id != word_id && w.content == cleaned)
        {
            return Err("当前分类已存在相同词条".to_string());
        }
        let word = cat
            .words
            .iter_mut()
            .find(|w| w.id == word_id)
            .ok_or_else(|| "词条不存在".to_string())?;
        word.content = cleaned;
    }
    state.selector.lock().invalidate(&category_id);
    state.persist_library()?;
    emit_state_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn delete_word(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    category_id: String,
    word_id: String,
) -> Result<(), String> {
    {
        let mut lib = state.library.lock();
        let cat = lib
            .find_category_mut(&category_id)
            .ok_or_else(|| "分类不存在".to_string())?;
        let before = cat.words.len();
        cat.words.retain(|w| w.id != word_id);
        if cat.words.len() == before {
            return Err("词条不存在".to_string());
        }
    }
    state.selector.lock().invalidate(&category_id);
    state.persist_library()?;
    emit_state_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn copy_word_to_category(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    source_category_id: String,
    word_id: String,
    target_category_id: String,
) -> Result<(), String> {
    if source_category_id == target_category_id {
        return Err("目标分类不能与当前分类相同".to_string());
    }
    {
        let mut lib = state.library.lock();
        let text = lib
            .find_category(&source_category_id)
            .and_then(|c| c.words.iter().find(|w| w.id == word_id))
            .map(|w| w.content.clone())
            .ok_or_else(|| "源词条不存在".to_string())?;

        let target = lib
            .find_category_mut(&target_category_id)
            .ok_or_else(|| "目标分类不存在".to_string())?;
        if target.words.iter().any(|w| w.content == text) {
            return Err("目标分类已存在相同词条".to_string());
        }
        target.words.insert(0, WordEntry::new(text));
    }
    state.selector.lock().invalidate(&target_category_id);
    state.persist_library()?;
    emit_state_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn batch_import_words(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    category_id: String,
    raw_text: String,
) -> Result<ImportReport, String> {
    let report = {
        let mut lib = state.library.lock();
        let cat = lib
            .find_category_mut(&category_id)
            .ok_or_else(|| "分类不存在".to_string())?;
        batch_import_into_category(cat, &raw_text, None)
    };
    state.selector.lock().invalidate(&category_id);
    state.persist_library()?;
    emit_state_changed(&app);
    Ok(report)
}

#[tauri::command]
pub fn export_library_json(state: State<'_, Arc<AppState>>) -> Result<String, String> {
    let lib = state.library.lock().clone();
    serde_json::to_string_pretty(&lib).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn import_library_json(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    raw_json: String,
) -> Result<ImportReport, String> {
    let (imported, _migrated, mut report) =
        parse_library_json(&raw_json).map_err(|e| e.to_string())?;
    report.added = 0;
    {
        let mut lib = state.library.lock();
        for src_cat in imported.categories {
            let joined = src_cat
                .words
                .iter()
                .map(|w| w.content.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let target = match lib.find_category_mut(&src_cat.name) {
                Some(c) => c,
                None => {
                    lib.categories.push(WordCategory::new(src_cat.name, Vec::new()));
                    lib.categories.last_mut().expect("just pushed")
                }
            };
            let sub = batch_import_into_category(target, &joined, None);
            report.added += sub.added;
            report.skipped_duplicate += sub.skipped_duplicate;
            report.skipped_empty += sub.skipped_empty;
            report.skipped_too_long += sub.skipped_too_long;
            report.sanitized_count += sub.sanitized_count;
        }
    }
    state.selector.lock().invalidate_all();
    state.persist_library()?;
    emit_state_changed(&app);
    Ok(report)
}

#[tauri::command]
pub fn trigger_send_phrase(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    content: String,
) -> Result<(), String> {
    let cleaned = validate_phrase(&content).map_err(|e| e.to_string())?;
    let settings = state.settings.lock().clone();
    let Some(guard) = state.coordinator.try_acquire(settings.send.cooldown_ms) else {
        return Err("正在发送中或处于冷却时间内".to_string());
    };
    let state_arc = state.inner().clone();
    std::thread::spawn(move || {
        let _guard = guard;
        std::thread::sleep(std::time::Duration::from_millis(600));
        let res = echosnap_platform::input::dispatch_chat_message(
            &cleaned,
            &settings.send,
            &state_arc.coordinator,
        );
        state_arc.record_history(HistoryItem {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            source: HistorySource::Manual,
            ocr_text: None,
            reply_text: cleaned,
            all_chat: settings.send.is_all_chat,
            success: res.is_ok(),
            error: res.err().map(|e| e.to_string()),
        });
        emit_state_changed(&app);
    });
    Ok(())
}

#[tauri::command]
pub fn trigger_category_random(app: AppHandle, category_name: String) {
    let src = if category_name == echosnap_core::CUSTOM_CATEGORY_NAME {
        HistorySource::CustomLibrary
    } else {
        HistorySource::DefaultLibrary
    };
    trigger_library_send(app, &category_name, src);
}

#[tauri::command]
pub fn start_ai_snip(app: AppHandle) {
    overlay::open_snipping_overlay_async(app);
}

#[tauri::command]
pub async fn quick_resnip(app: AppHandle) -> Result<String, String> {
    overlay::quick_resnip_last_region(app).await
}

#[tauri::command]
pub fn get_overlay_frame(state: State<'_, Arc<AppState>>) -> Result<OverlayFramePayload, String> {
    let guard = state.active_frame.lock();
    let frame = guard
        .as_ref()
        .ok_or_else(|| "没有可用的截图帧".to_string())?;
    let data_url = encode_preview_data_url(&frame.image).map_err(|e| e.to_string())?;
    Ok(OverlayFramePayload {
        data_url,
        black_warning: is_mostly_black(&frame.image),
        monitor_name: frame.monitor_name.clone(),
    })
}

#[tauri::command]
pub fn show_overlay_window(app: AppHandle) {
    overlay::show_overlay_window(&app);
}

#[tauri::command]
pub async fn submit_overlay_crop(app: AppHandle, rect: NormalizedRect) -> Result<String, String> {
    overlay::process_overlay_crop(app, rect).await
}

#[tauri::command]
pub fn cancel_overlay(app: AppHandle, state: State<'_, Arc<AppState>>) {
    *state.active_frame.lock() = None;
    overlay::close_snipping_overlay(&app);
}

#[tauri::command]
pub fn get_last_hud(state: State<'_, Arc<AppState>>) -> Option<HudPayload> {
    state.last_hud.lock().clone()
}

#[tauri::command]
pub fn get_autostart(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let mgr = app.autolaunch();
    if enabled {
        mgr.enable().map_err(|e| e.to_string())?;
    } else {
        mgr.disable().map_err(|e| e.to_string())?;
    }
    emit_state_changed(&app);
    Ok(mgr.is_enabled().unwrap_or(enabled))
}

#[tauri::command]
pub fn emergency_stop(app: AppHandle, state: State<'_, Arc<AppState>>) {
    state.coordinator.request_stop();
    overlay::close_snipping_overlay(&app);
}

#[tauri::command]
pub fn clear_history(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.history.lock().clear();
    save_history(&state.paths, &[]).map_err(|e| e.to_string())?;
    emit_state_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn check_updates(state: State<'_, Arc<AppState>>) -> Result<UpdateInfo, String> {
    let repo = state.settings.lock().github_repo.clone();
    echosnap_core::updater::check_github_update(&repo, env!("CARGO_PKG_VERSION"))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_diagnostics(state: State<'_, Arc<AppState>>) -> DiagnosticsInfo {
    build_diagnostics(&state)
}
